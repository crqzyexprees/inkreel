//! The Local Library: files and folders the person added from anywhere, read where they are.
//!
//! - Nothing here ever deletes, moves or writes the person's files.
//! - Added folders are rescanned (watched); new files appear, missing ones are flagged.
//! - Every item has a content fingerprint, so a moved or renamed file keeps its progress.
//! - Reading Time is kept per fingerprint and survives removing the item (Stats show it separately).
//! - Local items are never put in Backups.

use std::{
    collections::{HashMap, HashSet},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

use rusqlite::{OptionalExtension, params};
use sha2::{Digest, Sha256};

use crate::{ProfileStore, Result, now_millis};

/// What kind of thing a Local item is (decides how it's opened).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// CBZ or ZIP of images.
    Cbz,
    /// A folder of images.
    Folder,
    /// RAR comic.
    Cbr,
    /// 7-Zip comic.
    Cb7,
    /// TAR comic.
    Cbt,
    Pdf,
    Epub,
}

impl Kind {
    pub fn key(self) -> &'static str {
        match self {
            Kind::Cbz => "cbz",
            Kind::Folder => "folder",
            Kind::Cbr => "cbr",
            Kind::Cb7 => "cb7",
            Kind::Cbt => "cbt",
            Kind::Pdf => "pdf",
            Kind::Epub => "epub",
        }
    }

    pub fn from_key(k: &str) -> Option<Self> {
        Some(match k {
            "cbz" => Kind::Cbz,
            "folder" => Kind::Folder,
            "cbr" => Kind::Cbr,
            "cb7" => Kind::Cb7,
            "cbt" => Kind::Cbt,
            "pdf" => Kind::Pdf,
            "epub" => Kind::Epub,
            _ => return None,
        })
    }

    fn from_path(p: &Path) -> Option<Self> {
        let ext = p.extension()?.to_str()?.to_ascii_lowercase();
        Some(match ext.as_str() {
            "cbz" | "zip" => Kind::Cbz,
            "cbr" | "rar" => Kind::Cbr,
            "cb7" | "7z" => Kind::Cb7,
            "cbt" => Kind::Cbt,
            "pdf" => Kind::Pdf,
            "epub" => Kind::Epub,
            _ => return None,
        })
    }
}

pub const IMAGE_EXTS: [&str; 7] = ["jpg", "jpeg", "png", "webp", "gif", "avif", "bmp"];

pub fn is_image(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| IMAGE_EXTS.contains(&e.to_ascii_lowercase().as_str()))
}

#[derive(Clone, Debug)]
pub struct LocalItem {
    pub id: i64,
    pub path: PathBuf,
    pub kind: Kind,
    pub fingerprint: String,
    /// The group it's shown under (usually the containing folder's name).
    pub series: String,
    pub title: String,
    pub pages: i64,
    pub last_page: i64,
    pub finished: bool,
    pub last_read: i64,
    pub missing: bool,
    /// The added file or folder this item was found under.
    pub root: PathBuf,
}

/// One readable thing found on disk.
#[derive(Clone, Debug)]
pub struct Found {
    pub path: PathBuf,
    pub kind: Kind,
    pub fingerprint: String,
    pub series: String,
    pub title: String,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ScanReport {
    pub added: usize,
    pub moved: usize,
    pub missing: usize,
}

const MAX_DEPTH: usize = 6;

fn file_stem(p: &Path) -> String {
    p.file_stem().or(p.file_name()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

fn dir_name(p: &Path) -> String {
    p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string())
}

/// sha256 over size + first and last 64 KiB: fast for big files, stable across moves/renames.
pub fn file_fingerprint(path: &Path) -> std::io::Result<String> {
    const CHUNK: u64 = 64 * 1024;
    let mut f = std::fs::File::open(path)?;
    let len = f.metadata()?.len();
    let mut h = Sha256::new();
    h.update(len.to_le_bytes());
    let mut buf = vec![0; CHUNK as usize];
    let n = f.read(&mut buf)?;
    h.update(&buf[..n]);
    if len > CHUNK * 2 {
        f.seek(SeekFrom::Start(len - CHUNK))?;
        let n = f.read(&mut buf)?;
        h.update(&buf[..n]);
    }
    Ok(hex::encode(&h.finalize()[..16]))
}

/// A folder's fingerprint: its image names and sizes (not its own name or location).
pub fn folder_fingerprint(images: &[(String, u64)]) -> String {
    let mut h = Sha256::new();
    for (name, size) in images {
        h.update(name.as_bytes());
        h.update(size.to_le_bytes());
    }
    hex::encode(&h.finalize()[..16])
}

/// Images directly inside `dir`, sorted by name, with sizes.
fn images_in(dir: &Path) -> Vec<(String, u64)> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut v: Vec<(String, u64)> = rd
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()) && is_image(&e.path()))
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.metadata().map(|m| m.len()).unwrap_or(0)))
        .collect();
    v.sort();
    v
}

/// Everything readable under an added file or folder.
pub fn scan(root: &Path) -> Vec<Found> {
    let mut out = Vec::new();
    if root.is_file() {
        if let Some(kind) = Kind::from_path(root) {
            if let Ok(fp) = file_fingerprint(root) {
                let series = root.parent().map(dir_name).unwrap_or_default();
                out.push(Found { path: root.to_owned(), kind, fingerprint: fp, series, title: file_stem(root) });
            }
        }
        return out;
    }
    walk(root, root, 0, &mut out);
    out
}

fn walk(root: &Path, dir: &Path, depth: usize, out: &mut Vec<Found>) {
    if depth > MAX_DEPTH {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = rd.filter_map(|e| e.ok()).collect();
    entries.sort_by_key(|e| e.file_name());
    // The series name for things inside `dir`.
    let series = dir_name(dir);
    for e in &entries {
        let p = e.path();
        let Ok(t) = e.file_type() else { continue };
        if t.is_dir() {
            if p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) {
                continue;
            }
            walk(root, &p, depth + 1, out);
        } else if t.is_file() {
            if let Some(kind) = Kind::from_path(&p) {
                if let Ok(fp) = file_fingerprint(&p) {
                    out.push(Found { path: p.clone(), kind, fingerprint: fp, series: series.clone(), title: file_stem(&p) });
                }
            }
        }
    }
    let images = images_in(dir);
    if !images.is_empty() {
        // A folder of images is one item; it belongs to its parent folder's series, unless it's
        // the added folder itself.
        let series = if dir == root { dir_name(dir) } else { dir.parent().map(dir_name).unwrap_or_default() };
        out.push(Found {
            path: dir.to_owned(),
            kind: Kind::Folder,
            fingerprint: folder_fingerprint(&images),
            series,
            title: dir_name(dir),
        });
    }
}

/// The item shown as a series' cover: the first one with the chosen content that is still on
/// disk. `None` means the plain placeholder.
pub fn series_cover<'a>(items: &[&'a LocalItem], fingerprint: Option<&str>) -> Option<&'a LocalItem> {
    let fp = fingerprint?;
    items.iter().copied().find(|i| i.fingerprint == fp && !i.missing)
}

/// A renamed folder keeps its cover: a cover whose folder has nothing left on disk follows its
/// file to the folder the file is in now, if that folder has no cover of its own. (A cover file
/// moved into another folder doesn't take that folder over, because its old folder isn't empty.)
fn follow_renamed_folders(tx: &rusqlite::Transaction) -> Result<()> {
    let orphans: Vec<(String, String)> = {
        let mut stmt = tx.prepare(
            "SELECT series, fingerprint FROM local_series_cover c
             WHERE NOT EXISTS (SELECT 1 FROM local_item i WHERE i.series = c.series AND i.missing = 0)",
        )?;
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?
    };
    for (old, fp) in orphans {
        let new: Option<String> = tx
            .query_row(
                "SELECT i.series FROM local_item i
                 WHERE i.fingerprint = ?1 AND i.missing = 0
                   AND NOT EXISTS (SELECT 1 FROM local_series_cover c WHERE c.series = i.series)
                 ORDER BY i.id LIMIT 1",
                [&fp],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(new) = new {
            tx.execute("UPDATE local_series_cover SET series = ?2 WHERE series = ?1", params![old, new])?;
        }
    }
    Ok(())
}

const ITEM_SELECT: &str = "SELECT id, path, kind, fingerprint, series, title, pages, last_page, finished, last_read, missing, root
                           FROM local_item";

fn item_from_row(r: &rusqlite::Row) -> rusqlite::Result<LocalItem> {
    let kind: String = r.get(2)?;
    Ok(LocalItem {
        id: r.get(0)?,
        path: PathBuf::from(r.get::<_, String>(1)?),
        kind: Kind::from_key(&kind).unwrap_or(Kind::Cbz),
        fingerprint: r.get(3)?,
        series: r.get(4)?,
        title: r.get(5)?,
        pages: r.get(6)?,
        last_page: r.get(7)?,
        finished: r.get(8)?,
        last_read: r.get(9)?,
        missing: r.get(10)?,
        root: PathBuf::from(r.get::<_, String>(11)?),
    })
}

impl ProfileStore {
    pub fn local_roots(&self) -> Result<Vec<PathBuf>> {
        let mut stmt = self.db.prepare("SELECT path FROM local_root ORDER BY added_at")?;
        let v = stmt.query_map([], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v.into_iter().map(PathBuf::from).collect())
    }

    pub fn local_items(&self) -> Result<Vec<LocalItem>> {
        let mut stmt = self.db.prepare(&format!("{ITEM_SELECT} ORDER BY series COLLATE NOCASE, path"))?;
        let v = stmt.query_map([], item_from_row)?.collect::<rusqlite::Result<_>>()?;
        Ok(v)
    }

    pub fn local_item(&self, id: i64) -> Result<Option<LocalItem>> {
        Ok(self.db.query_row(&format!("{ITEM_SELECT} WHERE id = ?1"), [id], item_from_row).optional()?)
    }

    /// Add a file or folder to the Local Library and scan it. Adding something already added
    /// just rescans it.
    pub fn add_local_root(&self, path: &Path, found: &[Found]) -> Result<ScanReport> {
        self.db.execute(
            "INSERT OR IGNORE INTO local_root (path, added_at) VALUES (?1, ?2)",
            params![path.to_string_lossy(), now_millis()],
        )?;
        self.sync_local_root(path, found)
    }

    /// Bring one added root's items in line with what's on disk now (`found` = [`scan`] of it).
    pub fn sync_local_root(&self, root: &Path, found: &[Found]) -> Result<ScanReport> {
        let root_s = root.to_string_lossy().into_owned();
        let tx = self.db.unchecked_transaction()?;
        let mut report = ScanReport::default();
        let existing: HashMap<String, (i64, String)> = {
            let mut stmt = tx.prepare("SELECT path, id, fingerprint FROM local_item WHERE root = ?1")?;
            stmt.query_map([&root_s], |r| Ok((r.get::<_, String>(0)?, (r.get(1)?, r.get(2)?))))?
                .collect::<rusqlite::Result<_>>()?
        };
        let hidden: HashSet<String> = {
            let mut stmt = tx.prepare("SELECT path FROM local_hidden")?;
            stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?
        };
        let found: Vec<&Found> = found.iter().filter(|f| !hidden.contains(f.path.to_string_lossy().as_ref())).collect();
        let found_paths: HashSet<String> = found.iter().map(|f| f.path.to_string_lossy().into_owned()).collect();
        // Items that disappeared from their place: missing (until found again or located).
        for (path, (id, _)) in &existing {
            if !found_paths.contains(path) {
                report.missing += tx.execute("UPDATE local_item SET missing = 1 WHERE id = ?1 AND missing = 0", [id])?;
            }
        }
        for f in found {
            let p = f.path.to_string_lossy();
            if let Some((id, _)) = existing.get(p.as_ref()) {
                tx.execute(
                    "UPDATE local_item SET missing = 0, fingerprint = ?2, kind = ?3 WHERE id = ?1",
                    params![id, f.fingerprint, f.kind.key()],
                )?;
                continue;
            }
            // A missing item with the same content anywhere in the Local Library: it moved.
            let moved: Option<i64> = tx
                .query_row(
                    "SELECT id FROM local_item WHERE fingerprint = ?1 AND missing = 1 ORDER BY last_read DESC LIMIT 1",
                    [&f.fingerprint],
                    |r| r.get(0),
                )
                .optional()?;
            match moved {
                Some(id) => {
                    tx.execute(
                        "UPDATE local_item SET path = ?2, root = ?3, series = ?4, title = ?5, missing = 0 WHERE id = ?1",
                        params![id, p, root_s, f.series, f.title],
                    )?;
                    report.moved += 1;
                }
                None => {
                    let n = tx.execute(
                        "INSERT OR IGNORE INTO local_item (path, kind, fingerprint, series, title, root, added_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                        params![p, f.kind.key(), f.fingerprint, f.series, f.title, root_s, now_millis()],
                    )?;
                    report.added += n;
                }
            }
        }
        follow_renamed_folders(&tx)?;
        tx.commit()?;
        Ok(report)
    }

    /// Point a missing item at a new file (after the person chose it with "Locate…").
    pub fn relocate_local_item(&self, id: i64, path: &Path) -> Result<()> {
        self.db.execute(
            "UPDATE local_item SET path = ?2, missing = 0 WHERE id = ?1",
            params![id, path.to_string_lossy()],
        )?;
        Ok(())
    }

    /// Stop showing an added file/folder. The files themselves are never touched.
    pub fn remove_local_root(&self, root: &Path) -> Result<()> {
        let r = root.to_string_lossy();
        self.db.execute("DELETE FROM local_item WHERE root = ?1", [&r])?;
        self.db.execute("DELETE FROM local_root WHERE path = ?1", [&r])?;
        self.db.execute("DELETE FROM local_series_cover WHERE series NOT IN (SELECT series FROM local_item)", [])?;
        Ok(())
    }

    /// Stop showing one item; remembered so a rescan of its folder doesn't bring it back. If it
    /// was its folder's cover (and no copy of it is left there), the folder goes back to the
    /// placeholder.
    pub fn remove_local_item(&self, id: i64) -> Result<()> {
        self.db.execute(
            "INSERT OR IGNORE INTO local_hidden (path) SELECT path FROM local_item WHERE id = ?1",
            [id],
        )?;
        let item = self.local_item(id)?;
        self.db.execute("DELETE FROM local_item WHERE id = ?1", [id])?;
        if let Some(it) = item {
            self.db.execute(
                "DELETE FROM local_series_cover WHERE series = ?1 AND fingerprint = ?2
                 AND NOT EXISTS (SELECT 1 FROM local_item WHERE series = ?1 AND fingerprint = ?2)",
                params![it.series, it.fingerprint],
            )?;
        }
        Ok(())
    }

    pub fn set_local_pages(&self, id: i64, pages: i64) -> Result<()> {
        self.db.execute("UPDATE local_item SET pages = ?2 WHERE id = ?1", params![id, pages])?;
        Ok(())
    }

    /// Save reading progress and add Reading Time (kept by fingerprint, so it outlives the item).
    pub fn record_local_progress(&self, id: i64, page: i64, finished: bool, spent_ms: i64) -> Result<()> {
        let Some(item) = self.local_item(id)? else { return Ok(()) };
        let now = now_millis();
        let tx = self.db.unchecked_transaction()?;
        tx.execute(
            "UPDATE local_item SET last_page = ?2, finished = MAX(finished, ?3), last_read = ?4 WHERE id = ?1",
            params![id, page, finished, now],
        )?;
        tx.execute(
            "INSERT INTO local_reading (fingerprint, title, read_duration, last_read) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(fingerprint) DO UPDATE SET read_duration = read_duration + ?3, last_read = ?4, title = ?2",
            params![item.fingerprint, format!("{} — {}", item.series, item.title), spent_ms.max(0), now],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Chosen series covers: series name → content fingerprint.
    pub fn local_series_covers(&self) -> Result<HashMap<String, String>> {
        let mut stmt = self.db.prepare("SELECT series, fingerprint FROM local_series_cover")?;
        let v = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        Ok(v)
    }

    /// Pick a series' cover by content, or `None` to go back to the placeholder.
    pub fn set_local_series_cover(&self, series: &str, fingerprint: Option<&str>) -> Result<()> {
        match fingerprint {
            Some(fp) => self.db.execute(
                "INSERT INTO local_series_cover (series, fingerprint) VALUES (?1, ?2)
                 ON CONFLICT(series) DO UPDATE SET fingerprint = ?2",
                params![series, fp],
            )?,
            None => self.db.execute("DELETE FROM local_series_cover WHERE series = ?1", [series])?,
        };
        Ok(())
    }

    /// Local Reading Time: (title, ms), most read first. Includes items since removed.
    pub fn local_reading_time(&self) -> Result<Vec<(String, i64)>> {
        let mut stmt = self.db.prepare(
            "SELECT title, read_duration FROM local_reading WHERE read_duration > 0 ORDER BY read_duration DESC",
        )?;
        let v = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        Ok(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DataDir, Profiles};

    fn store() -> (tempfile::TempDir, ProfileStore) {
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::new(dir.path().join("data"));
        let profiles = Profiles::open(data.clone()).unwrap();
        let p = profiles.create("A", None).unwrap();
        let store = ProfileStore::open(&data, p.id).unwrap();
        (dir, store)
    }

    #[test]
    fn scan_groups_and_moves_keep_progress() {
        let (tmp, store) = store();
        let lib = tmp.path().join("Comics");
        let series = lib.join("Berserk");
        std::fs::create_dir_all(series.join("Ch 2")).unwrap();
        std::fs::write(series.join("Vol 1.cbz"), b"zip-bytes-vol-1").unwrap();
        std::fs::write(series.join("Ch 2").join("001.jpg"), b"img").unwrap();
        std::fs::write(series.join("notes.txt"), b"ignored").unwrap();

        let found = scan(&lib);
        assert_eq!(found.len(), 2);
        assert!(found.iter().all(|f| f.series == "Berserk"), "{found:?}");
        let r = store.add_local_root(&lib, &found).unwrap();
        assert_eq!(r.added, 2);

        let vol = store.local_items().unwrap().into_iter().find(|i| i.kind == Kind::Cbz).unwrap();
        store.record_local_progress(vol.id, 7, false, 60_000).unwrap();

        // Rename the file: same content → same item, progress kept.
        std::fs::rename(series.join("Vol 1.cbz"), series.join("Volume 01.cbz")).unwrap();
        let r = store.sync_local_root(&lib, &scan(&lib)).unwrap();
        assert_eq!(r.moved, 1, "{r:?}");
        let vol2 = store.local_item(vol.id).unwrap().unwrap();
        assert!(vol2.path.ends_with("Volume 01.cbz"));
        assert_eq!(vol2.last_page, 7);
        assert!(!vol2.missing);

        // Delete it: flagged missing, never removed by a scan.
        std::fs::remove_file(series.join("Volume 01.cbz")).unwrap();
        let r = store.sync_local_root(&lib, &scan(&lib)).unwrap();
        assert_eq!(r.missing, 1);
        assert!(store.local_item(vol.id).unwrap().unwrap().missing);

        // Removing the root keeps Reading Time for Stats, and leaves files alone.
        store.remove_local_root(&lib).unwrap();
        assert!(store.local_items().unwrap().is_empty());
        assert_eq!(store.local_reading_time().unwrap()[0].1, 60_000);
        assert!(series.join("Ch 2").join("001.jpg").exists());
    }

    #[test]
    fn single_image_folder_root_is_its_own_series() {
        let (tmp, _store) = store();
        let dir = tmp.path().join("One Shot");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("01.png"), b"a").unwrap();
        let found = scan(&dir);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].series, "One Shot");
        assert_eq!(found[0].kind, Kind::Folder);
    }

    #[test]
    fn series_cover_kept_by_content() {
        let (tmp, store) = store();
        let lib = tmp.path().join("Comics");
        let series = lib.join("Saga");
        std::fs::create_dir_all(&series).unwrap();
        std::fs::write(series.join("Vol 1.cbz"), b"zip-bytes-vol-1").unwrap();
        std::fs::write(series.join("Vol 2.cbz"), b"zip-bytes-vol-2").unwrap();
        store.add_local_root(&lib, &scan(&lib)).unwrap();
        assert!(store.local_series_covers().unwrap().is_empty(), "no cover chosen by default");

        let items = store.local_items().unwrap();
        let vol2 = items.iter().find(|i| i.title == "Vol 2").unwrap().clone();
        store.set_local_series_cover("Saga", Some(&vol2.fingerprint)).unwrap();
        let covers = store.local_series_covers().unwrap();
        assert_eq!(covers.get("Saga"), Some(&vol2.fingerprint));

        // Renamed on disk: still the cover.
        std::fs::rename(series.join("Vol 2.cbz"), series.join("Saga 02.cbz")).unwrap();
        store.sync_local_root(&lib, &scan(&lib)).unwrap();
        let items = store.local_items().unwrap();
        let refs: Vec<&LocalItem> = items.iter().collect();
        let cover = series_cover(&refs, covers.get("Saga").map(String::as_str)).unwrap();
        assert!(cover.path.ends_with("Saga 02.cbz"));

        // Gone from disk: no cover (placeholder), not a stale picture.
        std::fs::remove_file(series.join("Saga 02.cbz")).unwrap();
        store.sync_local_root(&lib, &scan(&lib)).unwrap();
        let items = store.local_items().unwrap();
        let refs: Vec<&LocalItem> = items.iter().collect();
        assert!(series_cover(&refs, covers.get("Saga").map(String::as_str)).is_none());
        assert!(series_cover(&refs, None).is_none());

        // Reset to the default.
        store.set_local_series_cover("Saga", None).unwrap();
        assert!(store.local_series_covers().unwrap().is_empty());
    }

    fn saga(tmp: &tempfile::TempDir, store: &ProfileStore) -> (PathBuf, LocalItem) {
        let lib = tmp.path().join("Comics");
        std::fs::create_dir_all(lib.join("Saga")).unwrap();
        std::fs::create_dir_all(lib.join("Other")).unwrap();
        std::fs::write(lib.join("Saga").join("Vol 1.cbz"), b"zip-bytes-vol-1").unwrap();
        std::fs::write(lib.join("Saga").join("Vol 2.cbz"), b"zip-bytes-vol-2").unwrap();
        std::fs::write(lib.join("Other").join("X.cbz"), b"zip-bytes-x").unwrap();
        store.add_local_root(&lib, &scan(&lib)).unwrap();
        let vol2 = store.local_items().unwrap().into_iter().find(|i| i.title == "Vol 2").unwrap();
        store.set_local_series_cover("Saga", Some(&vol2.fingerprint)).unwrap();
        (lib, vol2)
    }

    #[test]
    fn folder_rename_keeps_series_cover() {
        let (tmp, store) = store();
        let (lib, vol2) = saga(&tmp, &store);
        std::fs::rename(lib.join("Saga"), lib.join("Saga (2012)")).unwrap();
        store.sync_local_root(&lib, &scan(&lib)).unwrap();
        let covers = store.local_series_covers().unwrap();
        assert_eq!(covers.get("Saga (2012)"), Some(&vol2.fingerprint));
        assert!(!covers.contains_key("Saga"));
    }

    #[test]
    fn cover_file_moved_into_another_folder_does_not_take_it_over() {
        let (tmp, store) = store();
        let (lib, _) = saga(&tmp, &store);
        std::fs::rename(lib.join("Saga").join("Vol 2.cbz"), lib.join("Other").join("Vol 2.cbz")).unwrap();
        store.sync_local_root(&lib, &scan(&lib)).unwrap();
        let covers = store.local_series_covers().unwrap();
        assert!(!covers.contains_key("Other"), "{covers:?}");
    }

    #[test]
    fn removing_the_cover_file_clears_the_cover() {
        let (tmp, store) = store();
        let (_, vol2) = saga(&tmp, &store);
        store.remove_local_item(vol2.id).unwrap();
        assert!(store.local_series_covers().unwrap().is_empty());
    }

    #[test]
    fn removing_the_folder_clears_its_cover() {
        let (tmp, store) = store();
        let (lib, _) = saga(&tmp, &store);
        store.remove_local_root(&lib).unwrap();
        assert!(store.local_series_covers().unwrap().is_empty());
    }

    #[test]
    fn duplicate_copy_is_the_cover_when_the_first_is_missing() {
        let (tmp, store) = store();
        let (lib, vol2) = saga(&tmp, &store);
        std::fs::copy(lib.join("Saga").join("Vol 2.cbz"), lib.join("Saga").join("Vol 2 copy.cbz")).unwrap();
        std::fs::remove_file(lib.join("Saga").join("Vol 2.cbz")).unwrap();
        store.sync_local_root(&lib, &scan(&lib)).unwrap();
        let items = store.local_items().unwrap();
        let refs: Vec<&LocalItem> = items.iter().filter(|i| i.series == "Saga").collect();
        let cover = series_cover(&refs, Some(&vol2.fingerprint)).unwrap();
        assert!(!cover.missing);
    }
}
