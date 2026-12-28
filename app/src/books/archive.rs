//! CBR (RAR), CB7 (7-Zip) and CBT (TAR) through libarchive (BSD; its RAR reader is an
//! independent implementation, not RarLab's UnRAR). These formats can't be read one page at a
//! time — solid RAR/7z must be decompressed from the start — so the first open unpacks the
//! pictures into a size-capped cache folder and later page turns read from there. Covers only
//! decompress up to the first picture.

use std::{
    hash::{DefaultHasher, Hash, Hasher},
    io::{BufWriter, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use compress_tools::{ArchiveContents, ArchiveIteratorBuilder};
use inkreel_core::local::is_image;

use crate::downloads::natural_cmp;

/// Unpacked archives kept on disk (least recently opened are removed first).
const CACHE_LIMIT: u64 = 2 * 1024 * 1024 * 1024;
const INDEX: &str = "index.txt";

fn cache_root() -> PathBuf {
    inkreel_core::DataDir::default_location().path().join("cache").join("archives")
}

/// One folder per archive version: path + size + modified time.
fn cache_dir(path: &Path) -> Result<PathBuf, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("couldn't open {}: {e}", path.display()))?;
    let mut h = DefaultHasher::new();
    (path, meta.len(), meta.modified().ok()).hash(&mut h);
    Ok(cache_root().join(format!("{:016x}", h.finish())))
}

/// A picture page, not a macOS resource fork or a thumbnail folder entry.
fn is_page(name: &str) -> bool {
    let p = Path::new(name);
    is_image(p)
        && !name.contains("__MACOSX/")
        && !p.file_name().and_then(|f| f.to_str()).is_some_and(|f| f.starts_with("._"))
}

fn friendly(e: compress_tools::Error) -> String {
    let msg = e.to_string();
    if msg.to_ascii_lowercase().contains("encrypt") || msg.to_ascii_lowercase().contains("passphrase") {
        "This archive is password-protected (not supported yet)".into()
    } else {
        format!("couldn't read this archive: {msg}")
    }
}

/// Page names (files in the unpacked folder) in reading order.
pub fn pages(path: &Path) -> Result<Vec<String>, String> {
    let dir = unpacked(path)?;
    let index = std::fs::read_to_string(dir.join(INDEX)).map_err(|e| e.to_string())?;
    Ok(index.lines().map(str::to_owned).collect())
}

pub fn read(path: &Path, name: &str) -> Result<Vec<u8>, String> {
    let dir = cache_dir(path)?;
    match std::fs::read(dir.join(name)) {
        Ok(bytes) => Ok(bytes),
        // The cache was trimmed while reading: unpack again.
        Err(_) => std::fs::read(unpacked(path)?.join(name)).map_err(|e| format!("couldn't read page {name}: {e}")),
    }
}

/// The first page's bytes, decompressing no further than needed.
pub fn first_page(path: &Path) -> Result<Vec<u8>, String> {
    if let Ok(dir) = cache_dir(path)
        && let Ok(index) = std::fs::read_to_string(dir.join(INDEX))
        && let Some(first) = index.lines().next()
        && let Ok(bytes) = std::fs::read(dir.join(first))
    {
        return Ok(bytes);
    }
    let open = || std::fs::File::open(path).map_err(|e| format!("couldn't open {}: {e}", path.display()));
    let mut names: Vec<String> = compress_tools::list_archive_files(open()?).map_err(friendly)?.into_iter().filter(|n| is_page(n)).collect();
    names.sort_by(|a, b| natural_cmp(a, b));
    let first = names.into_iter().next().ok_or("this archive has no pictures")?;
    let mut buf = Vec::new();
    compress_tools::uncompress_archive_file(open()?, &mut buf, &first).map_err(friendly)?;
    Ok(buf)
}

fn unpacked(path: &Path) -> Result<PathBuf, String> {
    let dir = cache_dir(path)?;
    let index = dir.join(INDEX);
    if index.is_file() {
        // Mark as recently used for the cache trim.
        let _ = std::fs::OpenOptions::new().write(true).open(&index).and_then(|f| f.set_modified(SystemTime::now()));
        return Ok(dir);
    }
    let nanos = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0);
    let part = dir.with_extension(format!("part-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&part).map_err(|e| format!("couldn't create the page cache: {e}"))?;
    if let Err(e) = unpack_into(path, &part) {
        let _ = std::fs::remove_dir_all(&part);
        return Err(e);
    }
    // Another thread (e.g. the cover loader) may have finished first; theirs is as good as ours.
    if std::fs::rename(&part, &dir).is_err() {
        let _ = std::fs::remove_dir_all(&part);
        if !index.is_file() {
            return Err("couldn't store the unpacked pages".into());
        }
    }
    trim(&cache_root(), CACHE_LIMIT, &dir);
    Ok(dir)
}

fn unpack_into(path: &Path, out: &Path) -> Result<(), String> {
    let file = std::fs::File::open(path).map_err(|e| format!("couldn't open {}: {e}", path.display()))?;
    let entries = ArchiveIteratorBuilder::new(file).filter(|name, _| is_page(name)).build().map_err(friendly)?;
    let io = |e: std::io::Error| format!("couldn't unpack a page: {e}");
    // (name inside the archive, file name in the cache)
    let mut names: Vec<(String, String)> = Vec::new();
    let mut current: Option<BufWriter<std::fs::File>> = None;
    for item in entries {
        match item {
            ArchiveContents::StartOfEntry(name, _) => {
                let ext = Path::new(&name).extension().and_then(|e| e.to_str()).unwrap_or("img").to_ascii_lowercase();
                let stored = format!("{:05}.{ext}", names.len());
                current = Some(BufWriter::new(std::fs::File::create(out.join(&stored)).map_err(io)?));
                names.push((name, stored));
            }
            ArchiveContents::DataChunk(data) => {
                if let Some(w) = &mut current {
                    w.write_all(&data).map_err(io)?;
                }
            }
            ArchiveContents::EndOfEntry => {
                if let Some(mut w) = current.take() {
                    w.flush().map_err(io)?;
                }
            }
            ArchiveContents::Err(e) => return Err(friendly(e)),
        }
    }
    if names.is_empty() {
        return Err("this archive has no pictures".into());
    }
    names.sort_by(|a, b| natural_cmp(&a.0, &b.0));
    let index: Vec<&str> = names.iter().map(|(_, stored)| stored.as_str()).collect();
    std::fs::write(out.join(INDEX), index.join("\n")).map_err(io)
}

/// Keep unpacked archives under `limit` bytes, oldest-opened first; never removes `keep`.
/// Leftover `.part-*` folders from a crash are removed once they're an hour old.
fn trim(root: &Path, limit: u64, keep: &Path) {
    let Ok(rd) = std::fs::read_dir(root) else { return };
    let mut dirs: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
    for entry in rd.filter_map(|e| e.ok()) {
        let p = entry.path();
        if p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.starts_with("part-")) {
            let old = entry.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().unwrap_or_default() > Duration::from_secs(3600));
            if old {
                let _ = std::fs::remove_dir_all(&p);
            }
            continue;
        }
        let used = std::fs::metadata(p.join(INDEX)).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
        let size = std::fs::read_dir(&p)
            .map(|rd| rd.filter_map(|e| e.ok()?.metadata().ok()).map(|m| m.len()).sum())
            .unwrap_or(0);
        dirs.push((used, size, p));
    }
    let mut total: u64 = dirs.iter().map(|d| d.1).sum();
    dirs.sort_by_key(|d| d.0);
    for (_, size, p) in dirs {
        if total <= limit {
            break;
        }
        if p != keep && std::fs::remove_dir_all(&p).is_ok() {
            total -= size;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cbt_unpacks_in_natural_order_and_skips_junk() {
        let dir = std::env::temp_dir().join(format!("inkreel-archive-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("vol.cbt");
        {
            let mut t = tar::Builder::new(std::fs::File::create(&path).unwrap());
            for (name, data) in [("p10.jpg", b"ten".as_slice()), ("p2.jpg", b"two"), ("notes.txt", b"x"), ("__MACOSX/._p2.jpg", b"junk"), ("p1.png", b"one")] {
                let mut h = tar::Header::new_gnu();
                h.set_size(data.len() as u64);
                h.set_mode(0o644);
                h.set_cksum();
                t.append_data(&mut h, name, data).unwrap();
            }
            t.finish().unwrap();
        }
        assert_eq!(first_page(&path).unwrap(), b"one");
        let pages = pages(&path).unwrap();
        let read_all: Vec<Vec<u8>> = pages.iter().map(|p| read(&path, p).unwrap()).collect();
        assert_eq!(read_all, [b"one".to_vec(), b"two".to_vec(), b"ten".to_vec()]);
        // Second open comes from the cache.
        assert_eq!(super::pages(&path).unwrap(), pages);
        let _ = std::fs::remove_dir_all(cache_dir(&path).unwrap());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Real comics (not in the repo):
    /// `INKREEL_DATA_DIR=<scratch> INKREEL_TEST_ARCHIVES=a.cbr:b.cbr cargo test -p inkreel -- --ignored real_archives`
    #[test]
    #[ignore]
    fn real_archives() {
        let Some(list) = std::env::var_os("INKREEL_TEST_ARCHIVES") else { return };
        for path in std::env::split_paths(&list) {
            let cover = first_page(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            let pages = pages(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            assert!(!pages.is_empty());
            assert_eq!(cover, read(&path, &pages[0]).unwrap(), "{}: cover isn't page 1", path.display());
            for p in &pages {
                let img = image::load_from_memory(&read(&path, p).unwrap()).unwrap_or_else(|e| panic!("{} {p}: {e}", path.display()));
                assert!(img.width() > 100 && img.height() > 100);
            }
            eprintln!("{}: {} pages", path.display(), pages.len());
        }
    }

    #[test]
    fn trim_removes_oldest_but_keeps_current() {
        let root = std::env::temp_dir().join(format!("inkreel-trim-{}", std::process::id()));
        for (i, name) in ["a", "b", "c"].iter().enumerate() {
            let d = root.join(name);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("00000.jpg"), vec![0u8; 100]).unwrap();
            std::fs::write(d.join(INDEX), "00000.jpg").unwrap();
            let f = std::fs::OpenOptions::new().write(true).open(d.join(INDEX)).unwrap();
            f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1000 * (i as u64 + 1))).unwrap();
        }
        // "a" is oldest but in use; "b" goes instead.
        trim(&root, 250, &root.join("a"));
        assert!(root.join("a").exists() && !root.join("b").exists() && root.join("c").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
