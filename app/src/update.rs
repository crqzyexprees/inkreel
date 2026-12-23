//! Library Update: check every manga in the Library for new chapters.
//! Runs when the app opens, when asked, and on the Profile's optional timer — never while closed.
//!
//! Several Sources are checked at once, but each Source sees one request at a time: Extensions
//! rate-limit per Source, so asking one Source for many manga in parallel would only queue up
//! inside the runner (and some Sources block clients that try).
//!
//! Each manga that fails gets a saved record (since when, how many updates in a row, the
//! latest reason), cleared when it next updates. Manga whose Extension isn't installed are
//! skipped, not failed: the Library lists those separately.

use std::{
    collections::HashSet,
    future::Future,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use iced::{
    Task,
    futures::{SinkExt, StreamExt},
    task,
};
use inkreel_core::{DataDir, ProfileStore, library::SourceChapter};

use crate::{
    app::{App, Message},
    runner_handle::RunnerHandle,
};

pub const INTERVAL_KEY: &str = "library_update_interval_hours";
pub const INTERVAL_CHOICES: [u32; 6] = [0, 1, 3, 6, 12, 24];
/// Sources checked at the same time (each still one manga at a time).
const PARALLEL_SOURCES: usize = 4;

#[derive(Default)]
pub struct UpdateState {
    pub progress: Option<(usize, usize)>,
    pub ran_this_launch: bool,
    pub last_run: Option<Instant>,
    /// The running update, so it can be cancelled (dropping it stops the update too).
    handle: Option<task::Handle>,
    /// Manga to check as soon as the running update finishes (asked for while it ran:
    /// "Retry failed", or an Extension that finished installing).
    queued: HashSet<i64>,
}

impl UpdateState {
    /// Stop a running update without a word (its caller starts it again). True if there was one.
    pub fn interrupt(&mut self) -> bool {
        if let Some(h) = self.handle.take() {
            h.abort();
        }
        self.queued.clear();
        self.progress.take().is_some()
    }

    pub fn interval_hours(store: &ProfileStore) -> u32 {
        store.setting(INTERVAL_KEY).ok().flatten().and_then(|v| v.parse().ok()).unwrap_or(0)
    }

    pub fn timer_due(&self, store: &ProfileStore) -> bool {
        let hours = Self::interval_hours(store);
        if hours == 0 || self.progress.is_some() {
            return false;
        }
        self.last_run.is_none_or(|t| t.elapsed() >= Duration::from_secs(u64::from(hours) * 3600))
    }
}

#[derive(Clone, Debug)]
pub enum Msg {
    Progress(usize, usize),
    Done(Result<Report, String>),
    Cancel,
}

/// Manga Library Update checks: in the Library and not finished (Mihon skips Completed and
/// Cancelled series by default). That's the Source's status, not one the person set in Edit info.
pub fn checked(m: &inkreel_core::LibraryEntry) -> bool {
    !inkreel_core::watch::FINISHED_STATUSES.contains(&m.source_status)
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub new_chapters: usize,
    pub manga_with_new: Vec<String>,
    pub failed: Vec<(String, String)>,
}

impl Report {
    fn merge(&mut self, other: Report) {
        self.new_chapters += other.new_chapters;
        self.manga_with_new.extend(other.manga_with_new);
        self.failed.extend(other.failed);
    }

    /// What the person is told when an update finishes, and whether it is an error.
    pub fn summary(&self) -> Option<(String, bool)> {
        let names = |list: &mut dyn Iterator<Item = &String>, total: usize| {
            let shown: Vec<&str> = list.take(3).map(String::as_str).collect();
            let more = total.saturating_sub(shown.len());
            let tail = if more > 0 { format!(" and {more} more") } else { String::new() };
            format!("{}{tail}", shown.join(", "))
        };
        let chapters = |n: usize| if n == 1 { "1 new chapter".to_owned() } else { format!("{n} new chapters") };
        match (self.new_chapters, self.failed.len()) {
            (0, 0) => None,
            (n, 0) => Some((format!("{} — {}", chapters(n), names(&mut self.manga_with_new.iter(), self.manga_with_new.len())), false)),
            (n, f) => Some((
                format!(
                    "Library Update: {}, {f} failed ({})",
                    chapters(n),
                    names(&mut self.failed.iter().map(|(t, _)| t), f)
                ),
                true,
            )),
        }
    }
}

/// One Library manga to check.
#[derive(Clone, Debug, PartialEq)]
struct Target {
    manga_id: i64,
    source: i64,
    url: String,
    /// As shown, for the report.
    title: String,
    /// The Source's own, to find it in the runner.
    source_title: String,
}

impl App {
    /// Check the whole Library.
    pub fn start_library_update(&mut self) -> Task<Message> {
        self.start_library_update_for(None)
    }

    /// Check only these manga (`None` = the whole Library). If an update is already running,
    /// a partial one waits for it and runs straight after; a whole one is dropped.
    pub fn start_library_update_for(&mut self, only: Option<HashSet<i64>>) -> Task<Message> {
        let Some(s) = &mut self.session else { return Task::none() };
        if s.update.progress.is_some() {
            if let Some(ids) = only {
                s.update.queued.extend(ids);
            }
            return Task::none();
        }
        let _ = s.store.forget_unchecked_update_failures();
        let installed: HashSet<i64> = s.sources.iter().map(|x| x.id).collect();
        let targets: Vec<Target> = s
            .library
            .iter()
            .filter(|m| only.as_ref().is_none_or(|ids| ids.contains(&m.id)))
            // Manga whose Source isn't installed in this Profile are skipped (nothing could be
            // checked for them); the Library says how many.
            .filter(|m| checked(m) && installed.contains(&m.source))
            .map(|m| Target { manga_id: m.id, source: m.source, url: m.url.clone(), title: m.title.clone(), source_title: m.source_title.clone() })
            .collect();
        if targets.is_empty() {
            return Task::none();
        }
        s.update.progress = Some((0, targets.len()));
        if only.is_none() {
            s.update.ran_this_launch = true;
            s.update.last_run = Some(Instant::now());
        }
        let data = self.data.clone();
        let profile = s.profile.id;
        let runner = s.runner.clone();
        let (task, handle) = Task::run(
            iced::stream::channel(32, async move |mut tx| {
                let result = run(data, profile, runner, targets, tx.clone()).await;
                let _ = tx.send(Msg::Done(result)).await;
            }),
            Message::Update,
        )
        .abortable();
        s.update.handle = Some(handle.abort_on_drop());
        task
    }

    pub fn update_library_update(&mut self, msg: Msg) -> Task<Message> {
        let Some(s) = &mut self.session else { return Task::none() };
        match msg {
            // Late messages from a cancelled update are ignored.
            Msg::Progress(done, total) if s.update.progress.is_some() => s.update.progress = Some((done, total)),
            Msg::Progress(..) => {}
            Msg::Cancel => {
                if let Some(h) = s.update.handle.take() {
                    h.abort();
                }
                s.update.queued.clear();
                if s.update.progress.take().is_some() {
                    // Chapters found before the cancel are already saved.
                    s.reload_library();
                    self.toast("Library Update cancelled");
                }
            }
            Msg::Done(result) => {
                if s.update.progress.is_none() {
                    return Task::none();
                }
                s.update.progress = None;
                s.update.handle = None;
                s.reload_library();
                let queued = std::mem::take(&mut s.update.queued);
                match result {
                    Ok(r) => {
                        if !r.failed.is_empty() {
                            tracing::warn!(?r.failed, "some manga failed to update");
                        }
                        match r.summary() {
                            // The toast opens the list of manga failing to update.
                            Some((text, true)) => {
                                self.error_with(text, "See why", Message::Failures(crate::screens::update_failures::Msg::Show))
                            }
                            Some((text, false)) => self.toast(text),
                            None => {}
                        }
                    }
                    Err(e) => self.error(format!("Library Update failed: {e}")),
                }
                if !queued.is_empty() {
                    return self.start_library_update_for(Some(queued));
                }
            }
        }
        Task::none()
    }
}

async fn run(
    data: DataDir,
    profile: i64,
    runner: RunnerHandle,
    targets: Vec<Target>,
    tx: iced::futures::channel::mpsc::Sender<Msg>,
) -> Result<Report, String> {
    let client = runner.client().await?;
    let total = targets.len();

    // Introduce every manga the runner doesn't know yet in one go (e.g. a Library restored from a phone).
    let mut unknown = Vec::new();
    for t in &targets {
        if client.find_manga(t.source, &t.url).await.map_err(|e| e.to_string())?.is_none() {
            unknown.push((t.source, t.url.clone(), t.source_title.clone()));
        }
    }
    client.introduce(&unknown).await.map_err(|e| e.to_string())?;

    let done = Arc::new(AtomicUsize::new(0));
    let groups = by_source(targets);
    let reports = for_each_by_source(groups, PARALLEL_SOURCES, |group| {
        let (client, data, done, mut tx) = (client.clone(), data.clone(), done.clone(), tx.clone());
        async move {
            let mut report = Report::default();
            // One connection per Source worker, reused for each manga it saves.
            let mut store: Option<ProfileStore> = None;
            for t in group {
                let fetched = async {
                    let m = client.resolve_manga(t.source, &t.url, &t.source_title).await?;
                    client.fetch_manga(m.id, false, true).await
                }
                .await
                .map(|(_, chapters)| {
                    chapters
                        .into_iter()
                        .map(|c| SourceChapter {
                            url: c.url,
                            name: c.name,
                            scanlator: c.scanlator,
                            date_upload: c.upload_date,
                            chapter_number: c.chapter_number,
                            source_order: c.source_order,
                        })
                        .collect::<Vec<_>>()
                })
                .map_err(|e| e.to_string());
                // Save the chapters and clear the manga's failure, or record the failure.
                let (data, open) = (data.clone(), store.take());
                let manga_id = t.manga_id;
                let saved = tokio::task::spawn_blocking(move || {
                    let st = match open {
                        Some(st) => st,
                        None => ProfileStore::open(&data, profile).map_err(|e| e.to_string())?,
                    };
                    let outcome = match fetched {
                        Ok(chapters) => match st.sync_chapters(manga_id, &chapters) {
                            Ok(new) => {
                                let _ = st.clear_update_failure(manga_id);
                                Ok(new)
                            }
                            Err(e) => Err(format!("couldn't save its chapters: {e}")),
                        },
                        Err(e) => Err(e),
                    };
                    if let Err(e) = &outcome {
                        let _ = st.record_update_failure(manga_id, e);
                    }
                    Ok::<_, String>((st, outcome))
                })
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r);
                match saved {
                    Ok((st, outcome)) => {
                        store = Some(st);
                        match outcome {
                            Ok(new) if new > 0 => {
                                report.new_chapters += new;
                                report.manga_with_new.push(t.title);
                            }
                            Ok(_) => {}
                            Err(e) => report.failed.push((t.title, e)),
                        }
                    }
                    Err(e) => report.failed.push((t.title, e)),
                }
                let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                let _ = tx.send(Msg::Progress(n, total)).await;
            }
            report
        }
    })
    .await;
    let mut report = Report::default();
    for r in reports {
        report.merge(r);
    }
    Ok(report)
}

/// Split the targets into one list per Source, keeping Library order within each.
fn by_source(targets: Vec<Target>) -> Vec<Vec<Target>> {
    let mut groups: Vec<Vec<Target>> = Vec::new();
    for t in targets {
        match groups.iter_mut().find(|g| g[0].source == t.source) {
            Some(g) => g.push(t),
            None => groups.push(vec![t]),
        }
    }
    // Big Sources first, so the longest queue isn't started last.
    groups.sort_by_key(|g| std::cmp::Reverse(g.len()));
    groups
}

/// Run `work` on each group, at most `limit` groups at a time; results in completion order.
async fn for_each_by_source<G, F, Fut, R>(groups: Vec<G>, limit: usize, work: F) -> Vec<R>
where
    F: FnMut(G) -> Fut,
    Fut: Future<Output = R>,
{
    iced::futures::stream::iter(groups).map(work).buffer_unordered(limit.max(1)).collect().await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(id: i64, source: i64) -> Target {
        Target { manga_id: id, source, url: format!("/{id}"), title: format!("M{id}"), source_title: format!("M{id}") }
    }

    #[test]
    fn the_sources_status_decides_whether_its_checked() {
        let m = |shown, source| inkreel_core::LibraryEntry { status: shown, source_status: source, ..Default::default() };
        assert!(checked(&m(2, 1)), "edited to Completed, but the Source still adds chapters");
        assert!(!checked(&m(1, 2)));
    }

    #[test]
    fn groups_by_source_keeping_order() {
        let groups = by_source(vec![t(1, 10), t(2, 20), t(3, 10), t(4, 30), t(5, 10), t(6, 20)]);
        let ids: Vec<Vec<i64>> = groups.iter().map(|g| g.iter().map(|x| x.manga_id).collect()).collect();
        assert_eq!(ids, vec![vec![1, 3, 5], vec![2, 6], vec![4]]);
    }

    #[tokio::test]
    async fn runs_sources_in_parallel_but_each_source_in_order() {
        let running = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let groups: Vec<Vec<i64>> = (0..6).map(|g| (0..3).map(|i| g * 10 + i).collect()).collect();
        let out = for_each_by_source(groups, 4, |group| {
            let (running, peak) = (running.clone(), peak.clone());
            async move {
                let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                peak.fetch_max(now, Ordering::SeqCst);
                let mut seen = Vec::new();
                for item in group {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                    seen.push(item);
                }
                running.fetch_sub(1, Ordering::SeqCst);
                seen
            }
        })
        .await;
        assert_eq!(out.len(), 6);
        assert!(out.iter().all(|seen| seen.windows(2).all(|w| w[0] < w[1])), "in order within a Source");
        assert_eq!(peak.load(Ordering::SeqCst), 4, "at most 4 Sources at once");
    }

    #[test]
    fn summary_mentions_failures() {
        let mut r = Report::default();
        assert_eq!(r.summary(), None);
        r.new_chapters = 3;
        r.manga_with_new = vec!["A".into(), "B".into()];
        assert_eq!(r.summary(), Some(("3 new chapters — A, B".into(), false)));
        r.failed = vec![("C".into(), "timeout".into()), ("D".into(), "404".into())];
        assert_eq!(r.summary(), Some(("Library Update: 3 new chapters, 2 failed (C, D)".into(), true)));
        let only_failed = Report { failed: vec![("C".into(), "x".into())], ..Default::default() };
        assert_eq!(only_failed.summary(), Some(("Library Update: 0 new chapters, 1 failed (C)".into(), true)));
    }
}
