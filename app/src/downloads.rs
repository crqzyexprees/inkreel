//! Opt-in Downloads: chapters saved as CBZ inside the open Profile's folder, one chapter at a
//! time (pages fetched a few at a time). Downloads are never shared between Profiles.
//!
//! The Download queue (waiting and failed chapters, and whether it's paused) is saved in the
//! Profile after every change. It waits while another Profile is open, because only one
//! runner ever runs (ADR 0003), and carries on when its own Profile opens again.
//!
//! Each page goes into the page cache as soon as it arrives, so a download that fails or is
//! paused part-way picks up where it stopped, and only one page at a time is held in memory
//! while the CBZ is written.

use std::{collections::VecDeque, io::Write, path::PathBuf};

use iced::{
    Task,
    futures::{SinkExt, StreamExt, channel::mpsc::Sender},
    task,
};
use inkreel_core::ProfileStore;

use crate::{
    app::{App, Message, Screen, Session},
    pages,
    runner_handle::RunnerHandle,
};

pub const DELETE_AFTER_READ_KEY: &str = "delete_after_read";
/// Pages fetched at the same time for one chapter; kept low to be polite to Sources.
const PARALLEL_PAGES: usize = 3;

#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub chapter_id: i64,
    pub source: i64,
    pub manga_url: String,
    /// The Source's own title (edits don't rename folders, or change what the runner is asked).
    pub manga_title: String,
    /// The title as shown (edited or not).
    pub shown_title: String,
    pub chapter_url: String,
    pub chapter_name: String,
    pub target: PathBuf,
}

#[derive(Default)]
pub struct Queue {
    pub waiting: VecDeque<Job>,
    pub active: Option<Active>,
    /// Chapters whose download failed, with why (oldest first).
    pub failed: Vec<(Job, String)>,
    /// Paused by the person: nothing new starts until Resume.
    pub paused: bool,
    /// Held while the runner is stopped to write its settings: like a pause, but not the
    /// person's, so it isn't saved or shown, and ends by itself.
    pub held: bool,
    /// Chapters finished since the queue last emptied (for the "done" toast).
    finished: usize,
}

pub struct Active {
    pub job: Job,
    pub done: usize,
    pub total: usize,
    handle: task::Handle,
}

impl Queue {
    /// The queue as saved in the Profile: the running chapter first (so it resumes first),
    /// then the waiting ones, then the failed ones with why.
    fn saved(&self) -> Vec<(i64, Option<&str>)> {
        self.active
            .iter()
            .map(|a| (a.job.chapter_id, None))
            .chain(self.waiting.iter().map(|j| (j.chapter_id, None)))
            .chain(self.failed.iter().map(|(j, e)| (j.chapter_id, Some(e.as_str()))))
            .collect()
    }

    /// Downloads running or about to run (a paused queue isn't busy).
    pub fn is_busy(&self) -> bool {
        self.active.is_some() || (!self.paused && !self.held && !self.waiting.is_empty())
    }

    /// Anything for the Downloads view to show.
    pub fn has_anything(&self) -> bool {
        self.active.is_some() || !self.waiting.is_empty() || !self.failed.is_empty()
    }

    pub fn status(&self, chapter_id: i64) -> Option<ChapterStatus> {
        if let Some(a) = self.active.as_ref().filter(|a| a.job.chapter_id == chapter_id) {
            return Some(ChapterStatus::Downloading(a.done, a.total));
        }
        if self.waiting.iter().any(|j| j.chapter_id == chapter_id) {
            return Some(ChapterStatus::Queued);
        }
        self.failed.iter().find(|(j, _)| j.chapter_id == chapter_id).map(|(_, e)| ChapterStatus::Failed(e.clone()))
    }

    /// Move failed chapters (all, or one) back to the end of the queue.
    fn retry(&mut self, chapter_id: Option<i64>) -> usize {
        let (again, keep): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.failed).into_iter().partition(|(j, _)| chapter_id.is_none_or(|id| j.chapter_id == id));
        self.failed = keep;
        let n = again.len();
        self.waiting.extend(again.into_iter().map(|(j, _)| j));
        n
    }

    /// The manga's title was edited: show the new one in the queue.
    pub fn retitle(&mut self, source: i64, manga_url: &str, title: &str) {
        let jobs = self.waiting.iter_mut().chain(self.active.as_mut().map(|a| &mut a.job)).chain(self.failed.iter_mut().map(|f| &mut f.0));
        for job in jobs.filter(|j| j.source == source && j.manga_url == manga_url) {
            job.shown_title = title.to_owned();
        }
    }

    /// Stop the running download and put it back at the front of the queue (its pages stay
    /// in the page cache, so it resumes where it was).
    pub fn pause(&mut self) {
        self.paused = true;
        self.stop_active();
    }

    /// Step aside while the runner is stopped (see `held`), without touching the person's Pause.
    pub fn hold(&mut self) {
        self.held = true;
        self.stop_active();
    }

    fn stop_active(&mut self) {
        if let Some(a) = self.active.take() {
            a.handle.abort();
            let _ = std::fs::remove_file(part_file(&a.job.target));
            self.waiting.push_front(a.job);
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ChapterStatus {
    Queued,
    Downloading(usize, usize),
    Failed(String),
}

#[derive(Clone, Debug)]
pub enum Msg {
    Progress { profile: i64, chapter: i64, done: usize, total: usize },
    Finished { profile: i64, chapter: i64, result: Result<(PathBuf, i64, i64), String> },
    /// Open the Downloads view.
    Show,
    /// Leave the Downloads view.
    Back,
    Cancel(i64),
    Retry(i64),
    RetryAll,
    ClearFailed,
    Pause,
    Resume,
}

/// What it takes to download a chapter, from the Profile's store.
fn job(s: &Session, chapter_id: i64) -> Option<Job> {
    let ch = s.store.chapter(chapter_id).ok()??;
    let m = s.store.manga(ch.manga_id).ok()??;
    let source_name = s.source_name(m.source);
    Some(Job {
        chapter_id,
        source: m.source,
        target: s.store.download_target(&source_name, &m.source_title, &ch),
        manga_url: m.url,
        manga_title: m.source_title,
        // Listed under the merged manga it's a Source of.
        shown_title: s.store.merged_for(m.id).ok().flatten().and_then(|id| s.store.manga(id).ok().flatten()).map_or(m.title, |merged| merged.title),
        chapter_url: ch.url,
        chapter_name: ch.name,
    })
}

impl Session {
    /// Save the Download queue (and whether it's paused) in the Profile.
    pub fn save_download_queue(&self) {
        if let Err(e) = self.store.save_download_queue(&self.downloads.saved()) {
            tracing::warn!("couldn't save the Download queue: {e}");
        }
        let _ = self.store.set_download_queue_paused(self.downloads.paused);
    }

    /// Bring back the Download queue saved when this Profile was last open. Chapters that
    /// were downloaded meanwhile, or are gone, are dropped.
    pub fn load_download_queue(&mut self) {
        self.downloads.paused = self.store.download_queue_paused();
        for (id, error) in self.store.download_queue().unwrap_or_default() {
            if self.store.download_path(id).ok().flatten().is_some() {
                continue;
            }
            let Some(job) = job(self, id) else { continue };
            match error {
                Some(e) => self.downloads.failed.push((job, e)),
                None => self.downloads.waiting.push_back(job),
            }
        }
    }
}

impl App {
    /// Queue chapters for download (skips ones already downloaded or queued).
    pub fn enqueue_downloads(&mut self, chapter_ids: &[i64]) -> Task<Message> {
        let Some(s) = &mut self.session else { return Task::none() };
        let mut added = 0;
        for &id in chapter_ids {
            if s.downloads.status(id).is_some_and(|st| !matches!(st, ChapterStatus::Failed(_)))
                || s.store.download_path(id).ok().flatten().is_some()
            {
                continue;
            }
            let Some(job) = job(s, id) else { continue };
            s.downloads.failed.retain(|(j, _)| j.chapter_id != id);
            s.downloads.waiting.push_back(job);
            added += 1;
        }
        if added == 0 {
            return Task::none();
        }
        s.save_download_queue();
        if s.downloads.paused {
            self.toast("Added to the Download queue (paused)");
        }
        self.pump_downloads()
    }

    /// Start the Download queue saved for the Profile that just opened, unless it was paused.
    pub fn resume_saved_downloads(&mut self) -> Task<Message> {
        let Some(s) = &mut self.session else { return Task::none() };
        s.load_download_queue();
        self.pump_downloads()
    }

    /// Cancel a queued or running download.
    pub fn cancel_download(&mut self, chapter_id: i64) -> Task<Message> {
        let Some(s) = &mut self.session else { return Task::none() };
        s.downloads.waiting.retain(|j| j.chapter_id != chapter_id);
        s.downloads.failed.retain(|(j, _)| j.chapter_id != chapter_id);
        let was_running = s.downloads.active.as_ref().is_some_and(|a| a.job.chapter_id == chapter_id);
        if was_running && let Some(a) = s.downloads.active.take() {
            a.handle.abort();
            let _ = std::fs::remove_file(part_file(&a.job.target));
        }
        s.save_download_queue();
        if was_running { self.pump_downloads() } else { Task::none() }
    }

    pub fn pump_downloads(&mut self) -> Task<Message> {
        let Some(s) = &mut self.session else { return Task::none() };
        if s.downloads.active.is_some() || s.downloads.paused || s.downloads.held {
            return Task::none();
        }
        let Some(job) = s.downloads.waiting.pop_front() else {
            let n = std::mem::take(&mut s.downloads.finished);
            if n > 0 {
                self.toast(if n == 1 { "Downloaded 1 chapter".to_owned() } else { format!("Downloaded {n} chapters") });
            }
            return Task::none();
        };
        let profile = s.profile.id;
        let runner = s.runner.clone();
        let cache_dir = s.store.covers_dir().parent().expect("profile dir").join("pages");
        let j = job.clone();
        let (task, handle) = Task::run(
            iced::stream::channel(16, async move |mut tx| {
                let chapter = j.chapter_id;
                let result = download(j, runner, cache_dir, profile, &mut tx).await;
                let _ = tx.send(Msg::Finished { profile, chapter, result }).await;
            }),
            Message::Download,
        )
        .abortable();
        s.downloads.active = Some(Active { job, done: 0, total: 0, handle: handle.abort_on_drop() });
        task
    }

    pub fn update_downloads(&mut self, msg: Msg) -> Task<Message> {
        let Some(s) = &mut self.session else { return Task::none() };
        match msg {
            Msg::Progress { profile, chapter, done, total } => {
                if profile == s.profile.id {
                    if let Some(a) = s.downloads.active.as_mut().filter(|a| a.job.chapter_id == chapter) {
                        a.done = done;
                        a.total = total;
                    }
                }
                Task::none()
            }
            Msg::Finished { profile, chapter, result } => {
                if profile != s.profile.id || !s.downloads.active.as_ref().is_some_and(|a| a.job.chapter_id == chapter) {
                    return Task::none();
                }
                let Some(active) = s.downloads.active.take() else { return Task::none() };
                match result {
                    Ok((path, pages, bytes)) => {
                        let _ = s.store.record_download(chapter, &path, pages, bytes);
                        s.downloads.finished += 1;
                    }
                    Err(e) => {
                        tracing::warn!("download of chapter {chapter} failed: {e}");
                        s.downloads.failed.push((active.job, e));
                    }
                }
                s.save_download_queue();
                if let Screen::Manga(m) = &mut self.screen {
                    m.downloaded = s.store.downloaded_chapters(m.entry.id).unwrap_or_default();
                }
                self.pump_downloads()
            }
            Msg::Show => {
                if !matches!(self.screen, Screen::Downloads(_)) {
                    let back = std::mem::replace(&mut self.screen, Screen::Library(Default::default()));
                    self.screen = Screen::Downloads(crate::screens::downloads::State { back: Some(Box::new(back)) });
                }
                Task::none()
            }
            Msg::Back => {
                let Screen::Downloads(st) = &mut self.screen else { return Task::none() };
                match st.back.take() {
                    Some(back) => {
                        self.screen = *back;
                        // Chapters may have finished downloading meanwhile.
                        if let (Screen::Manga(m), Some(s)) = (&mut self.screen, &self.session) {
                            m.downloaded = s.store.downloaded_chapters(m.entry.id).unwrap_or_default();
                        }
                        Task::none()
                    }
                    None => self.navigate(crate::app::Tab::Home),
                }
            }
            Msg::Cancel(id) => self.cancel_download(id),
            Msg::Retry(id) => {
                s.downloads.retry(Some(id));
                s.save_download_queue();
                self.pump_downloads()
            }
            Msg::RetryAll => {
                s.downloads.retry(None);
                s.save_download_queue();
                self.pump_downloads()
            }
            Msg::ClearFailed => {
                s.downloads.failed.clear();
                s.save_download_queue();
                Task::none()
            }
            Msg::Pause => {
                s.downloads.pause();
                s.save_download_queue();
                Task::none()
            }
            Msg::Resume => {
                s.downloads.paused = false;
                s.save_download_queue();
                self.pump_downloads()
            }
        }
    }
}

fn part_file(target: &std::path::Path) -> PathBuf {
    let mut p = target.as_os_str().to_owned();
    p.push(".part");
    PathBuf::from(p)
}

async fn download(
    job: Job,
    runner: RunnerHandle,
    cache_dir: PathBuf,
    profile: i64,
    tx: &mut Sender<Msg>,
) -> Result<(PathBuf, i64, i64), String> {
    let c = runner.client().await?;
    let m = c.resolve_manga(job.source, &job.manga_url, &job.manga_title).await.map_err(|e| e.to_string())?;
    let (_, mut chapters) = c.fetch_manga(m.id, false, false).await.map_err(|e| e.to_string())?;
    if !chapters.iter().any(|ch| ch.url == job.chapter_url) {
        chapters = c.fetch_manga(m.id, false, true).await.map_err(|e| e.to_string())?.1;
    }
    let ch = chapters.iter().find(|ch| ch.url == job.chapter_url).ok_or("this chapter is no longer on the Source")?;
    let paths = c.chapter_pages(ch.id).await.map_err(|e| e.to_string())?;
    if paths.is_empty() {
        return Err("this chapter has no pages".into());
    }
    let total = paths.len();
    let _ = tx.send(Msg::Progress { profile, chapter: job.chapter_id, done: 0, total }).await;

    // Pages already in the page cache (read before, or fetched by an earlier try) are reused.
    let files: Vec<PathBuf> = (0..total)
        .map(|i| pages::cache_file(&cache_dir, &pages::page_key(job.source, &job.manga_url, &job.chapter_url, i)))
        .collect();
    let fetches = paths.into_iter().zip(files.clone()).enumerate().map(|(i, (path, file))| {
        let c = c.clone();
        async move {
            if tokio::fs::metadata(&file).await.is_ok_and(|m| m.len() > 0) {
                return Ok(());
            }
            // `get_bytes` retries transient errors, so one hiccup doesn't fail the chapter.
            let bytes = c.get_bytes(&path).await.map_err(|e| format!("page {}: {e}", i + 1))?;
            pages::write_atomic(&file, &bytes).await;
            if tokio::fs::metadata(&file).await.is_err() {
                return Err(format!("page {}: couldn't save it (is the disk full?)", i + 1));
            }
            Ok(())
        }
    });
    let mut stream = iced::futures::stream::iter(fetches).buffer_unordered(PARALLEL_PAGES);
    let mut done = 0;
    while let Some(r) = stream.next().await {
        r?;
        done += 1;
        let _ = tx.send(Msg::Progress { profile, chapter: job.chapter_id, done, total }).await;
    }

    let target = job.target.clone();
    tokio::task::spawn_blocking(move || {
        let bytes = write_cbz(&job, &target, &files)?;
        // The CBZ is what the reader opens from now on: don't keep a second copy in the cache.
        for f in &files {
            let _ = std::fs::remove_file(f);
        }
        Ok((target, total as i64, bytes))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Write the CBZ from page files, one page in memory at a time. It is written next to its final
/// name and renamed into place only once complete, so a crash or cancel never leaves a
/// half-written chapter that looks downloaded.
fn write_cbz(job: &Job, target: &std::path::Path, files: &[PathBuf]) -> Result<i64, String> {
    use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};
    let dir = target.parent().ok_or("bad download path")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("couldn't create {}: {e}", dir.display()))?;
    let part = part_file(target);
    let file = std::fs::File::create(&part).map_err(|e| e.to_string())?;
    let mut zip = ZipWriter::new(std::io::BufWriter::new(file));
    // Images are already compressed; storing them keeps writes and reads fast.
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let width = files.len().to_string().len().max(3);
    let written = (|| {
        for (i, f) in files.iter().enumerate() {
            let bytes = std::fs::read(f).map_err(|e| format!("page {} went missing before it was saved: {e}", i + 1))?;
            let ext = image::guess_format(&bytes).ok().and_then(|f| f.extensions_str().first().copied()).unwrap_or("jpg");
            zip.start_file(format!("{:0width$}.{ext}", i + 1), opts).map_err(|e| e.to_string())?;
            zip.write_all(&bytes).map_err(|e| e.to_string())?;
        }
        // ComicInfo.xml, which Mihon and most comic readers understand.
        zip.start_file("ComicInfo.xml", opts).map_err(|e| e.to_string())?;
        let info = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<ComicInfo>\n  <Title>{}</Title>\n  <Series>{}</Series>\n  <PageCount>{}</PageCount>\n</ComicInfo>\n",
            xml_escape(&job.chapter_name),
            xml_escape(&job.manga_title),
            files.len()
        );
        zip.write_all(info.as_bytes()).map_err(|e| e.to_string())?;
        let mut w = zip.finish().map_err(|e| e.to_string())?;
        w.flush().map_err(|e| e.to_string())?;
        Ok::<_, String>(())
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    std::fs::rename(&part, target).map_err(|e| e.to_string())?;
    Ok(std::fs::metadata(target).map(|m| m.len() as i64).unwrap_or(0))
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Image entries of a CBZ in reading order.
pub fn cbz_pages(path: &std::path::Path) -> Result<Vec<String>, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("couldn't open the download: {e}"))?;
    let zip = zip::ZipArchive::new(std::io::BufReader::new(file)).map_err(|e| e.to_string())?;
    let mut names: Vec<String> = zip
        .file_names()
        .filter_map(|n| n.ok().map(|n| n.into_owned()))
        .filter(|n| {
            let l = n.to_ascii_lowercase();
            !l.ends_with('/') && [".jpg", ".jpeg", ".png", ".webp", ".gif", ".avif"].iter().any(|e| l.ends_with(e))
        })
        .collect();
    names.sort_by(|a, b| natural_cmp(a, b));
    Ok(names)
}

pub fn cbz_read(path: &std::path::Path, name: &str) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|e| format!("couldn't open the download: {e}"))?;
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).map_err(|e| e.to_string())?;
    let mut entry = zip.by_name(name).map_err(|e| e.to_string())?;
    let mut buf = Vec::with_capacity(entry.size() as usize);
    entry.read_to_end(&mut buf).map_err(|e| e.to_string())?;
    Ok(buf)
}

/// "page2" before "page10".
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut a, mut b) = (a.as_bytes(), b.as_bytes());
    loop {
        match (a.first(), b.first()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, _) => return std::cmp::Ordering::Less,
            (_, None) => return std::cmp::Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let na = a.iter().take_while(|c| c.is_ascii_digit()).count();
                let nb = b.iter().take_while(|c| c.is_ascii_digit()).count();
                let (da, db) = (trim_zeros(&a[..na]), trim_zeros(&b[..nb]));
                let ord = da.len().cmp(&db.len()).then(da.cmp(db));
                if ord != std::cmp::Ordering::Equal {
                    return ord;
                }
                a = &a[na..];
                b = &b[nb..];
            }
            (Some(x), Some(y)) => {
                let ord = x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase());
                if ord != std::cmp::Ordering::Equal {
                    return ord;
                }
                a = &a[1..];
                b = &b[1..];
            }
        }
    }
}

fn trim_zeros(d: &[u8]) -> &[u8] {
    let n = d.iter().take_while(|c| **c == b'0').count();
    &d[n.min(d.len().saturating_sub(1))..]
}

/// Delete a finished chapter's download if the Profile turned on "delete after reading".
pub fn maybe_delete_after_read(store: &ProfileStore, chapter_id: i64) {
    if store.setting(DELETE_AFTER_READ_KEY).ok().flatten().as_deref() == Some("1") {
        let _ = store.delete_download(chapter_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_order() {
        let mut v = vec!["10.jpg", "2.jpg", "1.jpg", "001a.png", "page11.png", "page9.png"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, ["1.jpg", "001a.png", "2.jpg", "10.jpg", "page9.png", "page11.png"]);
    }

    #[test]
    fn cbz_roundtrip() {
        let dir = std::env::temp_dir().join(format!("inkreel-cbz-{}", std::process::id()));
        let target = dir.join("ch.cbz");
        let job = Job {
            chapter_id: 1,
            source: 1,
            manga_url: "/m".into(),
            manga_title: "A & B".into(),
            shown_title: "Edited".into(),
            chapter_url: "/c".into(),
            chapter_name: "Ch. 1".into(),
            target: target.clone(),
        };
        let mut png = Vec::new();
        image::RgbImage::new(2, 2).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        let pages: Vec<PathBuf> = (0..2).map(|i| dir.join(format!("p{i}"))).collect();
        for p in &pages {
            std::fs::write(p, &png).unwrap();
        }
        write_cbz(&job, &target, &pages).unwrap();
        assert!(!part_file(&target).exists());
        let names = cbz_pages(&target).unwrap();
        assert_eq!(names, ["001.png", "002.png"]);
        assert_eq!(cbz_read(&target, &names[1]).unwrap(), png);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_missing_page_leaves_no_cbz_behind() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("out").join("ch.cbz");
        let job = Job {
            chapter_id: 1,
            source: 1,
            manga_url: "/m".into(),
            manga_title: "M".into(),
            shown_title: "M".into(),
            chapter_url: "/c".into(),
            chapter_name: "C".into(),
            target: target.clone(),
        };
        let there = dir.path().join("p0");
        std::fs::write(&there, b"x").unwrap();
        let err = write_cbz(&job, &target, &[there, dir.path().join("gone")]).unwrap_err();
        assert!(err.contains("page 2"), "{err}");
        assert!(!target.exists() && !part_file(&target).exists());
    }

    fn job(id: i64) -> Job {
        Job {
            chapter_id: id,
            source: 1,
            manga_url: "/m".into(),
            manga_title: "M".into(),
            shown_title: "M".into(),
            chapter_url: format!("/c{id}"),
            chapter_name: format!("C{id}"),
            target: PathBuf::from(format!("/nowhere/{id}.cbz")),
        }
    }

    #[test]
    fn an_edited_title_shows_in_the_queue_but_not_on_disk() {
        let mut q = Queue::default();
        q.waiting.extend([job(1), Job { manga_url: "/other".into(), ..job(2) }]);
        q.failed = vec![(job(3), "x".into())];
        q.retitle(1, "/m", "Mine");
        assert_eq!(q.waiting.iter().map(|j| j.shown_title.as_str()).collect::<Vec<_>>(), ["Mine", "M"]);
        assert_eq!((q.failed[0].0.shown_title.as_str(), q.failed[0].0.manga_title.as_str()), ("Mine", "M"));
    }

    #[test]
    fn retry_moves_failed_chapters_back_to_the_queue() {
        let mut q = Queue::default();
        q.failed = vec![(job(1), "a".into()), (job(2), "b".into()), (job(3), "c".into())];
        assert_eq!(q.status(2), Some(ChapterStatus::Failed("b".into())));
        assert_eq!(q.retry(Some(2)), 1);
        assert_eq!(q.status(2), Some(ChapterStatus::Queued));
        assert_eq!(q.failed.len(), 2);
        assert_eq!(q.retry(None), 2);
        assert!(q.failed.is_empty());
        assert_eq!(q.waiting.iter().map(|j| j.chapter_id).collect::<Vec<_>>(), [2, 1, 3]);
    }

    #[test]
    fn saved_queue_puts_the_running_chapter_first_and_keeps_failures() {
        let mut q = Queue::default();
        q.waiting.extend([job(2), job(3)]);
        q.failed.push((job(4), "HTTP 500".into()));
        q.waiting.push_front(job(1));
        assert_eq!(q.saved(), vec![(1, None), (2, None), (3, None), (4, Some("HTTP 500"))]);
        // Pausing puts the running chapter back in front, so the saved order doesn't change.
        q.pause();
        assert_eq!(q.saved()[0], (1, None));
    }

    #[test]
    fn a_paused_queue_is_not_busy() {
        let mut q = Queue::default();
        q.waiting.push_back(job(1));
        assert!(q.is_busy());
        q.pause();
        assert!(!q.is_busy(), "the runner may sleep while Downloads are paused");
        assert!(q.has_anything());
    }

    /// Holding the queue for a settings write isn't the person's Pause: it isn't saved, and
    /// neither undoes nor overrides a Pause pressed meanwhile.
    #[test]
    fn holding_the_queue_leaves_the_persons_pause_alone() {
        let mut q = Queue::default();
        q.waiting.push_back(job(1));
        q.hold();
        assert!(!q.is_busy());
        assert!(!q.paused, "a hold must not be saved as a pause");
        q.pause();
        q.held = false;
        assert!(q.paused && !q.is_busy(), "a Pause pressed during the hold stays");
    }
}
