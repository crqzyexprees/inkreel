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
        // A merged manga with new chapters on two Sources is named once.
        for title in other.manga_with_new {
            if !self.manga_with_new.contains(&title) {
                self.manga_with_new.push(title);
            }
        }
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
    /// The merged manga it's a Source of: its new chapters are counted on that one's list.
    merged: Option<i64>,
}

/// The chapters on each of these merged manga's lists right now.
fn shown_now(store: &ProfileStore, merged: &[i64]) -> Vec<(i64, HashSet<i64>)> {
    merged.iter().map(|m| (*m, store.chapters_shown(*m).unwrap_or_default().into_iter().map(|c| c.id).collect())).collect()
}

/// How many chapters each merged manga's list has that it didn't have `before` (those with
/// any). A chapter one Source only caught up on isn't new, and one new on two Sources is one.
fn gained(store: &ProfileStore, before: &[(i64, HashSet<i64>)]) -> Vec<(i64, usize)> {
    before
        .iter()
        .map(|(m, had)| (*m, store.chapters_shown(*m).unwrap_or_default().iter().filter(|c| !had.contains(&c.id)).count()))
        .filter(|(_, n)| *n > 0)
        .collect()
}

/// The manga to check: every Library manga that isn't finished and whose Source is installed
/// (the others are skipped; the Library says how many). A merged manga isn't checked itself:
/// its Sources are, the ones with "Check for new chapters" on, in the Library or not, each
/// once, reported under the merged manga's title; while it's out of the Library they aren't
/// (the phone can leave them in its Library). `only`: just these manga (a merged manga's id
/// stands for its Sources).
fn targets(store: &ProfileStore, library_all: &[inkreel_core::LibraryEntry], installed: &HashSet<i64>, only: Option<&HashSet<i64>>) -> Vec<Target> {
    let sources = store.merged_update_sources().unwrap_or_default();
    let of_merged = store.merged_sources().unwrap_or_default();
    // Sources of merged manga that aren't in the Library themselves.
    let outside: Vec<inkreel_core::LibraryEntry> = sources
        .iter()
        .filter(|(id, ..)| !library_all.iter().any(|m| m.id == *id))
        .filter_map(|(id, ..)| store.manga(*id).ok().flatten())
        .collect();
    targets_of(library_all, &outside, &sources, &of_merged, installed, only)
}

/// `targets` once the store is read: `sources` as `merged_update_sources` gives them, and
/// `of_merged` the manga that are Sources of any merged manga.
fn targets_of(
    library_all: &[inkreel_core::LibraryEntry],
    outside: &[inkreel_core::LibraryEntry],
    sources: &[(i64, Vec<i64>, bool)],
    of_merged: &HashSet<i64>,
    installed: &HashSet<i64>,
    only: Option<&HashSet<i64>>,
) -> Vec<Target> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for m in library_all.iter().chain(outside).filter(|m| m.source != inkreel_core::MERGED_SOURCE) {
        let merged = match sources.iter().find(|(id, ..)| *id == m.id) {
            Some((_, _, false)) => continue,
            // In two merged manga (the phone allows it): under the one asked for, else the older.
            Some((_, merged, true)) => Some(only.and_then(|ids| merged.iter().find(|x| ids.contains(x))).or(merged.first()).copied()),
            None if of_merged.contains(&m.id) => continue,
            None => None,
        };
        let (shown, title) = match merged.flatten() {
            Some(merged) => (merged, library_all.iter().find(|x| x.id == merged).map_or(&m.title, |x| &x.title)),
            None => (m.id, &m.title),
        };
        if only.is_none_or(|ids| ids.contains(&m.id) || ids.contains(&shown)) && checked(m) && installed.contains(&m.source) && seen.insert(m.id) {
            out.push(Target { manga_id: m.id, source: m.source, url: m.url.clone(), title: title.clone(), source_title: m.source_title.clone(), merged: merged.flatten() });
        }
    }
    out
}

/// The Sources of merged manga in the Library with "Check for new chapters" off everywhere:
/// Library Update leaves them out, in the Library themselves or not.
pub fn unchecked_sources(store: &ProfileStore) -> HashSet<i64> {
    store.merged_update_sources().unwrap_or_default().into_iter().filter(|(_, _, on)| !on).map(|(id, ..)| id).collect()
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
        let targets = targets(&s.store, &s.library_all, &installed, only.as_ref());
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
                    if let crate::app::Screen::Home(_) = self.screen {
                        self.screen = crate::app::Screen::Home(crate::screens::home::State::load(&s.store, &s.library));
                    }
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
                // Home's cards are what it found.
                if let crate::app::Screen::Home(_) = self.screen {
                    self.screen = crate::app::Screen::Home(crate::screens::home::State::load(&s.store, &s.library));
                }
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
    // Merged manga checked this time, and what their lists show before it.
    let mut merged_titles: Vec<(i64, String)> = Vec::new();
    for t in &targets {
        if let Some(m) = t.merged.filter(|m| !merged_titles.iter().any(|x| x.0 == *m)) {
            merged_titles.push((m, t.title.clone()));
        }
    }
    let before = {
        let (data, ids) = (data.clone(), merged_titles.iter().map(|x| x.0).collect::<Vec<_>>());
        tokio::task::spawn_blocking(move || ProfileStore::open(&data, profile).map(|st| shown_now(&st, &ids)).map_err(|e| e.to_string()))
            .await
            .map_err(|e| e.to_string())??
    };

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
                            // A merged manga's are counted on its list, once all its Sources are in.
                            Ok(new) if new > 0 && t.merged.is_none() => {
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
    let new_on_merged = tokio::task::spawn_blocking(move || ProfileStore::open(&data, profile).map(|st| gained(&st, &before)).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())??;
    for (m, n) in new_on_merged {
        report.new_chapters += n;
        report.manga_with_new.extend(merged_titles.iter().find(|x| x.0 == m).map(|x| x.1.clone()));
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
    use crate::app::App;

    fn t(id: i64, source: i64) -> Target {
        Target { manga_id: id, source, url: format!("/{id}"), title: format!("M{id}"), source_title: format!("M{id}"), merged: None }
    }

    #[test]
    fn the_sources_status_decides_whether_its_checked() {
        let m = |shown, source| inkreel_core::LibraryEntry { status: shown, source_status: source, ..Default::default() };
        assert!(checked(&m(2, 1)), "edited to Completed, but the Source still adds chapters");
        assert!(!checked(&m(1, 2)));
    }

    /// A Library with a plain manga (Source 1), and A (Source 1) merged with B (Source 2).
    fn merged_library() -> (tempfile::TempDir, App, [i64; 4]) {
        let (dir, mut app) = App::for_test();
        let (plain, a, b) = (app.test_manga_on(1, "Plain"), app.test_manga_on(1, "A"), app.test_manga_on(2, "B"));
        let s = app.session.as_mut().unwrap();
        s.store.set_favorite(plain, true).unwrap();
        s.store.set_favorite(a, true).unwrap();
        let m = s.store.merge_manga(a, b).unwrap().id();
        s.reload_library();
        (dir, app, [plain, a, b, m])
    }

    #[test]
    fn update_targets_cover_a_merged_mangas_sources_once() {
        let (_dir, mut app, [plain, a, b, m]) = merged_library();
        let s = app.session.as_mut().unwrap();
        let installed: HashSet<i64> = [1, 2].into();
        let list = |s: &crate::app::Session, only: Option<&HashSet<i64>>| -> Vec<(i64, String)> {
            targets(&s.store, &s.library_all, &installed, only).into_iter().map(|t| (t.manga_id, t.title)).collect()
        };
        // The merged manga isn't a target; its Sources are, under its title.
        assert_eq!(list(s, None), [(a, "A".to_owned()), (b, "A".to_owned()), (plain, "Plain".to_owned())]);
        // Asked for by the merged manga's id, or by a Source's.
        assert_eq!(list(s, Some(&[m].into())).len(), 2);
        assert_eq!(list(s, Some(&[b].into())), [(b, "A".to_owned())]);
        // A Source taken out of the Library is still checked, once; one with updates off isn't.
        s.store.set_favorite(b, false).unwrap();
        s.reload_library();
        assert_eq!(list(s, None).iter().map(|t| t.0).collect::<Vec<_>>(), [a, plain, b]);
        let a_ref = s.store.merge_sources(m).unwrap()[0].ref_id;
        s.store.set_merge_updates(a_ref, false).unwrap();
        assert_eq!(list(s, None).iter().map(|t| t.0).collect::<Vec<_>>(), [plain, b]);
        // A Source whose Extension isn't installed is skipped.
        assert_eq!(targets(&s.store, &s.library_all, &[1].into(), None).len(), 1);
        // New chapters on two Sources name the merged manga once.
        let mut report = Report { new_chapters: 1, manga_with_new: vec!["A".into()], failed: vec![] };
        report.merge(Report { new_chapters: 2, manga_with_new: vec!["A".into(), "Plain".into()], failed: vec![] });
        assert_eq!((report.new_chapters, report.manga_with_new), (3, vec!["A".to_owned(), "Plain".to_owned()]));
    }

    #[test]
    fn a_merged_manga_out_of_the_library_isnt_checked() {
        let (_dir, mut app, [plain, _a, _b, m]) = merged_library();
        let s = app.session.as_mut().unwrap();
        let installed: HashSet<i64> = [1, 2].into();
        let ids = |s: &crate::app::Session| -> Vec<i64> { targets(&s.store, &s.library_all, &installed, None).into_iter().map(|t| t.manga_id).collect() };
        // Taken out on the phone, its Sources left in the Library there.
        s.store.set_favorite(m, false).unwrap();
        s.reload_library();
        assert_eq!(ids(s), [plain]);
        // Taken out here.
        s.store.set_in_library(m, true).unwrap();
        s.store.set_in_library(m, false).unwrap();
        s.reload_library();
        assert_eq!(ids(s), [plain]);
    }

    #[test]
    fn a_source_with_updates_off_isnt_missing_its_extension() {
        let (_dir, mut app, [_plain, _a, _b, m]) = merged_library();
        let s = app.session.as_mut().unwrap();
        s.sources_loaded = true;
        s.sources.clear();
        s.reload_library();
        assert_eq!(s.unchecked_missing_extension(), 3);
        let b_ref = s.store.merge_sources(m).unwrap()[1].ref_id;
        s.store.set_merge_updates(b_ref, false).unwrap();
        s.reload_library();
        assert_eq!(s.unchecked_missing_extension(), 2);
    }

    #[test]
    fn a_source_in_two_merged_manga_is_checked_for_either() {
        let (_dir, app, [_plain, a, b, m]) = merged_library();
        let s = app.session.as_ref().unwrap();
        let installed: HashSet<i64> = [1, 2].into();
        // As the phone can send it: B in a second merged manga (m2) too.
        let m2 = 1000;
        let sources = [(a, vec![m], true), (b, vec![m, m2], true)];
        let of_merged: HashSet<i64> = [a, b].into();
        let outside: Vec<_> = [b].iter().filter_map(|id| s.store.manga(*id).ok().flatten()).collect();
        let of = |only: Option<i64>| -> Vec<(i64, Option<i64>)> {
            let only: Option<HashSet<i64>> = only.map(|x| [x].into());
            targets_of(&s.library_all, &outside, &sources, &of_merged, &installed, only.as_ref()).into_iter().map(|t| (t.manga_id, t.merged)).collect()
        };
        assert!(of(None).contains(&(b, Some(m))), "under the older");
        assert!(of(Some(m)).contains(&(b, Some(m))));
        assert_eq!(of(Some(m2)), [(b, Some(m2))], "asked for the second one, it's checked for it");
    }

    #[test]
    fn a_merged_manga_only_reports_chapters_its_list_gained() {
        use inkreel_core::library::SourceChapter;
        let (_dir, app, [_plain, a, b, m]) = merged_library();
        let store = &app.session.as_ref().unwrap().store;
        let ch = |manga: i64, numbers: &[f64]| {
            let list: Vec<SourceChapter> = numbers
                .iter()
                .map(|n| SourceChapter { url: format!("/{manga}/{n}"), name: format!("{n}"), chapter_number: *n, ..Default::default() })
                .collect();
            store.sync_chapters(manga, &list).unwrap();
        };
        ch(a, &[2.0, 1.0]);
        ch(b, &[1.0]);
        let before = shown_now(store, &[m]);
        // The slower Source catches up with a chapter the list already has: nothing new.
        ch(b, &[2.0, 1.0]);
        assert_eq!(gained(store, &before), []);
        // A chapter nobody had yet, on both: one new chapter.
        ch(a, &[3.0, 2.0, 1.0]);
        ch(b, &[3.0, 2.0, 1.0]);
        assert_eq!(gained(store, &before), [(m, 1)]);
    }

    #[test]
    fn home_shows_what_a_library_update_found() {
        let (_dir, mut app, [plain, ..]) = merged_library();
        let _ = app.navigate(crate::app::Tab::Home);
        let crate::app::Screen::Home(h) = &app.screen else { panic!("Home") };
        assert!(h.fresh.is_empty());
        let s = app.session.as_mut().unwrap();
        let list = [inkreel_core::library::SourceChapter { url: "/p/1".into(), name: "1".into(), chapter_number: 1.0, ..Default::default() }];
        s.store.sync_chapters(plain, &list).unwrap();
        s.update.progress = Some((0, 1));
        let _ = app.update_library_update(Msg::Done(Ok(Report::default())));
        let crate::app::Screen::Home(h) = &app.screen else { panic!("Home") };
        assert_eq!(h.fresh.iter().map(|e| e.id).collect::<Vec<_>>(), [plain]);
    }

    #[test]
    fn a_merged_manga_is_never_a_missing_extension() {
        let (_dir, mut app, [_plain, _a, b, m]) = merged_library();
        app.test_sources();
        let s = app.session.as_mut().unwrap();
        // Source 1 is installed, Source 2 isn't: B is the one manga that can't be checked.
        assert_eq!(s.unchecked_missing_extension(), 1);
        assert_eq!(crate::install_all::uninstalled(&s.library_all, &[1].into()), 1);
        let pkgs: crate::install_all::SourcePkgs = [(2, ("pkg.two".to_owned(), "Two".to_owned()))].into();
        let (need, unknown) = crate::install_all::needed(&pkgs, &s.sources, &s.library_all, &[]);
        assert_eq!((need.iter().map(|n| (n.pkg.as_str(), n.manga)).collect::<Vec<_>>(), unknown), (vec![("pkg.two", 1)], 0));
        // B's failure shows on the merged manga's page and in the list, under its title.
        s.store.record_update_failure(b, "boom").unwrap();
        s.sources_loaded = false;
        s.reload_library();
        assert_eq!(s.failure(m).map(|f| (f.manga_id, f.title.as_str())), Some((b, "A")));
        // "In Library" marks in searches still know the hidden Sources.
        assert!(s.library_all.iter().any(|x| x.id == b) && !s.library.iter().any(|x| x.id == b));
    }

    #[test]
    fn a_merged_mangas_source_out_of_the_library_still_needs_its_extension() {
        // As after restoring a phone Backup: the Source merged with isn't in the Library.
        let (_dir, mut app, [_plain, _a, b, _m]) = merged_library();
        app.test_sources();
        let s = app.session.as_mut().unwrap();
        s.store.set_favorite(b, false).unwrap();
        s.reload_library();
        assert!(!s.library_all.iter().any(|x| x.id == b));
        assert_eq!(s.unchecked_missing_extension(), 1);
        assert_eq!(crate::install_all::users_uninstalled(&s.extension_users, &[1].into()), 1);
        let pkgs: crate::install_all::SourcePkgs = [(2, ("pkg.two".to_owned(), "Two".to_owned()))].into();
        let (need, _) = crate::install_all::needed(&pkgs, &s.sources, &s.extension_users, &[]);
        assert_eq!(need.iter().map(|n| (n.pkg.as_str(), n.manga)).collect::<Vec<_>>(), [("pkg.two", 1)]);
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
