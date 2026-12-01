//! Opt-in Downloads: chapters saved as CBZ inside the open Profile's folder, one chapter at a
//! time (pages fetched a few at a time). Downloads are never shared between Profiles.

use std::{
    collections::{HashMap, VecDeque},
    io::Write,
    path::PathBuf,
};

use iced::{
    Task,
    futures::{SinkExt, StreamExt, channel::mpsc::Sender},
    task,
};
use inkreel_core::ProfileStore;

use crate::{
    app::{App, Message, Screen},
    pages,
    runner_handle::RunnerHandle,
};

pub const DELETE_AFTER_READ_KEY: &str = "delete_after_read";
/// Pages fetched at the same time for one chapter; kept low to be polite to Sources.
const PARALLEL_PAGES: usize = 3;

#[derive(Clone, Debug)]
pub struct Job {
    pub chapter_id: i64,
    pub source: i64,
    pub manga_url: String,
    pub manga_title: String,
    pub chapter_url: String,
    pub chapter_name: String,
    pub target: PathBuf,
}

#[derive(Default)]
pub struct Queue {
    pub waiting: VecDeque<Job>,
    pub active: Option<Active>,
    pub failed: HashMap<i64, String>,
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
    pub fn is_busy(&self) -> bool {
        self.active.is_some() || !self.waiting.is_empty()
    }

    pub fn status(&self, chapter_id: i64) -> Option<ChapterStatus> {
        if let Some(a) = self.active.as_ref().filter(|a| a.job.chapter_id == chapter_id) {
            return Some(ChapterStatus::Downloading(a.done, a.total));
        }
        if self.waiting.iter().any(|j| j.chapter_id == chapter_id) {
            return Some(ChapterStatus::Queued);
        }
        self.failed.get(&chapter_id).map(|e| ChapterStatus::Failed(e.clone()))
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
            let Ok(Some(ch)) = s.store.chapter(id) else { continue };
            let Ok(Some(m)) = s.store.manga(ch.manga_id) else { continue };
            let source_name = s.source_name(m.source);
            s.downloads.failed.remove(&id);
            s.downloads.waiting.push_back(Job {
                chapter_id: id,
                source: m.source,
                manga_url: m.url.clone(),
                manga_title: m.title.clone(),
                chapter_url: ch.url.clone(),
                chapter_name: ch.name.clone(),
                target: s.store.download_target(&source_name, &m.title, &ch),
            });
            added += 1;
        }
        if added == 0 {
            return Task::none();
        }
        self.pump_downloads()
    }

    /// Cancel a queued or running download.
    pub fn cancel_download(&mut self, chapter_id: i64) -> Task<Message> {
        let Some(s) = &mut self.session else { return Task::none() };
        s.downloads.waiting.retain(|j| j.chapter_id != chapter_id);
        s.downloads.failed.remove(&chapter_id);
        if s.downloads.active.as_ref().is_some_and(|a| a.job.chapter_id == chapter_id) {
            if let Some(a) = s.downloads.active.take() {
                a.handle.abort();
                let _ = std::fs::remove_file(part_file(&a.job.target));
            }
            return self.pump_downloads();
        }
        Task::none()
    }

    fn pump_downloads(&mut self) -> Task<Message> {
        let Some(s) = &mut self.session else { return Task::none() };
        if s.downloads.active.is_some() {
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
                s.downloads.active = None;
                match result {
                    Ok((path, pages, bytes)) => {
                        let _ = s.store.record_download(chapter, &path, pages, bytes);
                        s.downloads.finished += 1;
                    }
                    Err(e) => {
                        tracing::warn!("download of chapter {chapter} failed: {e}");
                        s.downloads.failed.insert(chapter, e);
                    }
                }
                if let Screen::Manga(m) = &mut self.screen {
                    m.downloaded = s.store.downloaded_chapters(m.entry.id).unwrap_or_default();
                }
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

    // Pages already in the reader's cache are reused instead of downloaded again.
    let keys: Vec<PathBuf> = (0..total)
        .map(|i| pages::cache_file(&cache_dir, &pages::page_key(job.source, &job.manga_url, &job.chapter_url, i)))
        .collect();
    let fetches = paths.into_iter().zip(keys).enumerate().map(|(i, (path, cached))| {
        let c = c.clone();
        async move {
            match tokio::fs::read(&cached).await {
                Ok(b) => Ok(b),
                Err(_) => c.get_bytes(&path).await.map_err(|e| format!("page {}: {e}", i + 1)),
            }
        }
    });
    let mut stream = iced::futures::stream::iter(fetches).buffered(PARALLEL_PAGES);
    let mut images = Vec::with_capacity(total);
    while let Some(bytes) = stream.next().await {
        images.push(bytes?);
        let _ = tx.send(Msg::Progress { profile, chapter: job.chapter_id, done: images.len(), total }).await;
    }

    let target = job.target.clone();
    tokio::task::spawn_blocking(move || write_cbz(&job, &target, &images).map(|bytes| (target, total as i64, bytes)))
        .await
        .map_err(|e| e.to_string())?
}

/// Write the CBZ next to its final name and rename it into place only once complete, so a crash
/// or cancel never leaves a half-written chapter that looks downloaded.
fn write_cbz(job: &Job, target: &std::path::Path, images: &[Vec<u8>]) -> Result<i64, String> {
    use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};
    let dir = target.parent().ok_or("bad download path")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("couldn't create {}: {e}", dir.display()))?;
    let part = part_file(target);
    let file = std::fs::File::create(&part).map_err(|e| e.to_string())?;
    let mut zip = ZipWriter::new(std::io::BufWriter::new(file));
    // Images are already compressed; storing them keeps writes and reads fast.
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let width = images.len().to_string().len().max(3);
    for (i, bytes) in images.iter().enumerate() {
        let ext = image::guess_format(bytes).ok().and_then(|f| f.extensions_str().first().copied()).unwrap_or("jpg");
        zip.start_file(format!("{:0width$}.{ext}", i + 1), opts).map_err(|e| e.to_string())?;
        zip.write_all(bytes).map_err(|e| e.to_string())?;
    }
    // ComicInfo.xml, which Mihon and most comic readers understand.
    zip.start_file("ComicInfo.xml", opts).map_err(|e| e.to_string())?;
    let info = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<ComicInfo>\n  <Title>{}</Title>\n  <Series>{}</Series>\n  <PageCount>{}</PageCount>\n</ComicInfo>\n",
        xml_escape(&job.chapter_name),
        xml_escape(&job.manga_title),
        images.len()
    );
    zip.write_all(info.as_bytes()).map_err(|e| e.to_string())?;
    let mut w = zip.finish().map_err(|e| e.to_string())?;
    w.flush().map_err(|e| e.to_string())?;
    drop(w);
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
            chapter_url: "/c".into(),
            chapter_name: "Ch. 1".into(),
            target: target.clone(),
        };
        let mut png = Vec::new();
        image::RgbImage::new(2, 2).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        write_cbz(&job, &target, &[png.clone(), png.clone()]).unwrap();
        assert!(!part_file(&target).exists());
        let names = cbz_pages(&target).unwrap();
        assert_eq!(names, ["001.png", "002.png"]);
        assert_eq!(cbz_read(&target, &names[1]).unwrap(), png);
        let _ = std::fs::remove_dir_all(dir);
    }
}
