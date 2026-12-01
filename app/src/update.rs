//! Library Update: check every manga in the Library for new chapters.
//! Runs when the app opens, when asked, and on the Profile's optional timer — never while closed.

use std::time::{Duration, Instant};

use iced::{Task, futures::SinkExt};
use inkreel_core::{DataDir, ProfileStore, library::SourceChapter};

use crate::{
    app::{App, Message},
    runner_handle::RunnerHandle,
};

pub const INTERVAL_KEY: &str = "library_update_interval_hours";
pub const INTERVAL_CHOICES: [u32; 6] = [0, 1, 3, 6, 12, 24];

#[derive(Default)]
pub struct UpdateState {
    pub progress: Option<(usize, usize)>,
    pub ran_this_launch: bool,
    pub last_run: Option<Instant>,
}

impl UpdateState {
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
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub new_chapters: usize,
    pub manga_with_new: Vec<String>,
    pub failed: Vec<(String, String)>,
}

impl App {
    pub fn start_library_update(&mut self) -> Task<Message> {
        let Some(s) = &mut self.session else { return Task::none() };
        if s.update.progress.is_some() {
            return Task::none();
        }
        let installed: std::collections::HashSet<i64> = s.sources.iter().map(|x| x.id).collect();
        let targets: Vec<(i64, i64, String, String)> = s
            .library
            .iter()
            // Skip finished series (Mihon does the same by default), and manga whose Source
            // isn't installed in this Profile (nothing could be checked for them).
            .filter(|m| m.status != 2 && m.status != 5)
            .filter(|m| installed.contains(&m.source))
            .map(|m| (m.id, m.source, m.url.clone(), m.title.clone()))
            .collect();
        if targets.is_empty() {
            return Task::none();
        }
        s.update.progress = Some((0, targets.len()));
        s.update.ran_this_launch = true;
        s.update.last_run = Some(Instant::now());
        let data = self.data.clone();
        let profile = s.profile.id;
        let runner = s.runner.clone();
        Task::run(
            iced::stream::channel(32, async move |mut tx| {
                let result = run(data, profile, runner, targets, &mut tx).await;
                let _ = tx.send(Msg::Done(result)).await;
            }),
            Message::Update,
        )
    }

    pub fn update_library_update(&mut self, msg: Msg) -> Task<Message> {
        let Some(s) = &mut self.session else { return Task::none() };
        match msg {
            Msg::Progress(done, total) => s.update.progress = Some((done, total)),
            Msg::Done(result) => {
                s.update.progress = None;
                s.reload_library();
                match result {
                    Ok(r) if r.new_chapters > 0 => {
                        let names = r.manga_with_new.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
                        let more = r.manga_with_new.len().saturating_sub(3);
                        let tail = if more > 0 { format!(" and {more} more") } else { String::new() };
                        self.toast(format!("{} new chapters — {names}{tail}", r.new_chapters));
                    }
                    Ok(r) if !r.failed.is_empty() => {
                        tracing::warn!(?r.failed, "some manga failed to update");
                    }
                    Ok(_) => {}
                    Err(e) => self.error(format!("Library Update failed: {e}")),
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
    targets: Vec<(i64, i64, String, String)>,
    tx: &mut iced::futures::channel::mpsc::Sender<Msg>,
) -> Result<Report, String> {
    let client = runner.client().await?;
    let total = targets.len();

    // Introduce every manga the runner doesn't know yet in one go (e.g. a Library restored from a phone).
    let mut unknown = Vec::new();
    for (_, source, url, title) in &targets {
        if client.find_manga(*source, url).await.map_err(|e| e.to_string())?.is_none() {
            unknown.push((*source, url.clone(), title.clone()));
        }
    }
    client.introduce(&unknown).await.map_err(|e| e.to_string())?;

    let mut report = Report::default();
    for (i, (manga_id, source, url, title)) in targets.into_iter().enumerate() {
        let _ = tx.send(Msg::Progress(i, total)).await;
        let result = async {
            let m = client.resolve_manga(source, &url, &title).await?;
            client.fetch_manga(m.id, false, true).await
        }
        .await;
        match result {
            Ok((_, chapters)) => {
                let chapters: Vec<SourceChapter> = chapters
                    .into_iter()
                    .map(|c| SourceChapter {
                        url: c.url,
                        name: c.name,
                        scanlator: c.scanlator,
                        date_upload: c.upload_date,
                        chapter_number: c.chapter_number,
                        source_order: c.source_order,
                    })
                    .collect();
                let data = data.clone();
                let new = tokio::task::spawn_blocking(move || {
                    let store = ProfileStore::open(&data, profile)?;
                    store.sync_chapters(manga_id, &chapters)
                })
                .await
                .map_err(|e| e.to_string())?
                .map_err(|e| e.to_string())?;
                if new > 0 {
                    report.new_chapters += new;
                    report.manga_with_new.push(title);
                }
            }
            Err(e) => report.failed.push((title, e.to_string())),
        }
    }
    let _ = tx.send(Msg::Progress(total, total)).await;
    Ok(report)
}
