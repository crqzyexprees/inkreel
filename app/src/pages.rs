//! Chapter pages: fetched through the runner, cached on disk (size-capped), decoded off the UI
//! thread, scaled to the display, and sliced so very tall webtoon strips fit GPU texture limits.

use std::{
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    time::SystemTime,
};

use iced::widget::image::Handle;
use inkreel_runner::Client;

/// Max slice height; GPUs commonly limit textures to 8192 px, so stay well under.
const MAX_SLICE: u32 = 4096;

#[derive(Clone, Debug)]
pub struct Slice {
    pub handle: Handle,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug)]
pub struct DecodedPage {
    pub slices: Vec<Slice>,
    pub width: u32,
    pub height: u32,
}

/// Cache key for one page of a chapter (shared by the reader and Downloads).
pub fn page_key(source: i64, manga_url: &str, chapter_url: &str, index: usize) -> String {
    format!("{source}|{manga_url}|{chapter_url}|{index}")
}

pub fn cache_file(cache_dir: &Path, key: &str) -> PathBuf {
    let mut h = DefaultHasher::new();
    key.hash(&mut h);
    cache_dir.join(format!("{:016x}", h.finish()))
}

/// Raw page bytes, from the disk cache or the runner.
pub async fn fetch(client: Option<Client>, path: String, cache: PathBuf) -> Result<Vec<u8>, String> {
    if let Ok(bytes) = tokio::fs::read(&cache).await {
        // Refresh mtime so the cache trims least-recently-read pages first.
        let _ = std::fs::File::open(&cache).and_then(|f| f.set_modified(SystemTime::now()));
        return Ok(bytes);
    }
    let client = client.ok_or("not available offline")?;
    let bytes = client.get_bytes(&path).await.map_err(|e| e.to_string())?;
    if let Some(dir) = cache.parent() {
        let _ = tokio::fs::create_dir_all(dir).await;
    }
    let _ = tokio::fs::write(&cache, &bytes).await;
    Ok(bytes)
}

/// Decode and scale to `max_width` (never upscaling), then slice tall images.
pub fn decode(bytes: &[u8], max_width: u32) -> Result<DecodedPage, String> {
    let img = image::load_from_memory(bytes).map_err(|e| format!("couldn't read page image: {e}"))?;
    Ok(from_image(img, max_width))
}

/// Scale an already-decoded image to `max_width` (never upscaling) and slice it.
pub fn from_image(img: image::DynamicImage, max_width: u32) -> DecodedPage {
    let img = if img.width() > max_width {
        img.resize(max_width, u32::MAX, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut slices = Vec::new();
    let mut y = 0;
    while y < h {
        let sh = MAX_SLICE.min(h - y);
        let part = image::imageops::crop_imm(&rgba, 0, y, w, sh).to_image();
        slices.push(Slice { handle: Handle::from_rgba(w, sh, part.into_raw()), width: w, height: sh });
        y += sh;
    }
    DecodedPage { slices, width: w, height: h }
}

/// Keep the page cache under `max_bytes`, deleting least-recently-read pages first.
pub fn trim_cache(dir: &Path, max_bytes: u64) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(SystemTime, u64, PathBuf)> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            Some((m.modified().ok()?, m.len(), e.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort_by_key(|f| f.0);
    for (_, len, path) in files {
        if total <= max_bytes {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total -= len;
        }
    }
}
