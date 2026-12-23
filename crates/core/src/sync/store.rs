//! Sync for one real Profile database.
//!
//! Change tracking without touching any of the code that writes the Library: `sync_reg` keeps
//! the state as last noted (one row per register). [`ProfileStore::sync_capture`] compares the
//! Library with it and stamps whatever differs, so every way of changing the Library is covered
//! (reader, Restore, Library Update, anything added later). Registers:
//!
//! | key                         | compared (a change here is a change)                 | carried along (to create the row elsewhere) |
//! |-----------------------------|-------------------------------------------------------|---------------------------------------------|
//! | `m␟source␟url`              | in the Library or not                                 | title, author, … cover address, date added  |
//! | `c␟source␟manga url␟url`    | read, bookmark, page reached, last read, Reading Time | name, scanlator, number, upload date, order |
//! | `k␟name`                    | order, flags, hidden; removal record when deleted     |                                             |
//! | `g␟source␟manga url␟name`   | the manga is in that category; removal record         |                                             |
//!
//! Only chapters that were ever read, bookmarked or opened get a register.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;

use rand_core::{OsRng, RngCore};
use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};
use serde_json::{Value, json};

use super::{Reg, Stamp, State, SyncKey, decode_file, encode_file, state_digest};
use crate::{ProfileStore, Result, now_millis};

const SEP: char = '\u{1f}';
/// Sync files end with this; anything else in the folder is left alone.
pub const FILE_END: &str = ".inksync";

const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS sync_reg (
    key   TEXT PRIMARY KEY,
    time  INTEGER NOT NULL,
    dev   INTEGER NOT NULL,
    value BLOB
) WITHOUT ROWID;";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncReport {
    /// Other files in the folder that opened with this Profile's key.
    pub files_merged: usize,
    /// Files that didn't: half-written, damaged, or another Profile's.
    pub files_skipped: usize,
    /// Changes made here since the last sync.
    pub local_changes: usize,
    /// Registers that changed here because another device's change was newer.
    pub pulled: usize,
    /// Size of this device's file when it was rewritten (it isn't when nothing changed).
    pub wrote_bytes: Option<u64>,
    pub registers: usize,
}

fn value(cmp: &Value, ride: &Value) -> Vec<u8> {
    // JSON never contains a raw newline, so the first line is exactly the compared part.
    format!("{cmp}\n{ride}").into_bytes()
}

fn split(value: &[u8]) -> (&[u8], &[u8]) {
    match value.iter().position(|&b| b == b'\n') {
        Some(i) => (&value[..i], &value[i + 1..]),
        None => (value, b"[]"),
    }
}

fn parts(value: &[u8]) -> Option<(Value, Value)> {
    let (c, r) = split(value);
    Some((serde_json::from_slice(c).ok()?, serde_json::from_slice(r).ok()?))
}

impl ProfileStore {
    fn sync_schema(&self) -> Result<()> {
        self.db.execute_batch(SCHEMA)?;
        Ok(())
    }

    /// This device's random id for this Profile (made on first use).
    pub fn sync_device(&self) -> Result<u64> {
        if let Some(d) = self.setting("sync_device")?.and_then(|s| s.parse().ok()) {
            return Ok(d);
        }
        let d = OsRng.next_u64() | 1;
        self.set_setting("sync_device", &d.to_string())?;
        Ok(d)
    }

    /// The name of this device's file in the folder: random, so it says nothing.
    pub fn sync_file_name(&self) -> Result<String> {
        if let Some(n) = self.setting("sync_file")? {
            return Ok(n);
        }
        let mut b = [0u8; 16];
        OsRng.fill_bytes(&mut b);
        let n = format!("{}{FILE_END}", hex::encode(b));
        self.set_setting("sync_file", &n)?;
        Ok(n)
    }

    /// The state as last noted.
    pub fn sync_state(&self) -> Result<State> {
        self.sync_schema()?;
        let mut state = State::default();
        let mut stmt = self.db.prepare("SELECT key, time, dev, value FROM sync_reg")?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let stamp = Stamp { time: r.get::<_, i64>(1)? as u64, dev: r.get::<_, i64>(2)? as u64 };
            state.regs.insert(r.get(0)?, Reg { stamp, value: r.get(3)? });
        }
        Ok(state)
    }

    /// Notes every change made to the Library since the last call, stamped `now_ms` (or the
    /// time the Library itself recorded for it). Returns how many, and the state.
    pub fn sync_capture(&self, now_ms: u64) -> Result<(usize, State)> {
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        let out = self.capture_in(now_ms)?;
        tx.commit()?;
        Ok(out)
    }

    fn capture_in(&self, now_ms: u64) -> Result<(usize, State)> {
        let dev = self.sync_device()?;
        let mut state = self.sync_state()?;
        let mut changed: Vec<String> = Vec::new();
        let mut present: HashSet<String> = HashSet::new();

        // Manga, by id, for building keys.
        struct M {
            source: i64,
            url: String,
            favorite: bool,
            fav_at: Option<i64>,
            ride: Value,
        }
        let mut manga: HashMap<i64, M> = HashMap::new();
        {
            let mut stmt = self.db.prepare(
                "SELECT id, source, url, favorite, favorite_modified_at, title, artist, author, description, genre,
                        status, thumbnail_url, date_added FROM manga",
            )?;
            let mut rows = stmt.query([])?;
            while let Some(r) = rows.next()? {
                let ride = json!([
                    r.get::<_, String>(5)?, r.get::<_, Option<String>>(6)?, r.get::<_, Option<String>>(7)?,
                    r.get::<_, Option<String>>(8)?, r.get::<_, String>(9)?, r.get::<_, i64>(10)?,
                    r.get::<_, Option<String>>(11)?, r.get::<_, i64>(12)?
                ]);
                manga.insert(r.get(0)?, M { source: r.get(1)?, url: r.get(2)?, favorite: r.get(3)?, fav_at: r.get(4)?, ride });
            }
        }

        // Chapters that were ever touched.
        let mut touched_manga: HashSet<i64> = HashSet::new();
        {
            let mut stmt = self.db.prepare(
                "SELECT c.manga_id, c.url, c.read, c.bookmark, c.last_page_read, COALESCE(h.last_read, 0),
                        COALESCE(h.read_duration, 0), c.name, c.scanlator, c.chapter_number, c.date_upload, c.source_order
                 FROM chapter c LEFT JOIN history h ON h.manga_id = c.manga_id AND h.chapter_url = c.url",
            )?;
            let mut rows = stmt.query([])?;
            while let Some(r) = rows.next()? {
                let Some(m) = manga.get(&r.get::<_, i64>(0)?) else { continue };
                let (read, mark, page, last, dur): (i64, i64, i64, i64, i64) = (r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?);
                let key = format!("c{SEP}{}{SEP}{}{SEP}{}", m.source, m.url, r.get_ref(1)?.as_str().unwrap_or_default());
                let held = state.regs.get(&key);
                if held.is_none() && read == 0 && mark == 0 && page == 0 && last == 0 && dur == 0 {
                    continue;
                }
                touched_manga.insert(r.get(0)?);
                let cmp = json!([read, mark, page, last, dur]).to_string();
                let held_cmp = held.and_then(|h| h.value.as_deref()).map(|v| split(v).0);
                if held_cmp == Some(cmp.as_bytes()) {
                    continue;
                }
                // The Library's own time of reading is the time of the change, when the change
                // includes a reading.
                let held_last = held_cmp
                    .and_then(|c| serde_json::from_slice::<Value>(c).ok())
                    .and_then(|v| v.get(3).and_then(Value::as_i64))
                    .unwrap_or(0);
                let at = if last > held_last && (last as u64) <= now_ms { last as u64 } else { now_ms };
                let ride = json!([
                    r.get::<_, String>(7)?, r.get::<_, Option<String>>(8)?, r.get::<_, f64>(9)?,
                    r.get::<_, i64>(10)?, r.get::<_, i64>(11)?
                ]);
                let v = format!("{cmp}\n{ride}").into_bytes();
                if state.set_local(&key, Some(v), at, dev) {
                    changed.push(key);
                }
            }
        }

        for (id, m) in &manga {
            let key = format!("m{SEP}{}{SEP}{}", m.source, m.url);
            let held = state.regs.get(&key);
            if held.is_none() && !m.favorite && !touched_manga.contains(id) {
                continue;
            }
            let cmp = json!([m.favorite as i64]).to_string();
            if held.and_then(|h| h.value.as_deref()).map(|v| split(v).0) == Some(cmp.as_bytes()) {
                continue;
            }
            let at = m.fav_at.map(|t| t as u64).filter(|&t| t > 0 && t <= now_ms).unwrap_or(now_ms);
            if state.set_local(&key, Some(format!("{cmp}\n{}", m.ride).into_bytes()), at, dev) {
                changed.push(key);
            }
        }

        // Categories and who is in them: these can be removed, so a missing one is a removal.
        {
            let mut stmt = self.db.prepare("SELECT name, sort, flags, hidden FROM category")?;
            let mut rows = stmt.query([])?;
            while let Some(r) = rows.next()? {
                let key = format!("k{SEP}{}", r.get::<_, String>(0)?);
                let v = value(&json!([r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?]), &json!([]));
                if state.set_local(&key, Some(v), now_ms, dev) {
                    changed.push(key.clone());
                }
                present.insert(key);
            }
            let mut stmt = self.db.prepare(
                "SELECT mc.manga_id, c.name FROM manga_category mc JOIN category c ON c.id = mc.category_id",
            )?;
            let mut rows = stmt.query([])?;
            while let Some(r) = rows.next()? {
                let Some(m) = manga.get(&r.get::<_, i64>(0)?) else { continue };
                let key = format!("g{SEP}{}{SEP}{}{SEP}{}", m.source, m.url, r.get::<_, String>(1)?);
                if state.set_local(&key, Some(value(&json!([]), &json!([]))), now_ms, dev) {
                    changed.push(key.clone());
                }
                present.insert(key);
            }
        }
        let gone: Vec<String> = state
            .regs
            .iter()
            .filter(|(k, r)| (k.starts_with('k') || k.starts_with('g')) && r.value.is_some() && !present.contains(*k))
            .map(|(k, _)| k.clone())
            .collect();
        for key in gone {
            if state.set_local(&key, None, now_ms, dev) {
                changed.push(key);
            }
        }

        self.save_regs(&state, changed.iter())?;
        Ok((changed.len(), state))
    }

    fn save_regs<'a>(&self, state: &State, keys: impl Iterator<Item = &'a String>) -> Result<()> {
        let mut stmt = self.db.prepare_cached(
            "INSERT INTO sync_reg (key, time, dev, value) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (key) DO UPDATE SET time = excluded.time, dev = excluded.dev, value = excluded.value",
        )?;
        for key in keys {
            let r = &state.regs[key];
            stmt.execute(params![key, r.stamp.time as i64, r.stamp.dev as i64, r.value])?;
        }
        Ok(())
    }

    fn manga_id_or_stub(&self, source: i64, url: &str, state: &State) -> Result<i64> {
        if let Some(id) = self.find_manga(source, url)? {
            return Ok(id);
        }
        // Normally the manga's own register arrives in the same file; this covers the rest.
        let ride = state
            .regs
            .get(&format!("m{SEP}{source}{SEP}{url}"))
            .and_then(|r| r.value.as_deref())
            .and_then(parts)
            .map(|p| p.1)
            .unwrap_or(json!([]));
        self.db.execute(
            "INSERT INTO manga (source, url, title, artist, author, description, genre, status, thumbnail_url, date_added)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                source, url, ride[0].as_str().unwrap_or(url), ride[1].as_str(), ride[2].as_str(), ride[3].as_str(),
                ride[4].as_str().unwrap_or("[]"), ride[5].as_i64().unwrap_or(0), ride[6].as_str(), ride[7].as_i64().unwrap_or(0)
            ],
        )?;
        Ok(self.db.last_insert_rowid())
    }

    /// Writes registers another device won into the Library.
    fn apply(&self, state: &State, changed: &BTreeSet<String>, now_ms: u64) -> Result<()> {
        for kind in ['m', 'k', 'c', 'g'] {
            for key in changed.iter().filter(|k| k.starts_with(kind)) {
                let reg = &state.regs[key];
                let mut it = key.splitn(4, SEP).skip(1);
                match kind {
                    'm' => {
                        let (Some(source), Some(url)) = (it.next().and_then(|s| s.parse::<i64>().ok()), it.next()) else { continue };
                        let Some((cmp, _)) = reg.value.as_deref().and_then(parts) else { continue };
                        let fav = cmp[0].as_i64().unwrap_or(0) != 0;
                        let id = self.manga_id_or_stub(source, url, state)?;
                        self.db.execute(
                            "UPDATE manga SET favorite = ?1, favorite_modified_at = ?2,
                               date_added = CASE WHEN ?1 = 1 AND date_added = 0 THEN ?2 ELSE date_added END
                             WHERE id = ?3 AND favorite != ?1",
                            params![fav, now_ms as i64, id],
                        )?;
                        if !fav {
                            self.db.execute("DELETE FROM update_failure WHERE manga_id = ?1", [id])?;
                        }
                    }
                    'k' => {
                        let Some(name) = it.next() else { continue };
                        match reg.value.as_deref().and_then(parts) {
                            None => {
                                self.db.execute("DELETE FROM category WHERE name = ?1", [name])?;
                            }
                            Some((cmp, _)) => {
                                self.db.execute(
                                    "INSERT INTO category (name, sort, flags, hidden) VALUES (?1, ?2, ?3, ?4)
                                     ON CONFLICT (name) DO UPDATE SET sort = excluded.sort, flags = excluded.flags, hidden = excluded.hidden",
                                    params![name, cmp[0].as_i64().unwrap_or(0), cmp[1].as_i64().unwrap_or(0), cmp[2].as_i64().unwrap_or(0)],
                                )?;
                            }
                        }
                    }
                    'c' => {
                        let (Some(source), Some(murl), Some(url)) = (it.next().and_then(|s| s.parse::<i64>().ok()), it.next(), it.next()) else { continue };
                        let Some((cmp, ride)) = reg.value.as_deref().and_then(parts) else { continue };
                        let n = |i: usize| cmp[i].as_i64().unwrap_or(0);
                        let manga_id = self.manga_id_or_stub(source, murl, state)?;
                        let updated = self.db.execute(
                            "UPDATE chapter SET read = ?1, bookmark = ?2, last_page_read = ?3 WHERE manga_id = ?4 AND url = ?5",
                            params![n(0), n(1), n(2), manga_id, url],
                        )?;
                        if updated == 0 {
                            self.db.execute(
                                "INSERT INTO chapter (manga_id, url, name, scanlator, read, bookmark, last_page_read, date_fetch,
                                                      date_upload, chapter_number, source_order)
                                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                                params![
                                    manga_id, url, ride[0].as_str().unwrap_or(url), ride[1].as_str(), n(0), n(1), n(2), now_ms as i64,
                                    ride[3].as_i64().unwrap_or(0), ride[2].as_f64().unwrap_or(0.0), ride[4].as_i64().unwrap_or(0)
                                ],
                            )?;
                        }
                        if n(3) != 0 || n(4) != 0 {
                            self.db.execute(
                                "INSERT INTO history (manga_id, chapter_url, last_read, read_duration) VALUES (?1, ?2, ?3, ?4)
                                 ON CONFLICT (manga_id, chapter_url) DO UPDATE SET last_read = excluded.last_read, read_duration = excluded.read_duration",
                                params![manga_id, url, n(3), n(4)],
                            )?;
                        } else {
                            self.db.execute(
                                "UPDATE history SET last_read = 0, read_duration = 0 WHERE manga_id = ?1 AND chapter_url = ?2",
                                params![manga_id, url],
                            )?;
                        }
                    }
                    _ => {
                        let (Some(source), Some(murl), Some(name)) = (it.next().and_then(|s| s.parse::<i64>().ok()), it.next(), it.next()) else { continue };
                        let Some(manga_id) = self.find_manga(source, murl)? else { continue };
                        let cat: Option<i64> =
                            self.db.query_row("SELECT id FROM category WHERE name = ?1", [name], |r| r.get(0)).optional()?;
                        let Some(cat) = cat else { continue };
                        if reg.value.is_some() {
                            self.db.execute("INSERT OR IGNORE INTO manga_category (manga_id, category_id) VALUES (?1, ?2)", params![manga_id, cat])?;
                        } else {
                            self.db.execute("DELETE FROM manga_category WHERE manga_id = ?1 AND category_id = ?2", params![manga_id, cat])?;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Notes local changes, merges the given states, writes what they won into the Library.
    /// One transaction: a crash leaves either all of it or none.
    pub fn sync_merge(&self, remote: &[State], now_ms: u64) -> Result<(usize, usize, State)> {
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        let (local_changes, mut state) = self.capture_in(now_ms)?;
        let mut changed = BTreeSet::new();
        for r in remote {
            changed.extend(state.merge(r));
        }
        self.apply(&state, &changed, now_ms)?;
        self.save_regs(&state, changed.iter())?;
        tx.commit()?;
        Ok((local_changes, changed.len(), state))
    }

    /// Sync now: read every sync file in `folder`, merge, and rewrite this device's own file
    /// if anything changed. Files that don't open with `key` are skipped and left alone.
    pub fn sync_with_folder(&self, folder: &Path, key: &SyncKey) -> Result<SyncReport> {
        self.sync_with_folder_at(folder, key, now_millis() as u64)
    }

    pub fn sync_with_folder_at(&self, folder: &Path, key: &SyncKey, now_ms: u64) -> Result<SyncReport> {
        std::fs::create_dir_all(folder)?;
        let mut report = SyncReport::default();
        let mut remote = Vec::new();
        let mut names: Vec<_> = std::fs::read_dir(folder)?.filter_map(|e| e.ok()).map(|e| e.path()).collect();
        names.sort();
        for path in names {
            if !path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with(FILE_END)) {
                continue;
            }
            // A file that vanished or can't be read right now is tried again next time.
            match std::fs::read(&path).ok().map(|bytes| decode_file(key, &bytes)) {
                Some(Ok(state)) => {
                    remote.push(state);
                    report.files_merged += 1;
                }
                _ => report.files_skipped += 1,
            }
        }
        let (local, pulled, state) = self.sync_merge(&remote, now_ms)?;
        report.local_changes = local;
        report.pulled = pulled;
        report.registers = state.regs.len();

        let own = folder.join(self.sync_file_name()?);
        let digest = state_digest(&state);
        if !own.exists() || self.setting("sync_written")?.as_deref() != Some(digest.as_str()) {
            let bytes = encode_file(key, &state);
            let tmp = own.with_extension("tmp");
            {
                use std::io::Write;
                let mut f = std::fs::File::create(&tmp)?;
                f.write_all(&bytes)?;
                f.sync_all()?;
            }
            std::fs::rename(&tmp, &own)?;
            self.set_setting("sync_written", &digest)?;
            report.wrote_bytes = Some(bytes.len() as u64);
        }
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{MangaDetails, SourceChapter};
    use crate::{DataDir, Profiles};

    struct Device {
        _dir: tempfile::TempDir,
        store: ProfileStore,
    }

    fn device() -> Device {
        let dir = tempfile::tempdir().unwrap();
        let profiles = Profiles::open(DataDir::new(dir.path())).unwrap();
        let p = profiles.create("Reader", None).unwrap();
        let store = profiles.open_store(p.id).unwrap();
        Device { _dir: dir, store }
    }

    fn add(store: &ProfileStore, n: i64, chapters: i64) -> i64 {
        let id = store
            .upsert_manga(&MangaDetails { source: 42, url: format!("/manga/{n}"), title: format!("Manga {n}"), ..Default::default() })
            .unwrap();
        let list: Vec<SourceChapter> = (0..chapters)
            .map(|c| SourceChapter { url: format!("/manga/{n}/ch/{c}"), name: format!("Chapter {c}"), chapter_number: c as f64 + 0.5, source_order: c, ..Default::default() })
            .collect();
        store.sync_chapters(id, &list).unwrap();
        id
    }

    /// Everything sync carries, by stable keys, to compare two devices.
    fn picture(store: &ProfileStore) -> Vec<String> {
        let mut out = Vec::new();
        let q = |sql: &str, out: &mut Vec<String>| {
            let mut stmt = store.db.prepare(sql).unwrap();
            let n = stmt.column_count();
            let mut rows = stmt.query([]).unwrap();
            while let Some(r) = rows.next().unwrap() {
                out.push((0..n).map(|i| format!("{:?}", r.get_ref(i).unwrap())).collect::<Vec<_>>().join("|"));
            }
        };
        q("SELECT 'm', source, url, favorite FROM manga WHERE favorite = 1 ORDER BY 2, 3", &mut out);
        q("SELECT 'c', m.url, c.url, c.read, c.bookmark, c.last_page_read FROM chapter c JOIN manga m ON m.id = c.manga_id
           WHERE c.read OR c.bookmark OR c.last_page_read ORDER BY 2, 3", &mut out);
        q("SELECT 'h', m.url, h.chapter_url, h.last_read, h.read_duration FROM history h JOIN manga m ON m.id = h.manga_id
           WHERE h.last_read != 0 ORDER BY 2, 3", &mut out);
        q("SELECT 'k', name, sort, hidden FROM category ORDER BY 2", &mut out);
        q("SELECT 'g', m.url, c.name FROM manga_category mc JOIN manga m ON m.id = mc.manga_id JOIN category c ON c.id = mc.category_id ORDER BY 2, 3", &mut out);
        out
    }

    #[test]
    fn two_profiles_carry_on_where_the_other_stopped() {
        let folder = tempfile::tempdir().unwrap();
        let key = SyncKey::generate();
        let (a, b) = (device(), device());
        let m = add(&a.store, 1, 5);
        a.store.set_favorite(m, true).unwrap();
        let cat = a.store.create_category("Reading").unwrap();
        a.store.set_manga_categories(m, &[cat]).unwrap();
        let ch = a.store.chapters(m).unwrap();
        a.store.record_progress(ch[0].id, 0, true, 60_000).unwrap();
        a.store.record_progress(ch[1].id, 7, false, 30_000).unwrap();

        let r = a.store.sync_with_folder(folder.path(), &key).unwrap();
        assert!(r.local_changes >= 5 && r.wrote_bytes.is_some(), "{r:?}");
        // B has never seen this manga: it gets the manga, the chapters touched, the category.
        let r = b.store.sync_with_folder(folder.path(), &key).unwrap();
        assert_eq!((r.files_merged, r.local_changes), (1, 0), "{r:?}");
        assert_eq!(picture(&a.store), picture(&b.store));
        let mb = b.store.find_manga(42, "/manga/1").unwrap().unwrap();
        let chb = b.store.chapters(mb).unwrap();
        let reached = chb.iter().find(|c| c.url == "/manga/1/ch/1").unwrap();
        assert_eq!((reached.last_page_read, reached.read, reached.name.as_str()), (7, false, "Chapter 1"));

        // B reads on, unbookmarks nothing, removes the category; A marks chapter 0 unread.
        b.store.record_progress(reached.id, 12, false, 5_000).unwrap();
        let catb = b.store.categories().unwrap()[0].id;
        b.store.delete_category(catb).unwrap();
        a.store.set_chapters_read(&[ch[0].id], false).unwrap();
        b.store.sync_with_folder(folder.path(), &key).unwrap();
        a.store.sync_with_folder(folder.path(), &key).unwrap();
        let r = b.store.sync_with_folder(folder.path(), &key).unwrap();
        assert_eq!(r.local_changes, 0, "applying another device's change must not count as a change here");
        assert_eq!(picture(&a.store), picture(&b.store));
        let cha = a.store.chapters(m).unwrap();
        assert_eq!(cha.iter().find(|c| c.url == "/manga/1/ch/1").unwrap().last_page_read, 12);
        assert!(!cha.iter().find(|c| c.url == "/manga/1/ch/0").unwrap().read, "unread carried over");
        assert!(a.store.categories().unwrap().is_empty(), "the removal carried over");

        // Nothing changed: a sync reads, writes nothing, changes nothing.
        let quiet = a.store.sync_with_folder(folder.path(), &key).unwrap();
        assert_eq!((quiet.local_changes, quiet.pulled, quiet.wrote_bytes), (0, 0, None));

        // Removing from the Library carries over too, and the other key sees nothing.
        a.store.set_favorite(m, false).unwrap();
        a.store.sync_with_folder(folder.path(), &key).unwrap();
        b.store.sync_with_folder(folder.path(), &key).unwrap();
        assert!(b.store.library().unwrap().iter().all(|e| !e.favorite));
        let c = device();
        let r = c.store.sync_with_folder(folder.path(), &SyncKey::generate()).unwrap();
        assert_eq!((r.files_merged, r.files_skipped, r.pulled), (0, 2, 0));
    }

    #[test]
    fn half_written_and_stale_files_in_the_folder_do_no_harm() {
        let folder = tempfile::tempdir().unwrap();
        let key = SyncKey::generate();
        let (a, b) = (device(), device());
        let m = add(&a.store, 1, 3);
        a.store.set_favorite(m, true).unwrap();
        a.store.sync_with_folder(folder.path(), &key).unwrap();
        let a_file = folder.path().join(a.store.sync_file_name().unwrap());
        let old = std::fs::read(&a_file).unwrap();
        let ch = a.store.chapters(m).unwrap();
        a.store.record_progress(ch[2].id, 3, false, 1).unwrap();
        a.store.sync_with_folder(folder.path(), &key).unwrap();
        b.store.sync_with_folder(folder.path(), &key).unwrap();
        let before = picture(&b.store);
        // The folder now shows A's file cut in half, plus an old copy under another name.
        let new = std::fs::read(&a_file).unwrap();
        std::fs::write(&a_file, &new[..new.len() / 2]).unwrap();
        std::fs::write(folder.path().join("old (conflicted copy).inksync"), &old).unwrap();
        let r = b.store.sync_with_folder(folder.path(), &key).unwrap();
        assert_eq!((r.files_skipped, r.pulled), (1, 0), "{r:?}");
        assert_eq!(picture(&b.store), before);
        // A, restored from nothing, gets everything back from B's file alone.
        let a2 = device();
        a2.store.sync_with_folder(folder.path(), &key).unwrap();
        assert_eq!(picture(&a2.store), before);
    }

    /// Random use of three real Profile databases through the app's own functions, syncing
    /// through one folder at random moments: afterwards all three show the same Library.
    #[test]
    fn random_use_of_three_real_profiles_ends_the_same() {
        let mut seed = 0x5EED_u64;
        let mut rnd = move |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        for round in 0..25 {
            let folder = tempfile::tempdir().unwrap();
            let key = SyncKey::generate();
            let devs = [device(), device(), device()];
            for d in &devs {
                for n in 0..3 {
                    add(&d.store, n, 3);
                }
            }
            add(&devs[0].store, 9, 2); // only device 0 knows this one
            let mut now = now_millis() as u64;
            for _ in 0..40 {
                now += 1 + rnd(5000);
                let s = &devs[rnd(3) as usize].store;
                let lib: Vec<i64> = (0..3).map(|n| s.find_manga(42, &format!("/manga/{n}")).unwrap().unwrap()).collect();
                let m = lib[rnd(3) as usize];
                let ch = s.chapters(m).unwrap();
                let c = ch[rnd(ch.len() as u64) as usize].id;
                match rnd(12) {
                    0 | 1 => s.set_favorite(m, rnd(2) == 0).unwrap(),
                    2 | 3 => s.record_progress(c, rnd(30) as i64, rnd(4) == 0, 1000).unwrap(),
                    4 => s.set_chapters_read(&[c], rnd(2) == 0).unwrap(),
                    5 => s.set_bookmark(c, rnd(2) == 0).unwrap(),
                    6 => {
                        s.create_category(["Reading", "Later"][rnd(2) as usize]).unwrap();
                    }
                    7 => {
                        if let Some(cat) = s.categories().unwrap().first() {
                            if rnd(2) == 0 {
                                s.delete_category(cat.id).unwrap();
                            } else {
                                s.set_manga_categories(m, &[cat.id]).unwrap();
                            }
                        }
                    }
                    8 => s.remove_from_history(m).unwrap(),
                    _ => {
                        s.sync_with_folder_at(folder.path(), &key, now).unwrap();
                    }
                }
            }
            for _ in 0..3 {
                for d in &devs {
                    now += 1000;
                    d.store.sync_with_folder_at(folder.path(), &key, now).unwrap();
                }
            }
            for d in &devs {
                assert_eq!(picture(&d.store), picture(&devs[0].store), "round {round}");
                let quiet = d.store.sync_with_folder_at(folder.path(), &key, now + 5000).unwrap();
                assert_eq!((quiet.local_changes, quiet.pulled), (0, 0), "round {round}: {quiet:?}");
            }
        }
    }
}
