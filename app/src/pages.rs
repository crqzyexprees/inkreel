//! Chapter pages: fetched through the runner, cached on disk (size-capped), decoded off the UI
//! thread, scaled to the display, and sliced so very tall webtoon strips fit GPU texture limits.

use std::{
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    time::SystemTime,
};

use iced::widget::image::Handle;
use inkreel_runner::AnyEngine as Client;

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
    /// Dominant color along the page's left/right margins (`None` when the edges have no
    /// uniform border, e.g. full-bleed color illustrations).
    pub bg_color: Option<[u8; 3]>,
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

/// Raw page bytes, from the disk cache or the runner (which retries transient errors).
pub async fn fetch(client: Option<Client>, path: String, cache: PathBuf) -> Result<Vec<u8>, String> {
    if let Some(bytes) = cached(&cache).await {
        return Ok(bytes);
    }
    let client = client.ok_or("not available offline")?;
    let bytes = client.get_bytes(&path).await.map_err(|e| e.to_string())?;
    write_atomic(&cache, &bytes).await;
    Ok(bytes)
}

/// A page already in the disk cache; reading it counts as a use for [`trim_cache`].
pub async fn cached(cache: &Path) -> Option<Vec<u8>> {
    let bytes = tokio::fs::read(cache).await.ok()?;
    // Refresh mtime so the cache trims least-recently-read pages first.
    let _ = std::fs::File::open(cache).and_then(|f| f.set_modified(SystemTime::now()));
    Some(bytes)
}

/// Fetch and decode a page off the UI thread. A cached file that doesn't decode is deleted, so
/// Retry fetches it again instead of failing on the same broken bytes.
pub async fn load(client: Option<Client>, path: String, cache: PathBuf, max_width: u32) -> Result<DecodedPage, String> {
    let bytes = fetch(client, path, cache.clone()).await?;
    let decoded = tokio::task::spawn_blocking(move || decode(&bytes, max_width)).await.map_err(|e| e.to_string())?;
    if decoded.is_err() {
        let _ = tokio::fs::remove_file(&cache).await;
    }
    decoded
}

/// Write a cache file so it is either whole or absent: the bytes go to a temporary file in the
/// same folder, which is then renamed into place. A crash or a cancelled task can leave a stray
/// `.part` file (trimmed like any other), never a half-written image under the real name.
/// Errors are ignored: a cache that can't be written only costs a re-fetch.
pub async fn write_atomic(path: &Path, bytes: &[u8]) {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let Some(dir) = path.parent() else { return };
    let _ = tokio::fs::create_dir_all(dir).await;
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = dir.join(format!(".{name}.{}-{n}.part", std::process::id()));
    if tokio::fs::write(&tmp, bytes).await.is_ok() && tokio::fs::rename(&tmp, path).await.is_err() {
        let _ = tokio::fs::remove_file(&tmp).await;
    }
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
    let bg_color = sample_border_color(&rgba);
    let mut slices = Vec::new();
    let mut y = 0;
    while y < h {
        let sh = MAX_SLICE.min(h - y);
        let part = image::imageops::crop_imm(&rgba, 0, y, w, sh).to_image();
        slices.push(Slice { handle: Handle::from_rgba(w, sh, part.into_raw()), width: w, height: sh });
        y += sh;
    }
    DecodedPage { slices, width: w, height: h, bg_color }
}

/// Samples the left and right edges of a page to find its dominant margin color.
/// Returns `None` when the edges are too varied (no uniform margin).
pub fn sample_border_color(rgba: &image::RgbaImage) -> Option<[u8; 3]> {
    let (w, h) = rgba.dimensions();
    if w < 2 || h < 2 {
        return None;
    }
    let left_x = if w >= 4 { 1 } else { 0 };
    let right_x = if w >= 4 { w - 2 } else { w - 1 };
    let steps = h.min(48);
    let mut buckets: std::collections::HashMap<(u8, u8, u8), (u32, u32, u32, u32)> = std::collections::HashMap::new();
    let mut total = 0u32;
    for s in 0..steps {
        let y = (s * (h - 1)) / (steps - 1).max(1);
        for x in [left_x, right_x] {
            let p = rgba.get_pixel(x, y).0;
            if p[3] < 128 {
                continue;
            }
            let key = (p[0] >> 4, p[1] >> 4, p[2] >> 4);
            let entry = buckets.entry(key).or_default();
            entry.0 += 1;
            entry.1 += p[0] as u32;
            entry.2 += p[1] as u32;
            entry.3 += p[2] as u32;
            total += 1;
        }
    }
    if total == 0 {
        return None;
    }
    let (_, (count, sr, sg, sb)) = buckets.into_iter().max_by_key(|(_, v)| v.0)?;
    if count * 100 < total * 35 {
        return None;
    }
    Some([(sr / count) as u8, (sg / count) as u8, (sb / count) as u8])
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

#[cfg(test)]
mod tests {
    use super::*;

    fn tiny_png() -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(4, 6, image::Rgba([200, 10, 10, 255]));
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn files(dir: &Path) -> Vec<String> {
        let mut v: Vec<_> =
            std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    #[tokio::test]
    async fn atomic_write_leaves_only_the_final_file() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("sub").join("abc");
        write_atomic(&target, b"one").await;
        write_atomic(&target, b"two").await;
        assert_eq!(std::fs::read(&target).unwrap(), b"two");
        assert_eq!(files(&dir.path().join("sub")), vec!["abc"], "no .part files left behind");
    }

    #[tokio::test]
    async fn a_cached_page_that_does_not_decode_is_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("page");
        std::fs::write(&cache, b"half an image").unwrap();
        assert!(load(None, String::new(), cache.clone(), 800).await.is_err());
        assert!(!cache.exists(), "the broken file is gone, so Retry fetches it again");
    }

    #[tokio::test]
    async fn a_good_cached_page_loads_offline() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("page");
        std::fs::write(&cache, tiny_png()).unwrap();
        let page = load(None, String::new(), cache.clone(), 800).await.unwrap();
        assert_eq!((page.width, page.height), (4, 6));
        assert!(cache.exists());
    }

    #[test]
    fn trim_keeps_the_newest_files_under_the_cap() {
        let dir = tempfile::tempdir().unwrap();
        for (i, name) in ["old", "mid", "new"].iter().enumerate() {
            let p = dir.path().join(name);
            std::fs::write(&p, vec![0u8; 100]).unwrap();
            let t = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000 + i as u64 * 10);
            std::fs::File::open(&p).unwrap().set_modified(t).unwrap();
        }
        trim_cache(dir.path(), 250);
        assert_eq!(files(dir.path()), vec!["mid", "new"]);
    }

    #[test]
    fn sample_border_color_finds_dominant_margin_and_skips_noisy_edges() {
        // White page with a dark panel bleeding onto 20% of the edge -> still picks white.
        let mut white = image::RgbaImage::from_pixel(40, 100, image::Rgba([250, 248, 244, 255]));
        for y in 0..20 {
            white.put_pixel(1, y, image::Rgba([15, 15, 15, 255]));
            white.put_pixel(38, y, image::Rgba([15, 15, 15, 255]));
        }
        assert_eq!(sample_border_color(&white), Some([250, 248, 244]));

        // Black-margined night chapter -> picks black.
        let dark = image::RgbaImage::from_pixel(40, 100, image::Rgba([12, 12, 14, 255]));
        assert_eq!(sample_border_color(&dark), Some([12, 12, 14]));

        // Rainbow full-bleed illustration -> no dominant margin -> None.
        let mut noisy = image::RgbaImage::new(40, 48);
        for y in 0..48 {
            let r = ((y * 37) % 256) as u8;
            let g = ((y * 83) % 256) as u8;
            let b = ((y * 131) % 256) as u8;
            noisy.put_pixel(1, y, image::Rgba([r, g, b, 255]));
            noisy.put_pixel(38, y, image::Rgba([b, r, g, 255]));
        }
        assert_eq!(sample_border_color(&noisy), None);
    }
}
