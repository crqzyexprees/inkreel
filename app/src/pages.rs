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

/// The usage note for translation, word for word wherever it is offered: the reader (once per
/// Profile, and as the English button's tooltip), the helper and its README, and the model
/// download screen when there is one.
pub const TRANSLATION_NOTICE: &str = "For translating manga you have legally obtained, for personal reading. \
Don't share translated pages without the rights holder's permission.";

/// A translated copy of a book, written by the `inkreel-translate` helper beside the Profile's
/// data (`<profile>/translations/<book fingerprint>/<language>/`): one image per translated page
/// and a `manifest.json` naming them. The book itself is never changed.
#[derive(Clone, Debug)]
pub struct Translation {
    dir: PathBuf,
    /// Page index in the book (0-based) to file name.
    pages: std::collections::HashMap<usize, String>,
}

impl Translation {
    /// The English copy for the book with this fingerprint, if the helper has made one.
    pub fn find(profile_dir: &Path, fingerprint: &str) -> Option<Self> {
        if fingerprint.is_empty() || !fingerprint.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let dir = profile_dir.join("translations").join(fingerprint).join("en");
        let manifest: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).ok()?).ok()?;
        let pages: std::collections::HashMap<usize, String> = manifest
            .get("pages")?
            .as_object()?
            .iter()
            .filter_map(|(k, v)| {
                let name = v.as_str()?;
                // A plain file name only: the manifest can't point outside its folder.
                (!name.is_empty() && !name.contains(['/', '\\']) && name != "..").then_some((k.parse().ok()?, name.to_owned()))
            })
            .collect();
        (!pages.is_empty()).then_some(Self { dir, pages })
    }

    /// The translated image for page `index`, when that page was translated.
    pub fn page(&self, index: usize) -> Option<PathBuf> {
        self.pages.get(&index).map(|n| self.dir.join(n))
    }

    pub fn label(&self) -> &'static str {
        "English"
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translation_notice_is_the_owners_wording() {
        assert_eq!(
            TRANSLATION_NOTICE,
            "For translating manga you have legally obtained, for personal reading. Don't share translated pages without the rights holder's permission."
        );
    }

    #[test]
    fn translation_is_found_by_fingerprint_and_stays_in_its_folder() {
        let tmp = std::env::temp_dir().join(format!("inkreel-tr-{}", std::process::id()));
        let dir = tmp.join("translations").join("00ff").join("en");
        std::fs::create_dir_all(&dir).unwrap();
        assert!(Translation::find(&tmp, "00ff").is_none(), "no manifest yet");
        std::fs::write(dir.join("manifest.json"), r#"{"pages":{"0":"0001.jpg","3":"../../x.jpg","4":"a/b.jpg"}}"#).unwrap();
        let t = Translation::find(&tmp, "00ff").unwrap();
        assert_eq!(t.page(0), Some(dir.join("0001.jpg")));
        assert_eq!(t.page(1), None, "untranslated pages fall back to the book");
        assert_eq!(t.page(3), None, "names with a path are refused");
        assert_eq!(t.page(4), None);
        assert!(Translation::find(&tmp, "../00ff").is_none());
        let _ = std::fs::remove_dir_all(&tmp);
    }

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
}
