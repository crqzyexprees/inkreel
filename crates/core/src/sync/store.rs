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
//! | `e␟source␟url`              | Edit info (not a picked picture file); removal record |                                             |
//! | `s␟source␟name`             | a saved search: name, text, filters; removal record   |                                             |
//! | `f␟source␟global␟search`    | a Feed (search: its saved search's name, or empty for Latest): its place; removal record |          |
//! | `x␟merged url`              | a merged manga's Info Source and Duplicates mode; removal record | |
//! | `r␟merged url␟source␟url`   | one Source of it: updates, priority, downloads; removal record | the Source manga's title, cover |
//!
//! The merged manga itself (Source 6969) has the `m`, `g` and `e` registers any manga has.
//! Only chapters that were ever read, bookmarked or opened get a register.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

use rand_core::{OsRng, RngCore};
use rusqlite::{OptionalExtension, params};
use serde_json::{Value, json};

use super::{Reg, SharedClock, Stamp, State, SyncKey, decode_file, encode_file};
use crate::{Error, ProfileStore, Result, now_millis};

pub(crate) const SEP: char = '\u{1f}';
/// Sync files end with this; anything else in the folder is left alone.
pub const FILE_END: &str = ".inksync";

const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS sync_reg (
    key   TEXT PRIMARY KEY,
    time  INTEGER NOT NULL,
    dev   INTEGER NOT NULL,
    value BLOB,
    out   INTEGER NOT NULL DEFAULT 1  -- 1 = not yet in one of this device's files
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
    /// Files already merged at an earlier sync and unchanged since: not read again.
    pub files_known: usize,
    /// Bytes this device wrote to the folder (nothing when nothing changed).
    pub wrote_bytes: Option<u64>,
    /// True when that was its whole state again rather than a small file of changes.
    pub wrote_whole: bool,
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

pub(crate) fn parts(value: &[u8]) -> Option<(Value, Value)> {
    let (c, r) = split(value);
    Some((serde_json::from_slice(c).ok()?, serde_json::from_slice(r).ok()?))
}

// Register keys and values, built in one place: what the Library notes and what the phone
// bridge reads from Komikku's file must be the same bytes, or each would undo the other.

pub(crate) fn manga_key(source: i64, url: &str) -> String {
    format!("m{SEP}{source}{SEP}{url}")
}

/// A merged manga's own settings: which Source is its Info Source, and its Duplicates mode.
/// One register, so two computers can't end with two Info Sources.
pub(crate) fn merged_key(merge_url: &str) -> String {
    format!("x{SEP}{merge_url}")
}

pub(crate) fn merged_value(info: Option<(i64, &str)>, mode: i64) -> Vec<u8> {
    value(&json!([info.map(|i| i.0), info.map(|i| i.1), mode]), &json!([]))
}

/// One Source of a merged manga.
pub(crate) fn merge_source_key(merge_url: &str, source: i64, url: &str) -> String {
    format!("r{SEP}{merge_url}{SEP}{source}{SEP}{url}")
}

/// `place`: where it is in the order (0 first). The Source manga's title and cover ride
/// along, so a computer that doesn't have that manga can make it at once.
pub(crate) fn merge_source_value(updates: bool, place: i64, downloads: bool, title: Option<&str>, cover: Option<&str>) -> Vec<u8> {
    value(&json!([updates as i64, place, downloads as i64]), &json!([title, cover]))
}

pub(crate) fn chapter_key(source: i64, manga_url: &str, chapter_url: &str) -> String {
    format!("c{SEP}{source}{SEP}{manga_url}{SEP}{chapter_url}")
}

pub(crate) fn category_key(name: &str) -> String {
    format!("k{SEP}{name}")
}

pub(crate) fn member_key(source: i64, manga_url: &str, category: &str) -> String {
    format!("g{SEP}{source}{SEP}{manga_url}{SEP}{category}")
}

pub(crate) fn edit_key(source: i64, manga_url: &str) -> String {
    format!("e{SEP}{source}{SEP}{manga_url}")
}

pub(crate) fn edit_value(
    title: Option<&str>,
    author: Option<&str>,
    artist: Option<&str>,
    description: Option<&str>,
    genre: Option<&str>,
    status: Option<i64>,
    cover_url: Option<&str>,
) -> Vec<u8> {
    value(&json!([title, author, artist, description, genre, status, cover_url]), &json!([]))
}

pub(crate) fn saved_search_key(source: i64, name: &str) -> String {
    // ASCII only, as the table's COLLATE NOCASE: "Éxito" and "éxito" are two searches.
    format!("s{SEP}{source}{SEP}{}", name.to_ascii_lowercase())
}

pub(crate) fn saved_search_value(name: &str, query: &str, filters_json: &str) -> Vec<u8> {
    value(&json!([name, query, filters_json]), &json!([]))
}

/// `saved_name`: the Feed's saved search, `None` for the Source's Latest list.
pub(crate) fn feed_key(source: i64, global: bool, saved_name: Option<&str>) -> String {
    format!("f{SEP}{source}{SEP}{}{SEP}{}", global as u8, saved_name.unwrap_or("").to_ascii_lowercase())
}

pub(crate) fn feed_value(position: i64) -> Vec<u8> {
    value(&json!([position]), &json!([]))
}

/// The merged manga a register is about: its `x` and `r` registers, and the `m`, `g`, `e` of
/// the merged manga itself.
fn merged_of_key(key: &str) -> Option<&str> {
    let mut it = key.split(SEP);
    match (it.next()?, it.next()?) {
        ("x" | "r", url) => Some(url),
        ("m" | "g" | "e", source) if source.parse() == Ok(crate::MERGED_SOURCE) => it.next(),
        _ => None,
    }
}

/// Whether `key` is a merged manga's settings whose Sources this device has no register for at
/// all: they haven't arrived yet (their file is still being copied), so it isn't here to hold
/// them, which is no removal.
fn merged_waits_for_its_sources(key: &str, state: &State) -> bool {
    let Some(url) = key.strip_prefix(&format!("x{SEP}")) else { return false };
    let prefix = format!("r{SEP}{url}{SEP}");
    // Removal records of an earlier merge at that address don't count.
    !state.regs.range(prefix.clone()..).take_while(|(k, _)| k.starts_with(&prefix)).any(|(_, r)| r.value.is_some())
}

/// Whether `key` is a Feed of a saved search this device has no register for at all (a saved
/// search removed here does have one).
fn feed_waits_for_its_search(key: &str, state: &State) -> bool {
    let mut it = key.splitn(4, SEP);
    let (Some("f"), Some(source), Some(_), Some(name)) = (it.next(), it.next(), it.next(), it.next()) else { return false };
    !name.is_empty() && !state.regs.contains_key(&format!("s{SEP}{source}{SEP}{name}"))
}

/// `cmp`: read, bookmark, page reached, last read (ms), Reading Time (ms). The rest rides
/// along so another device can make the row.
pub(crate) fn chapter_value(cmp: [i64; 5], name: &str, scanlator: Option<&str>, number: f64, date_upload: i64, source_order: i64) -> Vec<u8> {
    value(&json!(cmp), &json!([name, scanlator, number, date_upload, source_order]))
}

/// What rides along with a manga's Library state, so another device can show it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct MangaRide {
    pub title: String,
    pub artist: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    pub genre: String,
    pub status: i64,
    pub thumbnail_url: Option<String>,
    pub date_added: i64,
}

pub(crate) fn manga_value(favorite: bool, r: &MangaRide) -> Vec<u8> {
    value(
        &json!([favorite as i64]),
        &json!([r.title, r.artist, r.author, r.description, r.genre, r.status, r.thumbnail_url, r.date_added]),
    )
}

pub(crate) fn category_value(sort: i64, flags: i64, hidden: bool) -> Vec<u8> {
    value(&json!([sort, flags, hidden as i64]), &json!([]))
}

pub(crate) fn member_value() -> Vec<u8> {
    value(&json!([]), &json!([]))
}

/// The compared part of a register's value.
pub(crate) fn cmp_of(value: &[u8]) -> Option<Value> {
    serde_json::from_slice(split(value).0).ok()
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
        self.new_sync_file_name()
    }

    fn new_sync_file_name(&self) -> Result<String> {
        let mut b = [0u8; 16];
        OsRng.fill_bytes(&mut b);
        let n = format!("{}{FILE_END}", hex::encode(b));
        self.set_setting("sync_file", &n)?;
        Ok(n)
    }

    pub(crate) fn sync_clock(&self) -> Result<SharedClock> {
        let raw = self.setting("sync_clock")?.unwrap_or_default();
        let mut it = raw.split(',');
        let mut n = || it.next().and_then(|v| v.parse::<i128>().ok()).unwrap_or(0);
        Ok(SharedClock { offset: n() as i64, last: n() as u64, boot: n() as u64, boot_ms: n() as u64 })
    }

    fn set_sync_clock(&self, c: &SharedClock) -> Result<()> {
        self.set_setting("sync_clock", &format!("{},{},{},{}", c.offset, c.last, c.boot, c.boot_ms))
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
    /// Rows written through this connection since it was opened: the same number again means
    /// nothing was done through it meanwhile (cheap to ask, unlike [`Self::sync_capture`]).
    pub fn writes(&self) -> u64 {
        self.db.total_changes()
    }

    pub fn sync_capture(&self, wall_ms: u64) -> Result<(usize, State)> {
        let tx = self.write_tx()?;
        let mut clock = self.sync_clock()?;
        let now = clock.now(wall_ms);
        let out = self.capture_in(now, clock.offset)?;
        self.set_sync_clock(&clock)?;
        tx.commit()?;
        Ok(out)
    }

    /// `now_ms` is the shared time; `offset` turns the Library's own times into it.
    fn capture_in(&self, now_ms: u64, offset: i64) -> Result<(usize, State)> {
        let shared = |t: i64| (t as i128 + offset as i128).clamp(0, i64::MAX as i128) as u64;
        let dev = self.sync_device()?;
        let mut state = self.sync_state()?;
        // A device's first look at its Library: what is already there is old news, not a change
        // made now. Stamped as early as can be (or at the Library's own time, when it has one),
        // it can't undo what other devices changed since; what only this device has still spreads.
        let first = state.regs.is_empty() && self.setting("sync_captured")?.is_none();
        // A build from before Feeds kept the Feed registers it was sent without making the
        // Feeds. Made now, once, or they'd look removed here.
        if self.setting("sync_feeds")?.is_none() {
            let held: BTreeSet<String> =
                state.regs.iter().filter(|(k, r)| k.starts_with('f') && r.value.is_some()).map(|(k, _)| k.clone()).collect();
            if !held.is_empty() {
                // Feeds only: nothing is taken apart.
                self.apply(&state, &held, now_ms)?;
            }
            self.set_setting("sync_feeds", "1")?;
        }
        // A build from before merged manga kept their registers without making them. Those
        // merged manga (none of their Sources here) are made once, after the Library's own
        // changes are noted, or they'd look removed here.
        let unmade: HashSet<String> = if self.setting("sync_merges")?.is_none() {
            let here: HashSet<String> =
                self.db.prepare("SELECT DISTINCT merge_url FROM merged")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
            state
                .regs
                .iter()
                .filter(|(k, r)| k.starts_with(['r', 'x']) && r.value.is_some())
                .filter_map(|(k, _)| merged_of_key(k))
                .filter(|u| !here.contains(*u))
                .map(str::to_owned)
                .collect()
        } else {
            HashSet::new()
        };
        let real_now = now_ms;
        let now_ms = if first { 1 } else { now_ms };
        let mut changed: Vec<String> = Vec::new();
        let mut present: HashSet<String> = HashSet::new();

        // Manga, by id, for building keys.
        struct M {
            source: i64,
            url: String,
            favorite: bool,
            fav_at: Option<i64>,
            ride: MangaRide,
        }
        let mut manga: HashMap<i64, M> = HashMap::new();
        {
            let mut stmt = self.db.prepare(
                "SELECT id, source, url, favorite, favorite_modified_at, title, artist, author, description, genre,
                        status, thumbnail_url, date_added FROM manga",
            )?;
            let mut rows = stmt.query([])?;
            while let Some(r) = rows.next()? {
                let ride = MangaRide {
                    title: r.get(5)?,
                    artist: r.get(6)?,
                    author: r.get(7)?,
                    description: r.get(8)?,
                    genre: r.get(9)?,
                    status: r.get(10)?,
                    thumbnail_url: r.get(11)?,
                    date_added: r.get(12)?,
                };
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
                let key = chapter_key(m.source, &m.url, r.get_ref(1)?.as_str().unwrap_or_default());
                let held = state.regs.get(&key);
                if held.is_none() && read == 0 && mark == 0 && page == 0 && last == 0 && dur == 0 {
                    continue;
                }
                touched_manga.insert(r.get(0)?);
                let v = chapter_value(
                    [read, mark, page, last, dur],
                    &r.get::<_, String>(7)?,
                    r.get::<_, Option<String>>(8)?.as_deref(),
                    r.get(9)?,
                    r.get(10)?,
                    r.get(11)?,
                );
                let held_cmp = held.and_then(|h| h.value.as_deref()).map(|v| split(v).0);
                if held_cmp == Some(split(&v).0) {
                    continue;
                }
                // The Library's own time of reading is the time of the change, when the change
                // includes a reading.
                let held_last = held_cmp
                    .and_then(|c| serde_json::from_slice::<Value>(c).ok())
                    .and_then(|v| v.get(3).and_then(Value::as_i64))
                    .unwrap_or(0);
                let at = if last > held_last && shared(last) <= real_now { shared(last) } else { now_ms };
                if state.set_local(&key, Some(v), at, dev) {
                    changed.push(key);
                }
            }
        }

        for (id, m) in &manga {
            let key = manga_key(m.source, &m.url);
            let held = state.regs.get(&key);
            if held.is_none() && !m.favorite && !touched_manga.contains(id) {
                continue;
            }
            let v = manga_value(m.favorite, &m.ride);
            if held.and_then(|h| h.value.as_deref()).map(|v| split(v).0) == Some(split(&v).0) {
                continue;
            }
            let at = m.fav_at.filter(|&t| t > 0).map(shared).filter(|&t| t <= real_now).unwrap_or(now_ms);
            if state.set_local(&key, Some(v), at, dev) {
                changed.push(key);
            }
        }

        // Categories and who is in them: these can be removed, so a missing one is a removal.
        {
            let mut stmt = self.db.prepare("SELECT name, sort, flags, hidden FROM category")?;
            let mut rows = stmt.query([])?;
            while let Some(r) = rows.next()? {
                let key = category_key(&r.get::<_, String>(0)?);
                let v = category_value(r.get(1)?, r.get(2)?, r.get::<_, i64>(3)? != 0);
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
                let key = member_key(m.source, &m.url, &r.get::<_, String>(1)?);
                if state.set_local(&key, Some(member_value()), now_ms, dev) {
                    changed.push(key.clone());
                }
                present.insert(key);
            }
        }
        // Edit info and saved searches.
        {
            let mut stmt = self.db.prepare("SELECT manga_id, title, author, artist, description, genre, status, cover_url FROM manga_edit")?;
            let mut rows = stmt.query([])?;
            while let Some(r) = rows.next()? {
                let Some(m) = manga.get(&r.get::<_, i64>(0)?) else { continue };
                let key = edit_key(m.source, &m.url);
                let v = edit_value(
                    r.get::<_, Option<String>>(1)?.as_deref(),
                    r.get::<_, Option<String>>(2)?.as_deref(),
                    r.get::<_, Option<String>>(3)?.as_deref(),
                    r.get::<_, Option<String>>(4)?.as_deref(),
                    r.get::<_, Option<String>>(5)?.as_deref(),
                    r.get::<_, Option<i64>>(6)?,
                    r.get::<_, Option<String>>(7)?.as_deref(),
                );
                if state.set_local(&key, Some(v), now_ms, dev) {
                    changed.push(key.clone());
                }
                present.insert(key);
            }
            let mut stmt = self.db.prepare("SELECT source, name, query, filters_json FROM saved_search")?;
            let mut rows = stmt.query([])?;
            while let Some(r) = rows.next()? {
                let name: String = r.get(1)?;
                let key = saved_search_key(r.get::<_, i64>(0)?, &name);
                let v = saved_search_value(&name, &r.get::<_, String>(2)?, &r.get::<_, String>(3)?);
                if state.set_local(&key, Some(v), now_ms, dev) {
                    changed.push(key.clone());
                }
                present.insert(key);
            }
            let mut stmt = self.db.prepare(
                "SELECT f.source, f.global, s.name, f.position FROM feed f LEFT JOIN saved_search s ON s.id = f.saved_search",
            )?;
            let mut rows = stmt.query([])?;
            while let Some(r) = rows.next()? {
                let key = feed_key(r.get(0)?, r.get::<_, i64>(1)? != 0, r.get::<_, Option<String>>(2)?.as_deref());
                if state.set_local(&key, Some(feed_value(r.get(3)?)), now_ms, dev) {
                    changed.push(key.clone());
                }
                present.insert(key);
            }
        }
        // Merged manga: their Sources, in order, and their own settings.
        {
            let mut stmt = self.db.prepare(
                "SELECT r.merge_url, r.manga_source, r.manga_url, r.get_chapter_updates, r.download_chapters, r.info_manga,
                        r.chapter_sort_mode, m.title, m.thumbnail_url, r.chapter_priority
                 FROM merged r LEFT JOIN manga m ON m.id = r.manga_id
                 ORDER BY r.merge_id, r.manga_source = 6969, r.chapter_priority, r.manga_source, r.manga_url",
            )?;
            let mut rows = stmt.query([])?;
            // The merged manga being read: its address and its Info Source.
            let mut at: Option<(String, Option<(i64, String)>)> = None;
            while let Some(r) = rows.next()? {
                let (merge_url, source, url): (String, i64, String) = (r.get(0)?, r.get(1)?, r.get(2)?);
                if at.as_ref().is_none_or(|a| a.0 != merge_url) {
                    at = Some((merge_url.clone(), None));
                }
                let cur = at.as_mut().expect("set above");
                let (key, v) = if source == crate::MERGED_SOURCE {
                    // Its own reference comes last (see ORDER BY).
                    (merged_key(&merge_url), merged_value(cur.1.as_ref().map(|i| (i.0, i.1.as_str())), r.get(6)?))
                } else {
                    if r.get::<_, bool>(5)? {
                        cur.1 = Some((source, url.clone()));
                    }
                    // The priority as stored, never renumbered: a number that changed here is
                    // a change made here, so settling can't undo one made elsewhere.
                    let v = merge_source_value(
                        r.get(3)?,
                        r.get(9)?,
                        r.get(4)?,
                        r.get::<_, Option<String>>(7)?.as_deref(),
                        r.get::<_, Option<String>>(8)?.as_deref(),
                    );
                    (merge_source_key(&merge_url, source, &url), v)
                };
                present.insert(key.clone());
                // A title or cover that changed is not a change to the merge.
                if state.regs.get(&key).and_then(|h| h.value.as_deref()).map(|h| split(h).0) == Some(split(&v).0) {
                    continue;
                }
                if state.set_local(&key, Some(v), now_ms, dev) {
                    changed.push(key);
                }
            }
        }
        let gone: Vec<String> = state
            .regs
            .iter()
            .filter(|(k, r)| k.starts_with(['k', 'g', 'e', 's', 'f', 'r', 'x']) && r.value.is_some() && !present.contains(*k))
            // A Feed whose saved search hasn't arrived yet (its file is still being copied) was
            // never made here: that's not a Feed removed here.
            .filter(|(k, _)| !feed_waits_for_its_search(k, &state) && !merged_waits_for_its_sources(k, &state))
            .filter(|(k, _)| !merged_of_key(k).is_some_and(|u| unmade.contains(u)))
            .map(|(k, _)| k.clone())
            .collect();
        for key in gone {
            if state.set_local(&key, None, now_ms, dev) {
                changed.push(key);
            }
        }

        self.save_regs(&state, changed.iter())?;
        if self.setting("sync_merges")?.is_none() {
            let held: BTreeSet<String> = state
                .regs
                .iter()
                .filter(|(k, r)| r.value.is_some() && merged_of_key(k).is_some_and(|u| unmade.contains(u)))
                .map(|(k, _)| k.clone())
                .collect();
            if !held.is_empty() {
                // Values only, no removals: nothing is taken apart.
                self.apply(&state, &held, real_now)?;
            }
            self.set_setting("sync_merges", "1")?;
        }
        if first {
            self.set_setting("sync_captured", "1")?;
        }
        Ok((changed.len(), state))
    }

    fn save_regs<'a>(&self, state: &State, keys: impl Iterator<Item = &'a String>) -> Result<()> {
        let mut stmt = self.db.prepare_cached(
            "INSERT INTO sync_reg (key, time, dev, value) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (key) DO UPDATE SET time = excluded.time, dev = excluded.dev, value = excluded.value, out = 1",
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

    /// Writes registers another device won into the Library. Returns the merged manga taken apart,
    /// whose cover pictures are to be deleted once this is committed.
    fn apply(&self, state: &State, changed: &BTreeSet<String>, now_ms: u64) -> Result<Vec<i64>> {
        // A saved search that arrives brings in the Feeds that were waiting for it.
        let waiting: BTreeSet<String> = changed
            .iter()
            .filter(|k| k.starts_with('s') && state.regs[*k].value.is_some())
            .flat_map(|k| {
                let rest = k[1..].to_owned();
                let (source, name) = rest[SEP.len_utf8()..].split_once(SEP).map(|(a, b)| (a.to_owned(), b.to_owned())).unwrap_or_default();
                ["0", "1"].map(|g| format!("f{SEP}{source}{SEP}{g}{SEP}{name}"))
            })
            .filter(|f| !changed.contains(f) && state.regs.get(f).is_some_and(|r| r.value.is_some()))
            .collect();
        // Merged manga whose Sources or settings changed: settled once all is applied. With the
        // Sources removed now, each as it was.
        let mut merged_touched: BTreeMap<String, Vec<crate::MergeSource>> = BTreeMap::new();
        // Feeds after saved searches: a Feed points at one. A merged manga's Sources after
        // the manga themselves.
        for kind in ['m', 'k', 'c', 'g', 'e', 's', 'f', 'r', 'x'] {
            for key in changed.iter().chain(&waiting).filter(|k| k.starts_with(kind)) {
                let reg = &state.regs[key];
                let mut it = key.splitn(4, SEP).skip(1);
                match kind {
                    'r' => {
                        let (Some(merge_url), Some(source), Some(url)) = (it.next(), it.next().and_then(|s| s.parse::<i64>().ok()), it.next()) else { continue };
                        match reg.value.as_deref().and_then(parts) {
                            None => {
                                let Some(merged) = self.find_manga(crate::MERGED_SOURCE, merge_url)? else { continue };
                                let was = self.merge_sources(merged)?.into_iter().find(|s| s.source == source && s.url == url);
                                self.db.execute(
                                    "DELETE FROM merged WHERE merge_id = ?1 AND manga_source = ?2 AND manga_url = ?3",
                                    params![merged, source, url],
                                )?;
                                merged_touched.entry(merge_url.to_owned()).or_default().extend(was);
                            }
                            Some((c, ride)) => {
                                let merged = self.manga_id_or_stub(crate::MERGED_SOURCE, merge_url, state)?;
                                let manga = match self.find_manga(source, url)? {
                                    Some(id) => id,
                                    // Not here (out of the Library and unread, it isn't synced
                                    // by itself): a bare manga, which a Refresh fills in.
                                    None => {
                                        self.db.execute(
                                            "INSERT INTO manga (source, url, title, thumbnail_url) VALUES (?1, ?2, ?3, ?4)",
                                            params![source, url, ride[0].as_str().unwrap_or(url), ride[1].as_str()],
                                        )?;
                                        self.db.last_insert_rowid()
                                    }
                                };
                                self.db.execute(
                                    "INSERT INTO merged (info_manga, get_chapter_updates, chapter_sort_mode, chapter_priority,
                                                         download_chapters, merge_id, merge_url, manga_id, manga_url, manga_source)
                                     VALUES (0, ?1, 0, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                                     ON CONFLICT (merge_id, manga_source, manga_url) DO UPDATE SET
                                       get_chapter_updates = excluded.get_chapter_updates, chapter_priority = excluded.chapter_priority,
                                       download_chapters = excluded.download_chapters, manga_id = COALESCE(manga_id, excluded.manga_id)",
                                    params![c[0].as_i64().unwrap_or(1) != 0, c[1].as_i64().unwrap_or(0), c[2].as_i64().unwrap_or(1) != 0, merged, merge_url, manga, url, source],
                                )?;
                                if c[0].as_i64() == Some(0) {
                                    self.db.execute("DELETE FROM update_failure WHERE manga_id = ?1", [manga])?;
                                }
                                merged_touched.entry(merge_url.to_owned()).or_default();
                            }
                        }
                    }
                    'x' => {
                        let Some(merge_url) = it.next() else { continue };
                        if reg.value.is_none()
                            && let Some(merged) = self.find_manga(crate::MERGED_SOURCE, merge_url)?
                        {
                            // Unmerged elsewhere: its own reference goes (its Sources' go by theirs).
                            self.db.execute("DELETE FROM merged WHERE merge_id = ?1 AND manga_source = ?2", params![merged, crate::MERGED_SOURCE])?;
                        }
                        merged_touched.entry(merge_url.to_owned()).or_default();
                    }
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
                    'e' => {
                        let (Some(source), Some(url)) = (it.next().and_then(|s| s.parse::<i64>().ok()), it.next()) else { continue };
                        match reg.value.as_deref().and_then(parts) {
                            None => {
                                let Some(id) = self.find_manga(source, url)? else { continue };
                                // A picture file picked on this device stays.
                                self.db.execute(
                                    "UPDATE manga_edit SET title = NULL, author = NULL, artist = NULL, description = NULL,
                                       genre = NULL, status = NULL, cover_url = NULL WHERE manga_id = ?1",
                                    [id],
                                )?;
                                self.db.execute("DELETE FROM manga_edit WHERE manga_id = ?1 AND cover_file = 0", [id])?;
                            }
                            Some((c, _)) => {
                                let id = self.manga_id_or_stub(source, url, state)?;
                                self.db.execute(
                                    "INSERT INTO manga_edit (manga_id, title, author, artist, description, genre, status, cover_url)
                                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                                     ON CONFLICT (manga_id) DO UPDATE SET title = excluded.title, author = excluded.author,
                                       artist = excluded.artist, description = excluded.description, genre = excluded.genre,
                                       status = excluded.status, cover_url = excluded.cover_url",
                                    params![id, c[0].as_str(), c[1].as_str(), c[2].as_str(), c[3].as_str(), c[4].as_str(), c[5].as_i64(), c[6].as_str()],
                                )?;
                            }
                        }
                    }
                    's' => {
                        let (Some(source), Some(name)) = (it.next().and_then(|s| s.parse::<i64>().ok()), it.next()) else { continue };
                        match reg.value.as_deref().and_then(parts) {
                            None => {
                                self.db.execute("DELETE FROM saved_search WHERE source = ?1 AND name = ?2", params![source, name])?;
                            }
                            Some((c, _)) => {
                                self.db.execute(
                                    "INSERT INTO saved_search (source, name, query, filters_json) VALUES (?1, ?2, ?3, ?4)
                                     ON CONFLICT (source, name) DO UPDATE SET name = excluded.name, query = excluded.query, filters_json = excluded.filters_json",
                                    params![source, c[0].as_str().unwrap_or(name), c[1].as_str().unwrap_or(""), c[2].as_str().unwrap_or("[]")],
                                )?;
                            }
                        }
                    }
                    'f' => {
                        let (Some(source), Some(global), Some(name)) =
                            (it.next().and_then(|s| s.parse::<i64>().ok()), it.next().map(|g| g != "0"), it.next())
                        else {
                            continue;
                        };
                        let search: Option<i64> = if name.is_empty() {
                            None
                        } else {
                            let id = self
                                .db
                                .query_row("SELECT id FROM saved_search WHERE source = ?1 AND name = ?2", params![source, name], |r| r.get(0))
                                .optional()?;
                            // Its saved search isn't here (it was deleted, which took the Feed along).
                            let Some(id) = id else { continue };
                            Some(id)
                        };
                        match reg.value.as_deref().and_then(parts) {
                            None => {
                                self.db.execute(
                                    "DELETE FROM feed WHERE source = ?1 AND global = ?2 AND saved_search IS ?3",
                                    params![source, global, search],
                                )?;
                            }
                            Some((c, _)) => {
                                let position = c[0].as_i64().unwrap_or(0);
                                let moved = self.db.execute(
                                    "UPDATE feed SET position = ?4 WHERE source = ?1 AND global = ?2 AND saved_search IS ?3",
                                    params![source, global, search, position],
                                )?;
                                if moved == 0 {
                                    self.db.execute(
                                        "INSERT INTO feed (source, saved_search, global, position) VALUES (?1, ?2, ?3, ?4)",
                                        params![source, search, global, position],
                                    )?;
                                }
                            }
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
        let mut taken_apart = Vec::new();
        for (merge_url, removed) in &merged_touched {
            taken_apart.extend(self.settle_merged(merge_url, state, removed)?);
        }
        Ok(taken_apart)
    }

    /// After a merged manga's Sources or settings arrived: it has the Info Source and Duplicates
    /// mode its register names (the order is the priorities, see [`ProfileStore::merge_sources`]).
    /// One whose last Sources were `removed` now (two computers each removed the ones the other
    /// kept) is taken apart as Unmerge does, rather than left in the Library with no chapters.
    /// Until its Sources arrive there's nothing to settle. Returns the merged manga if it was taken
    /// apart.
    fn settle_merged(&self, merge_url: &str, state: &State, removed: &[crate::MergeSource]) -> Result<Option<i64>> {
        let Some(merged) = self.find_manga(crate::MERGED_SOURCE, merge_url)? else { return Ok(None) };
        let own = crate::MERGED_SOURCE;
        let refs: Vec<i64> = {
            let mut stmt = self.db.prepare(
                "SELECT id FROM merged WHERE merge_id = ?1 AND manga_source != ?2 ORDER BY chapter_priority, manga_source, manga_url",
            )?;
            stmt.query_map(params![merged, own], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?
        };
        if refs.is_empty() {
            if removed.is_empty() {
                return Ok(None);
            }
            self.take_apart(merged, removed)?;
            return Ok(Some(merged));
        }
        let Some((c, _)) = state.regs.get(&merged_key(merge_url)).and_then(|r| r.value.as_deref()).and_then(parts) else { return Ok(None) };
        self.db.execute(
            "INSERT INTO merged (info_manga, get_chapter_updates, chapter_sort_mode, chapter_priority, download_chapters,
                                 merge_id, merge_url, manga_id, manga_url, manga_source)
             VALUES (0, 0, ?1, -1, 0, ?2, ?3, ?2, ?3, ?4)
             ON CONFLICT (merge_id, manga_source, manga_url) DO UPDATE SET chapter_sort_mode = excluded.chapter_sort_mode",
            params![c[2].as_i64().unwrap_or(0), merged, merge_url, own],
        )?;
        // The Source named, if it's here; else the one that was; else the first.
        let named: Option<i64> = match (c[0].as_i64(), c[1].as_str()) {
            (Some(source), Some(url)) => self
                .db
                .query_row("SELECT id FROM merged WHERE merge_id = ?1 AND manga_source = ?2 AND manga_url = ?3", params![merged, source, url], |r| r.get(0))
                .optional()?,
            _ => None,
        };
        let held: Option<i64> = self
            .db
            .query_row("SELECT MIN(id) FROM merged WHERE merge_id = ?1 AND manga_source != ?2 AND info_manga = 1", params![merged, own], |r| r.get(0))?;
        let info = named.or(held).unwrap_or(refs[0]);
        self.db.execute("UPDATE merged SET info_manga = (id = ?1) WHERE merge_id = ?2 AND manga_source != ?3", params![info, merged, own])?;
        self.copy_merge_info(merged)?;
        Ok(None)
    }

    /// Notes local changes, merges the given states, writes what they won into the Library.
    /// One transaction: a crash leaves either all of it or none. `boot` is which start of the
    /// computer this is and the time since (see [`SharedClock::now_since_boot`]).
    pub fn sync_merge(&self, remote: &[State], wall_ms: u64, boot: Option<(u64, u64)>) -> Result<(usize, usize, State)> {
        self.sync_merge_with(wall_ms, boot, |_, _, _| remote)
    }

    /// [`Self::sync_merge`], the states to merge made by `remote` from this Profile's state once
    /// its local changes are noted, with the clock's offset and the shared time now (in the same
    /// transaction, so a change made meanwhile can't be missed).
    pub(crate) fn sync_merge_with<R: AsRef<[State]>>(
        &self,
        wall_ms: u64,
        boot: Option<(u64, u64)>,
        remote: impl FnOnce(&State, i64, u64) -> R,
    ) -> Result<(usize, usize, State)> {
        let tx = self.write_tx()?;
        let mut clock = self.sync_clock()?;
        let now = match boot {
            Some((id, ms)) => clock.now_since_boot(wall_ms, id, ms),
            None => clock.now(wall_ms),
        };
        let (local_changes, mut state) = self.capture_in(now, clock.offset)?;
        let remote = remote(&state, clock.offset, now);
        let mut changed = BTreeSet::new();
        for r in remote.as_ref() {
            clock.observe(wall_ms, r.newest());
            changed.extend(state.merge(r));
        }
        let taken_apart = self.apply(&state, &changed, wall_ms)?;
        self.save_regs(&state, changed.iter())?;
        self.set_sync_clock(&clock)?;
        tx.commit()?;
        for merged in taken_apart {
            self.remove_custom_covers(merged);
        }
        Ok((local_changes, changed.len(), state))
    }

    /// Sync now: read the sync files in `folder` that are new or changed, merge, and write
    /// this device's changes as a small file (or its whole state again when the small files
    /// have added up). Files that don't open with `key` are skipped and left alone.
    pub fn sync_with_folder(&self, folder: &Path, key: &SyncKey) -> Result<SyncReport> {
        self.sync_folder_inner(folder, key, now_millis() as u64, boot_time())
    }

    /// The same with the clock given (tests).
    pub fn sync_with_folder_at(&self, folder: &Path, key: &SyncKey, now_ms: u64) -> Result<SyncReport> {
        self.sync_folder_inner(folder, key, now_ms, None)
    }

    fn sync_folder_inner(&self, folder: &Path, key: &SyncKey, wall_ms: u64, boot: Option<(u64, u64)>) -> Result<SyncReport> {
        use std::io::Read;
        // One sync at a time in this app (opening a Profile and Sync now can overlap).
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        // Never made here: a drive that isn't mounted would get a folder of its own on this disk.
        if !folder.is_absolute() {
            return Err(Error::Sync("Use the folder's full path".into()));
        }
        if !folder.is_dir() {
            return Err(Error::Sync("The folder isn't there. Is the drive connected?".into()));
        }
        self.sync_schema()?;
        // A new key: everything is written again under it, and this device's files under the
        // old one go (they hold nothing the new key can read).
        let key_id = key.fingerprint();
        if self.setting("sync_key_id")?.as_deref() != Some(key_id.as_str()) {
            let small: Vec<String> =
                self.setting("sync_small")?.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
            for name in small.iter().chain(self.setting("sync_file")?.iter()) {
                let _ = std::fs::remove_file(folder.join(name));
            }
            self.set_setting("sync_small", "[]")?;
            self.new_sync_file_name()?;
        }
        self.set_setting("sync_key_id", &key_id)?;
        let mut report = SyncReport::default();
        // Files merged before, by name, length and the 24 random bytes each write starts with.
        let known: HashSet<String> =
            self.setting("sync_seen")?.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let mut seen: Vec<String> = Vec::new();
        let mut remote = Vec::new();
        let mut names: Vec<_> = std::fs::read_dir(folder)?.filter_map(|e| e.ok()).map(|e| e.path()).collect();
        names.sort();
        for path in names {
            let Some(name) = path.file_name().and_then(|n| n.to_str()).filter(|n| n.ends_with(FILE_END)) else { continue };
            // A file that vanished or can't be read right now is tried again next time.
            let Ok(mut f) = std::fs::File::open(&path) else {
                report.files_skipped += 1;
                continue;
            };
            let mut head = [0u8; 24];
            let len = f.metadata().map(|m| m.len()).unwrap_or(0);
            // No Library comes near this; a file this big is not ours, and isn't read into memory.
            if len > 256 << 20 {
                report.files_skipped += 1;
                continue;
            }
            if f.read_exact(&mut head).is_err() {
                report.files_skipped += 1;
                continue;
            }
            let tag = format!("{name}:{len}:{}", hex::encode(head));
            if known.contains(&tag) {
                report.files_known += 1;
                seen.push(tag);
                continue;
            }
            let mut bytes = head.to_vec();
            match f.read_to_end(&mut bytes).ok().map(|_| decode_file(key, &bytes)) {
                Some(Ok(state)) => {
                    remote.push(state);
                    report.files_merged += 1;
                    seen.push(tag);
                }
                _ => report.files_skipped += 1,
            }
        }
        let (local, pulled, state) = self.sync_merge(&remote, wall_ms, boot)?;
        self.set_setting("sync_seen", &serde_json::to_string(&seen).unwrap_or_default())?;
        report.local_changes = local;
        report.pulled = pulled;
        report.registers = state.regs.len();

        // This device's own files: one with its whole state, then small ones with what changed.
        let base = folder.join(self.sync_file_name()?);
        let mut small: Vec<String> =
            self.setting("sync_small")?.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let pending: Vec<String> = {
            let mut stmt = self.db.prepare("SELECT key FROM sync_reg WHERE out = 1")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            rows.collect::<std::result::Result<Vec<_>, _>>()?
                .into_iter()
                .filter(|k| state.regs.contains_key(k))
                .collect()
        };
        let write = |path: &Path, state: &State| -> Result<u64> {
            use std::io::Write;
            let bytes = encode_file(key, state);
            let tmp = path.with_extension("tmp");
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(&bytes)?;
            f.sync_all()?;
            std::fs::rename(&tmp, path)?;
            Ok(bytes.len() as u64)
        };
        let whole = !base.exists() || small.len() >= 24 || pending.len() * 8 > state.regs.len().max(512);
        if whole && (!pending.is_empty() || !base.exists()) {
            report.wrote_bytes = Some(write(&base, &state)?);
            report.wrote_whole = true;
            for name in small.drain(..) {
                let _ = std::fs::remove_file(folder.join(name));
            }
            self.set_setting("sync_small", "[]")?;
        } else if !pending.is_empty() {
            let mut part = State::default();
            for k in &pending {
                if let Some(r) = state.regs.get(k) {
                    part.regs.insert(k.clone(), r.clone());
                }
            }
            let mut b = [0u8; 16];
            OsRng.fill_bytes(&mut b);
            let name = format!("{}{FILE_END}", hex::encode(b));
            // Its name is noted first, so a crash can't leave a file this device doesn't know.
            small.push(name.clone());
            self.set_setting("sync_small", &serde_json::to_string(&small).unwrap_or_default())?;
            report.wrote_bytes = Some(write(&folder.join(name), &part)?);
        }
        if !pending.is_empty() {
            // Clear only the exact (key, time, dev) written above so a concurrent writer
            // (such as a phone upload) that updated a register while the file was written
            // keeps `out = 1` for the next folder sync.
            let tx = self.write_tx()?;
            {
                let mut stmt = self.db.prepare("UPDATE sync_reg SET out = 0 WHERE key = ?1 AND time = ?2 AND dev = ?3")?;
                for k in &pending {
                    if let Some(r) = state.regs.get(k) {
                        stmt.execute(params![k, r.stamp.time as i64, r.stamp.dev as i64])?;
                    }
                }
            }
            tx.commit()?;
        }
        Ok(report)
    }

    /// Sync if this Profile has a folder and a key set; `None` when it hasn't. For syncing
    /// on opening and closing a Profile: the outcome goes to `sync_last` either way.
    pub fn sync_auto(&self) -> Result<Option<SyncReport>> {
        let set = |k: &str| self.setting(k).ok().flatten().is_some_and(|v| !v.trim().is_empty());
        if !(set("sync_folder") && set("sync_key")) {
            return Ok(None);
        }
        self.sync_now().map(Some)
    }

    /// Settings → Sync now: uses this Profile's `sync_folder` and `sync_key` settings, and
    /// records the outcome in `sync_last` (`ok|time|taken|sent` or `err|time|why`).
    pub fn sync_now(&self) -> Result<SyncReport> {
        let run = || -> std::result::Result<SyncReport, String> {
            let folder = self.setting("sync_folder").map_err(|e| e.to_string())?.filter(|f| !f.trim().is_empty()).ok_or("Choose a folder first")?;
            let key = self
                .setting("sync_key")
                .map_err(|e| e.to_string())?
                .and_then(|k| SyncKey::from_text(&k))
                .ok_or("The key should be 64 letters and digits (0–9, a–f)")?;
            self.sync_with_folder(Path::new(folder.trim()), &key).map_err(|e| e.to_string())
        };
        let out = run();
        let now = now_millis();
        let last = match &out {
            Ok(r) => format!("ok|{now}|{}|{}", r.pulled, r.local_changes),
            Err(e) => format!("err|{now}|{e}"),
        };
        self.set_setting("sync_last", &last)?;
        out.map_err(crate::Error::Sync)
    }
}

/// Which start of the computer this is, and milliseconds since (counting sleep). `None`
/// where it can't be told: the device's clock is then used as it is.
#[cfg(target_os = "linux")]
fn boot_time() -> Option<(u64, u64)> {
    let id = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
    let up = std::fs::read_to_string("/proc/uptime").ok()?;
    let secs: f64 = up.split_whitespace().next()?.parse().ok()?;
    Some((boot_hash(id.trim()), (secs * 1000.0) as u64))
}

/// Windows: `GetTickCount64` counts from the start and through sleep; the start is told apart
/// by the boot counter Windows keeps in the registry (not there if prefetching is off: then
/// `None`). Not compiled or run yet (no Windows target here).
#[cfg(windows)]
fn boot_time() -> Option<(u64, u64)> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetTickCount64() -> u64;
    }
    let out = std::process::Command::new("reg")
        .args(["query", r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management\PrefetchParameters", "/v", "BootId"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let id = text.lines().find(|l| l.contains("BootId"))?.split_whitespace().last()?.to_owned();
    // SAFETY: no arguments, no pointers; always available since Windows Vista.
    Some((boot_hash(&id), unsafe { GetTickCount64() }))
}

/// macOS: `mach_continuous_time` counts from the start and through sleep; the start is told
/// apart by `kern.bootsessionuuid`. Not compiled or run here (no macOS toolchain).
#[cfg(target_os = "macos")]
fn boot_time() -> Option<(u64, u64)> {
    unsafe extern "C" {
        fn mach_continuous_time() -> u64;
        fn mach_timebase_info(info: *mut [u32; 2]) -> i32;
    }
    let out = std::process::Command::new("sysctl").args(["-n", "kern.bootsessionuuid"]).output().ok()?;
    let id = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    if id.is_empty() {
        return None;
    }
    let mut base = [0u32; 2];
    // SAFETY: `base` is the two u32 (numer, denom) the call fills in.
    let ticks = unsafe {
        if mach_timebase_info(&mut base) != 0 || base[1] == 0 {
            return None;
        }
        mach_continuous_time()
    };
    Some((boot_hash(&id), (ticks as u128 * base[0] as u128 / base[1] as u128 / 1_000_000) as u64))
}

#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
fn boot_time() -> Option<(u64, u64)> {
    None
}

#[allow(dead_code)]
fn boot_hash(id: &str) -> u64 {
    let mut h = [0u8; 8];
    h.copy_from_slice(&<sha2::Sha256 as sha2::Digest>::digest(id.as_bytes())[..8]);
    u64::from_le_bytes(h) | 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{MangaDetails, SourceChapter};
    use crate::{DataDir, Profiles};

    #[test]
    fn settings_wait_for_their_sources_after_an_old_unmerge_too() {
        let mut st = State::default();
        st.merge_reg(&merge_source_key("/m", 42, "/a"), &Reg { stamp: Stamp { time: 5, dev: 1 }, value: None });
        assert!(merged_waits_for_its_sources(&merged_key("/m"), &st));
        st.merge_reg(&merge_source_key("/m", 42, "/b"), &Reg { stamp: Stamp { time: 6, dev: 1 }, value: Some(merge_source_value(true, 0, false, None, None)) });
        assert!(!merged_waits_for_its_sources(&merged_key("/m"), &st));
    }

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
        q("SELECT 'e', m.url, e.title, e.author, e.status, e.cover_url FROM manga_edit e JOIN manga m ON m.id = e.manga_id
           WHERE COALESCE(e.title, e.author, e.artist, e.description, e.genre, e.cover_url) IS NOT NULL OR e.status IS NOT NULL ORDER BY 2", &mut out);
        q("SELECT 's', source, name, query, filters_json FROM saved_search ORDER BY 2, 3", &mut out);
        q("SELECT 'f', f.source, f.global, s.name FROM feed f LEFT JOIN saved_search s ON s.id = f.saved_search ORDER BY f.position, f.id", &mut out);
        q("SELECT 'g', m.url, c.name FROM manga_category mc JOIN manga m ON m.id = mc.manga_id JOIN category c ON c.id = mc.category_id ORDER BY 2, 3", &mut out);
        out
    }

    // ---- Merged manga --------------------------------------------------------------------

    /// One Sync of each device in turn, `rounds` times.
    fn sync_all(folder: &Path, key: &SyncKey, devices: &[&Device], rounds: usize) {
        for _ in 0..rounds {
            for d in devices {
                d.store.sync_with_folder(folder, key).unwrap();
            }
        }
    }

    /// A merged manga's Sources as (address, Info Source, updates), in order; and its mode.
    fn merged_picture(store: &ProfileStore) -> (Vec<(String, bool, bool)>, crate::Duplicates, bool) {
        let m = store.find_manga(6969, "/manga/1").unwrap().expect("the merged manga");
        let sources = store.merge_sources(m).unwrap().into_iter().map(|s| (s.url, s.info, s.updates)).collect();
        (sources, store.duplicates(m).unwrap(), store.manga(m).unwrap().unwrap().favorite)
    }

    /// A has manga 1 and 2 (in the Library, 3 chapters each) merged.
    fn merged_on_a() -> (tempfile::TempDir, SyncKey, Device, Device, i64) {
        let (folder, key, a, b) = (tempfile::tempdir().unwrap(), SyncKey::generate(), device(), device());
        let (m1, m2) = (add(&a.store, 1, 3), add(&a.store, 2, 3));
        a.store.set_favorite(m1, true).unwrap();
        a.store.set_favorite(m2, true).unwrap();
        let m = a.store.merge_manga(m1, m2).unwrap().id();
        (folder, key, a, b, m)
    }

    #[test]
    fn a_merged_manga_made_on_one_computer_appears_on_the_other() {
        let (folder, key, a, b, m) = merged_on_a();
        a.store.set_duplicates(m, crate::Duplicates::MostChapters).unwrap();
        let second = a.store.merge_sources(m).unwrap()[1].clone();
        a.store.set_merge_updates(second.ref_id, false).unwrap();
        // Out of the Library and unread, manga 2 isn't synced by itself: its place carries it.
        a.store.set_favorite(second.manga_id.unwrap(), false).unwrap();
        sync_all(folder.path(), &key, &[&a, &b], 1);

        let want = (vec![("/manga/1".to_owned(), true, true), ("/manga/2".to_owned(), false, false)], crate::Duplicates::MostChapters, true);
        assert_eq!(merged_picture(&b.store), want);
        assert_eq!(merged_picture(&a.store), want);
        let mb = b.store.find_manga(6969, "/manga/1").unwrap().unwrap();
        let s = b.store.merge_sources(mb).unwrap();
        assert_eq!((s[1].title.as_str(), s[1].in_library), ("Manga 2", false));
        assert_eq!(b.store.manga(mb).unwrap().unwrap().title, "Manga 1");
        assert_eq!(b.store.library().unwrap().iter().map(|e| e.id).collect::<Vec<_>>(), [mb]);
        // Settled: nothing more to say on either side.
        for d in [&a, &b, &a] {
            assert_eq!(d.store.sync_with_folder(folder.path(), &key).unwrap().local_changes, 0);
        }
    }

    #[test]
    fn changes_to_a_merged_manga_carry_over() {
        let (folder, key, a, b, m) = merged_on_a();
        let m3 = add(&a.store, 3, 3);
        a.store.merge_manga(m, m3).unwrap();
        sync_all(folder.path(), &key, &[&a, &b], 1);
        // On B: the third goes up one and becomes the Info Source; every copy is shown.
        let mb = b.store.find_manga(6969, "/manga/1").unwrap().unwrap();
        let third = b.store.merge_sources(mb).unwrap()[2].ref_id;
        b.store.move_merge_source(third, true).unwrap();
        b.store.set_merge_info(third).unwrap();
        b.store.set_duplicates(mb, crate::Duplicates::All).unwrap();
        sync_all(folder.path(), &key, &[&b, &a], 1);
        let want = (
            vec![("/manga/1".to_owned(), false, true), ("/manga/3".to_owned(), true, true), ("/manga/2".to_owned(), false, true)],
            crate::Duplicates::All,
            true,
        );
        assert_eq!(merged_picture(&a.store), want);
        assert_eq!(a.store.manga(m).unwrap().unwrap().title, "Manga 3", "the Info Source's title shows");
        // On A: the first Source is removed.
        let first = a.store.merge_sources(m).unwrap()[0].ref_id;
        assert!(a.store.remove_merge_source(first).unwrap());
        sync_all(folder.path(), &key, &[&a, &b], 1);
        assert_eq!(merged_picture(&b.store).0, [("/manga/3".to_owned(), true, true), ("/manga/2".to_owned(), false, true)]);
        assert_eq!(merged_picture(&a.store), merged_picture(&b.store));
    }

    #[test]
    fn two_computers_adding_different_sources_both_keep_them() {
        let (folder, key, a, b, m) = merged_on_a();
        sync_all(folder.path(), &key, &[&a, &b], 1);
        let mb = b.store.find_manga(6969, "/manga/1").unwrap().unwrap();
        // Before they sync again, each adds a Source.
        a.store.merge_manga(m, add(&a.store, 3, 1)).unwrap();
        b.store.merge_manga(mb, add(&b.store, 4, 1)).unwrap();
        // (Each puts the other's Source after its own, then says where its own ended up:
        // three rounds for that to go round.)
        sync_all(folder.path(), &key, &[&a, &b], 3);
        let urls = |d: &Device| merged_picture(&d.store).0.into_iter().map(|s| s.0).collect::<Vec<_>>();
        assert_eq!(urls(&a), ["/manga/1", "/manga/2", "/manga/3", "/manga/4"]);
        assert_eq!(merged_picture(&a.store), merged_picture(&b.store));
        // And it stays put: no back-and-forth.
        for d in [&a, &b, &a, &b] {
            assert_eq!(d.store.sync_with_folder(folder.path(), &key).unwrap().local_changes, 0);
        }
    }

    #[test]
    fn unmerge_carries_over() {
        let (folder, key, a, b, m) = merged_on_a();
        sync_all(folder.path(), &key, &[&a, &b], 1);
        a.store.unmerge(m).unwrap();
        sync_all(folder.path(), &key, &[&a, &b], 1);
        assert_eq!(merged_picture(&b.store), (vec![], crate::Duplicates::All, false));
        let shown: Vec<String> = b.store.library().unwrap().into_iter().map(|e| e.url).collect();
        assert_eq!(shown.len(), 2, "both manga show again: {shown:?}");
        // Merged again on B: it comes back on A, with only the Sources it has now.
        let (b1, b2) = (b.store.find_manga(42, "/manga/1").unwrap().unwrap(), b.store.find_manga(42, "/manga/2").unwrap().unwrap());
        b.store.merge_manga(b2, b1).unwrap();
        sync_all(folder.path(), &key, &[&b, &a], 1);
        let ma = a.store.find_manga(6969, "/manga/2").unwrap().expect("the new merged manga");
        assert_eq!(a.store.merge_sources(ma).unwrap().iter().map(|s| s.url.as_str()).collect::<Vec<_>>(), ["/manga/2", "/manga/1"]);
        assert!(a.store.merge_sources(m).unwrap().is_empty());
    }

    // ---- found by review ------------------------------------------------------------------

    #[test]
    fn a_computer_updated_from_a_build_without_merges_makes_them_instead_of_removing_them() {
        let (folder, key, a, b, _m) = merged_on_a();
        sync_all(folder.path(), &key, &[&a, &b], 1);
        // As an older build leaves B: the registers kept, nothing made from them.
        b.store.db.execute("DELETE FROM manga WHERE source = 6969", []).unwrap();
        b.store.db.execute("DELETE FROM setting WHERE key = 'sync_merges'", []).unwrap();
        let r = b.store.sync_with_folder(folder.path(), &key).unwrap();
        assert_eq!(r.local_changes, 0, "{r:?}");
        sync_all(folder.path(), &key, &[&a, &b], 1);
        let want = (vec![("/manga/1".to_owned(), true, true), ("/manga/2".to_owned(), false, true)], crate::Duplicates::ByPriority, true);
        assert_eq!((merged_picture(&a.store), merged_picture(&b.store)), (want.clone(), want));
    }

    #[test]
    fn a_change_elsewhere_leaves_the_order_alone() {
        let (folder, key, a, b) = (tempfile::tempdir().unwrap(), SyncKey::generate(), device(), device());
        let (m1, m2) = (add(&a.store, 1, 3), add(&a.store, 2, 3));
        // Manga 2 first, then 1.
        let m = a.store.merge_manga(m2, m1).unwrap().id();
        sync_all(folder.path(), &key, &[&a, &b], 1);
        let mb = b.store.find_manga(6969, "/manga/2").unwrap().unwrap();
        b.store.set_duplicates(mb, crate::Duplicates::All).unwrap();
        sync_all(folder.path(), &key, &[&b, &a, &b], 1);
        for (store, id) in [(&a.store, m), (&b.store, mb)] {
            assert_eq!(store.merge_sources(id).unwrap().iter().map(|s| s.url.as_str()).collect::<Vec<_>>(), ["/manga/2", "/manga/1"]);
            assert_eq!(store.duplicates(id).unwrap(), crate::Duplicates::All);
        }
    }

    #[test]
    fn a_removed_source_stays_removed_after_both_added_one() {
        let (folder, key, a, b, m) = merged_on_a();
        sync_all(folder.path(), &key, &[&a, &b], 1);
        let mb = b.store.find_manga(6969, "/manga/1").unwrap().unwrap();
        a.store.merge_manga(m, add(&a.store, 3, 1)).unwrap();
        b.store.merge_manga(mb, add(&b.store, 4, 1)).unwrap();
        sync_all(folder.path(), &key, &[&a, &b, &a], 1);
        let fourth = a.store.merge_sources(m).unwrap().into_iter().find(|s| s.url == "/manga/4").unwrap().ref_id;
        assert!(a.store.remove_merge_source(fourth).unwrap());
        sync_all(folder.path(), &key, &[&a, &b, &a, &b], 1);
        let urls = |d: &Device| merged_picture(&d.store).0.into_iter().map(|s| s.0).collect::<Vec<_>>();
        assert_eq!((urls(&a), urls(&b)), (vec!["/manga/1".to_owned(), "/manga/2".into(), "/manga/3".into()], vec!["/manga/1".to_owned(), "/manga/2".into(), "/manga/3".into()]));
    }

    #[test]
    fn a_merged_mangas_settings_that_arrive_before_its_sources_wait_for_them() {
        let (_folder, _key, a, b, m) = merged_on_a();
        a.store.set_duplicates(m, crate::Duplicates::MostChapters).unwrap();
        let (_, whole) = a.store.sync_capture(1_000).unwrap();
        // Only the small file with the mode has been copied to the folder so far.
        let mut early = State::default();
        let key = merged_key("/manga/1");
        early.regs.insert(key.clone(), whole.regs[&key].clone());
        b.store.sync_merge(&[early], 2_000, None).unwrap();
        let (changes, held) = b.store.sync_capture(3_000).unwrap();
        assert_eq!(changes, 0, "nothing to say about a merged manga that isn't here yet");
        assert_eq!(held.regs[&key].value, whole.regs[&key].value);
        // The rest arrives.
        b.store.sync_merge(&[whole], 4_000, None).unwrap();
        assert_eq!(merged_picture(&b.store).1, crate::Duplicates::MostChapters);
        assert_eq!(merged_picture(&b.store).0.len(), 2);
    }

    #[test]
    fn a_merged_manga_whose_last_sources_were_removed_on_two_computers_leaves_the_library() {
        let (folder, key, a, b, m) = merged_on_a();
        sync_all(folder.path(), &key, &[&a, &b], 1);
        let mb = b.store.find_manga(6969, "/manga/1").unwrap().unwrap();
        // Each removes the Source the other keeps.
        assert!(a.store.remove_merge_source(a.store.merge_sources(m).unwrap()[0].ref_id).unwrap());
        assert!(b.store.remove_merge_source(b.store.merge_sources(mb).unwrap()[1].ref_id).unwrap());
        sync_all(folder.path(), &key, &[&a, &b], 3);
        for d in [&a, &b] {
            assert_eq!(merged_picture(&d.store).0, []);
            assert!(!merged_picture(&d.store).2, "not left in the Library with no chapters");
            assert_eq!(d.store.library().unwrap().len(), 2);
        }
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

        a.store.db.execute("INSERT INTO manga_edit (manga_id, title, status) VALUES (?1, 'My own title', 2)", [m]).unwrap();
        a.store.db.execute("INSERT INTO saved_search (source, name, query, filters_json) VALUES (42, 'Romance', 'love', '[]')", []).unwrap();
        let r = a.store.sync_with_folder(folder.path(), &key).unwrap();
        assert!(r.local_changes >= 5 && r.wrote_whole, "{r:?}");
        // B has never seen this manga: it gets the manga, the chapters touched, the category.
        let r = b.store.sync_with_folder(folder.path(), &key).unwrap();
        assert_eq!((r.files_merged, r.local_changes), (1, 0), "{r:?}");
        assert_eq!(picture(&a.store), picture(&b.store));
        let mb = b.store.find_manga(42, "/manga/1").unwrap().unwrap();
        let chb = b.store.chapters(mb).unwrap();
        let reached = chb.iter().find(|c| c.url == "/manga/1/ch/1").unwrap();
        assert_eq!((reached.last_page_read, reached.read, reached.name.as_str()), (7, false, "Chapter 1"));

        assert_eq!(b.store.manga(mb).unwrap().unwrap().title, "My own title", "Edit info carried over");
        b.store.db.execute("DELETE FROM manga_edit", []).unwrap();
        b.store.db.execute("DELETE FROM saved_search", []).unwrap();
        // B reads on, unbookmarks nothing, removes the category; A marks chapter 0 unread.
        b.store.record_progress(reached.id, 12, false, 5_000).unwrap();
        let r = b.store.sync_with_folder(folder.path(), &key).unwrap();
        assert!(r.local_changes == 3 && !r.wrote_whole && r.wrote_bytes == Some(4096 + 40), "a few changes are one small file: {r:?}");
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

        assert_eq!(a.store.manga(m).unwrap().unwrap().title, "Manga 1", "the edit's removal carried over");
        // Nothing changed: a sync reads, writes nothing, changes nothing.
        a.store.sync_with_folder(folder.path(), &key).unwrap();
        let quiet = a.store.sync_with_folder(folder.path(), &key).unwrap();
        assert_eq!((quiet.local_changes, quiet.pulled, quiet.wrote_bytes, quiet.files_merged), (0, 0, None, 0));

        // Removing from the Library carries over too, and the other key sees nothing.
        a.store.set_favorite(m, false).unwrap();
        a.store.sync_with_folder(folder.path(), &key).unwrap();
        b.store.sync_with_folder(folder.path(), &key).unwrap();
        assert!(b.store.library().unwrap().iter().all(|e| !e.favorite));
        let c = device();
        let r = c.store.sync_with_folder(folder.path(), &SyncKey::generate()).unwrap();
        assert_eq!((r.files_merged, r.pulled), (0, 0));
        assert!(r.files_skipped >= 2, "{r:?}");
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

    /// The setup mistake: each computer pressed New key, then one took the other's key.
    #[test]
    fn a_changed_key_is_used_for_everything_from_the_next_sync() {
        let folder = tempfile::tempdir().unwrap();
        let (k1, k2) = (SyncKey::generate(), SyncKey::generate());
        let (a, b) = (device(), device());
        let m = add(&a.store, 1, 3);
        a.store.set_favorite(m, true).unwrap();
        a.store.sync_with_folder(folder.path(), &k1).unwrap();
        let r = a.store.sync_with_folder(folder.path(), &k2).unwrap();
        assert!(r.wrote_whole, "everything again under the new key: {r:?}");
        b.store.sync_with_folder(folder.path(), &k2).unwrap();
        assert!(!picture(&b.store).is_empty(), "B got A's Library");
        assert_eq!(picture(&a.store), picture(&b.store));
        let names: Vec<_> = std::fs::read_dir(folder.path()).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(names.len(), 2, "A's files under the old key are gone: {names:?}");
    }

    /// Both computers start with the same Library (say, the same phone Backup restored on
    /// each). What one changed after syncing is not undone by the other's first sync, and what
    /// only the other has still arrives.
    #[test]
    fn a_computers_first_sync_does_not_undo_changes_made_elsewhere() {
        let folder = tempfile::tempdir().unwrap();
        let key = SyncKey::generate();
        let (a, b) = (device(), device());
        for d in [&a, &b] {
            let m = add(&d.store, 1, 3);
            d.store.set_favorite(m, true).unwrap();
            let reading = d.store.create_category("Reading").unwrap();
            d.store.create_category("Later").unwrap();
            d.store.set_manga_categories(m, &[reading]).unwrap();
            let ch = d.store.chapters(m).unwrap();
            d.store.set_chapters_read(&[ch[2].id], true).unwrap();
        }
        b.store.create_category("Only on B").unwrap();
        a.store.sync_with_folder(folder.path(), &key).unwrap();
        let m = a.store.find_manga(42, "/manga/1").unwrap().unwrap();
        let later = a.store.categories().unwrap().into_iter().find(|c| c.name == "Later").unwrap().id;
        a.store.delete_category(later).unwrap();
        a.store.set_manga_categories(m, &[]).unwrap();
        let ch = a.store.chapters(m).unwrap();
        a.store.set_chapters_read(&[ch[2].id], false).unwrap();
        a.store.sync_with_folder(folder.path(), &key).unwrap();
        b.store.sync_with_folder(folder.path(), &key).unwrap();
        a.store.sync_with_folder(folder.path(), &key).unwrap();
        assert_eq!(picture(&a.store), picture(&b.store));
        let mut names: Vec<_> = a.store.categories().unwrap().into_iter().map(|c| c.name).collect();
        names.sort();
        assert_eq!(names, ["Only on B", "Reading"], "Later stays deleted; B's own category arrived");
        assert!(!a.store.chapters(m).unwrap()[2].read, "chapter 2 stays unread");
        assert!(picture(&a.store).iter().all(|l| !l.starts_with("\"g\"")), "the manga stays out of Reading");
    }

    /// "source" or "source:saved search", every feed in order; "(local)" marks a non-global one.
    fn feed_list(s: &ProfileStore) -> Vec<String> {
        s.all_feeds().unwrap().into_iter().map(|f| {
            let mut t = match &f.saved {
                Some(x) => format!("{}:{}", f.source, x.name),
                None => f.source.to_string(),
            };
            if !f.global {
                t.push_str("(local)");
            }
            t
        }).collect()
    }

    #[test]
    fn feeds_carry_over_with_their_order() {
        let folder = tempfile::tempdir().unwrap();
        let key = SyncKey::generate();
        let (a, b) = (device(), device());
        let romance = a.store.save_search(42, "Romance", "love", "[]").unwrap();
        let latest = a.store.add_feed(42, None, true).unwrap().unwrap();
        a.store.add_feed(42, Some(romance), true).unwrap();
        a.store.add_feed(7, None, false).unwrap();
        a.store.move_feed(latest, false).unwrap();
        a.store.sync_with_folder(folder.path(), &key).unwrap();
        // B has neither the Feeds nor the saved search one of them shows: both arrive at once.
        b.store.sync_with_folder(folder.path(), &key).unwrap();
        assert_eq!(feed_list(&b.store), ["42:Romance", "42", "7(local)"]);
        assert_eq!(b.store.feeds().unwrap()[0].saved.as_ref().unwrap().query, "love");
        let r = b.store.sync_with_folder(folder.path(), &key).unwrap();
        assert_eq!(r.local_changes, 0, "taking A's Feeds isn't a change made here");

        // B puts Latest first again and adds one; A takes the order.
        let b_latest = b.store.feeds().unwrap()[1].id;
        b.store.move_feed(b_latest, true).unwrap();
        b.store.add_feed(9, None, true).unwrap();
        b.store.sync_with_folder(folder.path(), &key).unwrap();
        a.store.sync_with_folder(folder.path(), &key).unwrap();
        assert_eq!(feed_list(&a.store), ["42", "42:Romance", "7(local)", "9"]);
        assert_eq!(picture(&a.store), picture(&b.store));
    }

    #[test]
    fn removing_a_feed_carries_over() {
        let folder = tempfile::tempdir().unwrap();
        let key = SyncKey::generate();
        let (a, b) = (device(), device());
        let romance = a.store.save_search(42, "Romance", "love", "[]").unwrap();
        let latest = a.store.add_feed(42, None, true).unwrap().unwrap();
        a.store.add_feed(42, Some(romance), true).unwrap();
        a.store.add_feed(9, None, true).unwrap();
        a.store.sync_with_folder(folder.path(), &key).unwrap();
        b.store.sync_with_folder(folder.path(), &key).unwrap();
        a.store.remove_feed(latest).unwrap();
        // B deletes the saved search, which takes its Feed along.
        let b_romance = b.store.saved_searches(42).unwrap()[0].id;
        b.store.delete_saved_search(b_romance).unwrap();
        for _ in 0..2 {
            a.store.sync_with_folder(folder.path(), &key).unwrap();
            b.store.sync_with_folder(folder.path(), &key).unwrap();
        }
        assert_eq!(feed_list(&a.store), ["9"]);
        assert_eq!(feed_list(&b.store), ["9"]);
        assert!(a.store.saved_searches(42).unwrap().is_empty());
        let r = a.store.sync_with_folder(folder.path(), &key).unwrap();
        assert_eq!(r.local_changes, 0, "nothing bounces back");
    }

    #[test]
    fn a_renamed_saved_search_keeps_its_feed_on_the_other_computer() {
        let folder = tempfile::tempdir().unwrap();
        let key = SyncKey::generate();
        let (a, b) = (device(), device());
        let romance = a.store.save_search(42, "Romance", "love", "[]").unwrap();
        a.store.add_feed(42, Some(romance), true).unwrap();
        a.store.sync_with_folder(folder.path(), &key).unwrap();
        b.store.sync_with_folder(folder.path(), &key).unwrap();
        a.store.rename_saved_search(romance, "Love stories").unwrap();
        a.store.sync_with_folder(folder.path(), &key).unwrap();
        b.store.sync_with_folder(folder.path(), &key).unwrap();
        assert_eq!(feed_list(&b.store), ["42:Love stories"]);
        let r = b.store.sync_with_folder(folder.path(), &key).unwrap();
        assert_eq!(r.local_changes, 0);
    }

    #[test]
    fn a_feed_that_arrives_before_its_saved_search_waits_for_it() {
        let folder = tempfile::tempdir().unwrap();
        let key = SyncKey::generate();
        let (a, b) = (device(), device());
        let romance = a.store.save_search(42, "Romance", "love", "[]").unwrap();
        a.store.sync_with_folder(folder.path(), &key).unwrap();
        a.store.add_feed(42, Some(romance), true).unwrap();
        a.store.sync_with_folder(folder.path(), &key).unwrap();
        let whole = folder.path().join(a.store.sync_file_name().unwrap());
        let bytes = std::fs::read(&whole).unwrap();
        std::fs::write(&whole, &bytes[..bytes.len() / 2]).unwrap(); // still being copied
        b.store.sync_with_folder(folder.path(), &key).unwrap();
        std::fs::write(&whole, &bytes).unwrap(); // now complete
        let r = b.store.sync_with_folder(folder.path(), &key).unwrap();
        assert_eq!(r.local_changes, 0, "a Feed that couldn't be shown yet isn't a Feed removed here");
        assert_eq!(feed_list(&b.store), ["42:Romance"], "shown once its saved search is here");
        a.store.sync_with_folder(folder.path(), &key).unwrap();
        assert_eq!(feed_list(&a.store), ["42:Romance"], "A never removed its Feed");
    }

    /// A build from before Feeds kept the Feed registers it was sent without showing them.
    #[test]
    fn feeds_held_since_a_build_without_them_show_up_after_the_upgrade() {
        let folder = tempfile::tempdir().unwrap();
        let key = SyncKey::generate();
        let (a, b) = (device(), device());
        let romance = a.store.save_search(42, "Romance", "love", "[]").unwrap();
        a.store.add_feed(42, None, true).unwrap();
        a.store.add_feed(42, Some(romance), true).unwrap();
        a.store.sync_with_folder(folder.path(), &key).unwrap();
        b.store.sync_with_folder(folder.path(), &key).unwrap();
        // As the old build left it: the registers, no Feeds.
        b.store.db.execute("DELETE FROM feed", []).unwrap();
        b.store.db.execute("DELETE FROM setting WHERE key = 'sync_feeds'", []).unwrap();
        let r = b.store.sync_with_folder(folder.path(), &key).unwrap();
        assert_eq!(r.local_changes, 0, "{r:?}");
        assert_eq!(feed_list(&b.store), ["42", "42:Romance"]);
        a.store.sync_with_folder(folder.path(), &key).unwrap();
        assert_eq!(feed_list(&a.store), ["42", "42:Romance"]);
    }

    /// SQLite matches names without regard to case only for A–Z, so the key must too.
    #[test]
    fn deleting_a_saved_search_with_a_non_english_name_sticks() {
        let folder = tempfile::tempdir().unwrap();
        let key = SyncKey::generate();
        let (a, b) = (device(), device());
        a.store.save_search(42, "Романтика", "love", "[]").unwrap();
        a.store.save_search(42, "Éxito", "", "[]").unwrap();
        a.store.sync_with_folder(folder.path(), &key).unwrap();
        b.store.sync_with_folder(folder.path(), &key).unwrap();
        assert_eq!(b.store.saved_searches(42).unwrap().len(), 2);
        for s in b.store.saved_searches(42).unwrap() {
            b.store.delete_saved_search(s.id).unwrap();
        }
        for _ in 0..2 {
            b.store.sync_with_folder(folder.path(), &key).unwrap();
            a.store.sync_with_folder(folder.path(), &key).unwrap();
        }
        assert!(a.store.saved_searches(42).unwrap().is_empty(), "the deletion carried over");
        assert!(b.store.saved_searches(42).unwrap().is_empty(), "and didn't come back");
    }

    /// A drive that isn't mounted, or a folder half typed: say so, don't make a folder.
    #[test]
    fn a_folder_that_is_not_there_is_an_error() {
        let root = tempfile::tempdir().unwrap();
        let a = device();
        let missing = root.path().join("nas").join("inkreel");
        assert!(a.store.sync_with_folder(&missing, &SyncKey::generate()).is_err());
        assert!(!root.path().join("nas").exists(), "no folder made");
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
                match rnd(14) {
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
                    9 => {
                        if rnd(3) == 0 {
                            s.db.execute("DELETE FROM manga_edit WHERE manga_id = ?1", [m]).unwrap();
                        } else {
                            s.db.execute("INSERT OR REPLACE INTO manga_edit (manga_id, title) VALUES (?1, ?2)", params![m, format!("Title {}", rnd(9))]).unwrap();
                        }
                    }
                    10 => {
                        if rnd(3) == 0 {
                            s.db.execute("DELETE FROM saved_search", []).unwrap();
                        } else {
                            s.db.execute("INSERT OR REPLACE INTO saved_search (source, name, query) VALUES (42, 'Mine', ?1)", [format!("q{}", rnd(9))]).unwrap();
                        }
                    }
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
