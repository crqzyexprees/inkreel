//! The bridge to a phone running Komikku: what to do with one chapter when Komikku's sync file
//! (`backup.proto`, not encrypted) and this Profile disagree.
//!
//! Komikku's own rule (`SyncService.mergeChapters`): each chapter has a `version` counter that
//! goes up by one per change; when merging, the phone takes the file's copy only if the file's
//! `version` is higher, and keeps its own on a tie. Inkreel can't change that rule, but it can
//! choose what it writes: when Inkreel's copy is the newer one it writes `version` one above
//! the phone's, so the phone takes it; when the phone's is newer Inkreel takes the phone's.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde_json::Value;

use super::store::{
    MangaRide, SEP, category_key, category_value, chapter_key, chapter_value, cmp_of, manga_key, manga_value, member_key, member_value, parts,
};
use super::{Reg, Stamp, State};

/// Komikku's file read as sync registers: what the phone changed since `base`, its last file
/// (all of it when there's none), and this Profile hasn't got. Stamps are the phone's own
/// times in the shared time (phone ms + `offset`; no time becomes 1, old news; nothing later
/// than `now`, so a phone clock running ahead can't drag the shared clock along).
///
/// Komikku's restore of a merged file stamps every chapter it touches with the phone's time
/// and keeps a bookmark either side has, but only a change made on the phone raises a
/// chapter's `version` (and the history's last read); its library time is set to the synced
/// one. So a chapter is news when its version or its last read went up since `base`, a manga's
/// Library state when its `favoriteModifiedAt` (seconds) did, a membership when it wasn't in
/// `base`; what this Profile never noted is news either way. `held` is this Profile's last
/// noted state: a category it already has keeps its value (Komikku's order isn't our sort).
pub fn phone_state(file: &tachibk::Backup, base: Option<&tachibk::Backup>, held: &State, offset: i64, now: u64) -> State {
    let at = |phone_ms: i64| -> Stamp {
        let time = if phone_ms <= 0 { 1 } else { (phone_ms as i128 + offset as i128).clamp(1, now.max(1) as i128) as u64 };
        Stamp { time, dev: KOMIKKU_DEV }
    };
    let now_stamp = Stamp { time: now, dev: KOMIKKU_DEV };
    let names = |b: &tachibk::Backup| -> HashMap<i64, String> {
        b.categories.iter().filter_map(|c| Some((c.order, c.name.clone()?))).collect()
    };
    let member_names = |m: &tachibk::BackupManga, names: &HashMap<i64, String>| -> BTreeSet<String> {
        m.categories.iter().filter_map(|o| names.get(o).cloned()).collect()
    };
    let last_read = |m: &tachibk::BackupManga, url: &str| -> i64 {
        m.history.iter().filter(|h| h.url.as_deref() == Some(url)).filter_map(|h| h.last_read).max().unwrap_or(0)
    };
    let mut st = State::default();
    // `unchanged`: the phone has it as it was in its last file, from an earlier merge.
    let mut put = |key: String, stamp: Stamp, value: Option<Vec<u8>>, unchanged: bool| {
        let h = held.regs.get(&key);
        if h.is_some_and(|h| h.value == value) || (unchanged && h.is_some()) {
            return;
        }
        st.merge_reg(&key, &Reg { stamp, value });
    };

    let file_names = names(file);
    let base_names = base.map(names).unwrap_or_default();
    let base_manga: HashMap<(i64, &str), &tachibk::BackupManga> =
        base.iter().flat_map(|b| &b.manga).filter_map(|m| Some(((m.source_id(), m.url.as_deref()?), m))).collect();
    for m in &file.manga {
        let (source, Some(url)) = (m.source_id(), m.url.as_deref()) else { continue };
        let was = base_manga.get(&(source, url)).copied();
        let fav_s = m.favorite_modified_at.unwrap_or(0);
        let fav_at = at(fav_s.saturating_mul(1000));
        let fav_changed = was.is_none_or(|b| fav_s > b.favorite_modified_at.unwrap_or(0));
        let ride = MangaRide {
            title: m.title.clone(),
            artist: m.artist.clone(),
            author: m.author.clone(),
            description: m.description.clone(),
            genre: serde_json::to_string(&m.genre).unwrap_or_else(|_| "[]".into()),
            status: m.status as i64,
            thumbnail_url: m.thumbnail_url.clone(),
            date_added: m.date_added,
        };
        put(manga_key(source, url), fav_at, Some(manga_value(m.is_favorite(), &ride)), !fav_changed);
        for c in &m.chapters {
            let Some(curl) = c.url.as_deref() else { continue };
            let h = m.history.iter().find(|h| h.url.as_deref() == Some(curl));
            let (last, dur) = h.map_or((0, 0), |h| (h.last_read.unwrap_or(0), h.read_duration));
            let v = chapter_value(
                [c.read as i64, c.bookmark as i64, c.last_page_read, last, dur],
                c.name.as_deref().unwrap_or(curl),
                c.scanlator.as_deref(),
                c.chapter_number as f64,
                c.date_upload,
                c.source_order,
            );
            let unchanged = was.is_some_and(|b| {
                b.chapters.iter().any(|bc| bc.url.as_deref() == Some(curl) && bc.version >= c.version) && last_read(b, curl) >= last
            });
            put(chapter_key(source, url, curl), at((c.last_modified_at.saturating_mul(1000)).max(last)), Some(v), unchanged);
        }
        let had = was.map(|b| member_names(b, &base_names)).unwrap_or_default();
        let has = member_names(m, &file_names);
        for name in &has {
            put(member_key(source, url, name), fav_at, Some(member_value()), had.contains(name));
        }
        // Taken out of a category on the phone since its last file.
        for name in had.difference(&has) {
            put(member_key(source, url, name), if fav_changed { fav_at } else { now_stamp }, None, false);
        }
    }
    let base_has = |name: &str| base_names.values().any(|n| n == name);
    for c in &file.categories {
        let Some(name) = c.name.as_deref() else { continue };
        let key = category_key(name);
        let ours = held.regs.get(&key).and_then(|r| r.value.clone());
        let v = ours.unwrap_or_else(|| category_value(c.order, c.flags, c.hidden));
        put(key, at(c.last_modified_at.saturating_mul(1000)), Some(v), base_has(name));
    }
    // A category gone from the phone since its last file.
    for name in base_names.values() {
        if !file_names.values().any(|n| n == name) {
            put(category_key(name), now_stamp, None, false);
        }
    }
    st
}

/// The registers under `prefix`, with the rest of each key.
fn under<'a>(st: &'a State, prefix: String) -> impl Iterator<Item = (&'a str, &'a Reg)> + 'a {
    st.regs.range(prefix.clone()..).map_while(move |(k, r)| Some((k.strip_prefix(prefix.as_str())?, r)))
}

fn num(v: &Value, i: usize) -> i64 {
    v.get(i).and_then(Value::as_i64).unwrap_or(0)
}

/// A chapter only this Profile has, for Komikku's file (`at`: the phone's ms).
fn chapter_from(url: &str, cmp: &Value, ride: &Value, at: i64) -> tachibk::BackupChapter {
    tachibk::BackupChapter {
        url: Some(url.to_owned()),
        name: Some(ride.get(0).and_then(Value::as_str).unwrap_or(url).to_owned()),
        scanlator: ride.get(1).and_then(Value::as_str).map(str::to_owned),
        read: num(cmp, 0) != 0,
        bookmark: num(cmp, 1) != 0,
        last_page_read: num(cmp, 2),
        chapter_number: ride.get(2).and_then(Value::as_f64).unwrap_or(0.0) as f32,
        date_upload: num(ride, 3),
        source_order: num(ride, 4),
        date_fetch: at,
        last_modified_at: at / 1000,
        version: 1,
        ..Default::default()
    }
}

fn history_entry(url: &str, last: i64, dur: i64) -> tachibk::BackupHistory {
    tachibk::BackupHistory { url: Some(url.to_owned()), last_read: Some(last), read_duration: dur }
}

/// What `file` must be told so that Komikku's merge ends at `merged` (this Profile's state once
/// it has taken the phone's changes), as edits to the phone's own file. Only what differs is
/// edited, with Komikku's `version` and `favoriteModifiedAt` set so its merge takes it. A
/// category removed here isn't sent: Komikku's sync never removes one.
pub fn file_edits(file: &tachibk::Backup, merged: &State, offset: i64) -> tachibk::raw::FileEdits {
    use tachibk::raw::{ChapterPatch, FileEdits, MangaPatch};
    let phone_ms = |t: u64| (t as i128 - offset as i128).clamp(0, i64::MAX as i128) as i64;
    let mut e = FileEdits::default();

    // Category orders: the file's, then the categories only this Profile has, after the largest.
    let mut orders: HashMap<String, i64> = file.categories.iter().filter_map(|c| Some((c.name.clone()?, c.order))).collect();
    let mut next = file.categories.iter().map(|c| c.order).max().map_or(1, |o| o + 1);
    for (name, reg) in under(merged, category_key("")) {
        let Some(cmp) = reg.value.as_deref().and_then(cmp_of) else { continue };
        if orders.contains_key(name) {
            continue;
        }
        e.add_categories.push(tachibk::BackupCategory { name: Some(name.to_owned()), order: next, flags: num(&cmp, 1), hidden: num(&cmp, 2) != 0, ..Default::default() });
        orders.insert(name.to_owned(), next);
        next += 1;
    }
    let file_names: HashMap<i64, &str> = file.categories.iter().filter_map(|c| Some((c.order, c.name.as_deref()?))).collect();
    // A manga's categories here (those Komikku can be told of), and the newest stamp among them.
    let members = |source: i64, url: &str| -> (BTreeSet<String>, u64) {
        let mut names = BTreeSet::new();
        let mut newest = 0;
        for (name, r) in under(merged, member_key(source, url, "")) {
            newest = newest.max(r.stamp.time);
            if r.value.is_some() && orders.contains_key(name) {
                names.insert(name.to_owned());
            }
        }
        (names, newest)
    };
    let order_of = |names: &BTreeSet<String>| -> Vec<i64> {
        let mut v: Vec<i64> = names.iter().filter_map(|n| orders.get(n).copied()).collect();
        v.sort_unstable();
        v
    };

    let mut in_file = HashSet::new();
    for (mi, m) in file.manga.iter().enumerate() {
        let (source, Some(url)) = (m.source_id(), m.url.as_deref()) else { continue };
        in_file.insert((source, url));
        let mut patch = MangaPatch { manga: mi, ..Default::default() };

        let mut file_chapters = HashSet::new();
        for (ci, c) in m.chapters.iter().enumerate() {
            let Some(curl) = c.url.as_deref() else { continue };
            file_chapters.insert(curl);
            let Some(reg) = merged.regs.get(&chapter_key(source, url, curl)) else { continue };
            let Some(cmp) = reg.value.as_deref().and_then(cmp_of) else { continue };
            let (read, bookmark, page) = (num(&cmp, 0) != 0, num(&cmp, 1) != 0, num(&cmp, 2));
            if (read, bookmark, page) != (c.read, c.bookmark, c.last_page_read) {
                let last_modified_at = phone_ms(reg.stamp.time) / 1000;
                e.chapters.push(ChapterPatch { manga: mi, chapter: ci, read, bookmark, last_page_read: page, last_modified_at, version: c.version + 1 });
            }
        }

        // Chapters only here, and the manga's history as this Profile has it.
        let file_history: BTreeMap<String, (i64, i64)> = m
            .history
            .iter()
            .filter_map(|h| Some((h.url.clone()?, (h.last_read.unwrap_or(0), h.read_duration))))
            .filter(|(_, (l, d))| *l != 0 || *d != 0)
            .collect();
        let mut history = file_history.clone();
        for (curl, reg) in under(merged, chapter_key(source, url, "")) {
            let Some((cmp, ride)) = reg.value.as_deref().and_then(parts) else { continue };
            let (last, dur) = (num(&cmp, 3), num(&cmp, 4));
            if last != 0 || dur != 0 {
                history.insert(curl.to_owned(), (last, dur));
            } else {
                history.remove(curl);
            }
            if !file_chapters.contains(curl) {
                e.add_chapters.push((mi, chapter_from(curl, &cmp, &ride, phone_ms(reg.stamp.time))));
            }
        }
        if history != file_history {
            patch.history = Some(history.iter().map(|(u, &(l, d))| history_entry(u, l, d)).collect());
            patch.version = Some(m.version + 1);
        }

        // Library state: Komikku takes it from the side with the later favoriteModifiedAt.
        let mreg = merged.regs.get(&manga_key(source, url));
        let fav = mreg.and_then(|r| r.value.as_deref()).and_then(parts);
        let favorite = fav.as_ref().map_or(m.is_favorite(), |(c, _)| num(c, 0) != 0);
        let file_members: BTreeSet<String> = m.categories.iter().filter_map(|o| Some(file_names.get(o)?.to_string())).collect();
        let (names, member_at) = members(source, url);
        if favorite != m.is_favorite() || names != file_members {
            // Komikku keeps it in seconds; one past the phone's so its merge takes this.
            let at = phone_ms(mreg.map_or(0, |r| r.stamp.time).max(member_at));
            patch.favorite = Some(favorite);
            patch.favorite_modified_at = Some((at / 1000).max(m.favorite_modified_at.unwrap_or(0) + 1));
            if favorite && !m.is_favorite() {
                patch.date_added = Some(fav.as_ref().map(|(_, r)| num(r, 7)).filter(|&d| d > 0).unwrap_or(at));
            }
            patch.categories = Some(order_of(&names));
        }
        if patch != (MangaPatch { manga: mi, ..Default::default() }) {
            e.manga.push(patch);
        }
    }

    // Library manga only this Profile has.
    for (rest, reg) in under(merged, format!("m{SEP}")) {
        let Some((source, url)) = rest.split_once(SEP).and_then(|(s, u)| Some((s.parse::<i64>().ok()?, u))) else { continue };
        if in_file.contains(&(source, url)) {
            continue;
        }
        let Some((cmp, ride)) = reg.value.as_deref().and_then(parts) else { continue };
        if num(&cmp, 0) == 0 {
            continue;
        }
        let text = |i: usize| ride.get(i).and_then(Value::as_str).map(str::to_owned);
        let (names, member_at) = members(source, url);
        let at = phone_ms(reg.stamp.time.max(member_at));
        let genre = text(4).map(|g| serde_json::from_str::<Vec<String>>(&g).unwrap_or_else(|_| g.split(", ").map(str::to_owned).collect()));
        let mut m = tachibk::BackupManga {
            source: Some(source),
            url: Some(url.to_owned()),
            title: text(0).unwrap_or_default(),
            artist: text(1),
            author: text(2),
            description: text(3),
            genre: genre.unwrap_or_default().into_iter().filter(|g| !g.is_empty()).collect(),
            status: num(&ride, 5) as i32,
            thumbnail_url: text(6),
            date_added: Some(num(&ride, 7)).filter(|&d| d > 0).unwrap_or(at),
            favorite: Some(true),
            favorite_modified_at: Some(at / 1000),
            last_modified_at: at / 1000,
            categories: order_of(&names),
            version: 1,
            ..Default::default()
        };
        for (curl, reg) in under(merged, chapter_key(source, url, "")) {
            let Some((cmp, ride)) = reg.value.as_deref().and_then(parts) else { continue };
            m.chapters.push(chapter_from(curl, &cmp, &ride, phone_ms(reg.stamp.time)));
            if num(&cmp, 3) != 0 || num(&cmp, 4) != 0 {
                m.history.push(history_entry(curl, num(&cmp, 3), num(&cmp, 4)));
            }
        }
        e.add_manga.push(m);
    }
    e
}

/// A chapter's place: what both sides store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub read: bool,
    pub bookmark: bool,
    pub last_page_read: i64,
}

impl Place {
    pub fn of(c: &tachibk::BackupChapter) -> Self {
        Self { read: c.read, bookmark: c.bookmark, last_page_read: c.last_page_read }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bridge {
    /// Both agree: write Komikku's version number back unchanged.
    Same,
    /// The phone's change is newer: take it here, stamped with the phone's time.
    TakeTheirs(Stamp),
    /// Ours is newer: write it with this `version` and `last_modified_at` (seconds) so the
    /// phone takes it.
    WriteOurs { version: i64, last_modified_at: i64 },
}

/// The device id Komikku's changes are stamped with here.
pub const KOMIKKU_DEV: u64 = 0;

/// `ours` with the stamp Inkreel holds for the chapter; `theirs` as found in Komikku's file.
/// Komikku's `last_modified_at` is in seconds by the phone's clock.
pub fn bridge_chapter(ours: Place, our_stamp: Stamp, theirs: &tachibk::BackupChapter) -> Bridge {
    if ours == Place::of(theirs) {
        return Bridge::Same;
    }
    let their_stamp = Stamp { time: (theirs.last_modified_at.max(0) as u64).saturating_mul(1000), dev: KOMIKKU_DEV };
    if their_stamp > our_stamp {
        Bridge::TakeTheirs(their_stamp)
    } else {
        Bridge::WriteOurs { version: theirs.version + 1, last_modified_at: (our_stamp.time / 1000) as i64 }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BridgeReport {
    /// Chapters where the phone's place was newer and was taken here.
    pub taken: usize,
    /// Chapters where this Profile's place was newer and was written into the file.
    pub written: usize,
    pub same: usize,
    /// Manga in the file that this Profile doesn't have (left as they are).
    pub manga_not_here: usize,
}

/// The whole file as stored (gzip or not): what the phone had newer is written into this
/// Profile; what this Profile had newer comes back as the new file for Komikku. Only those
/// chapters' read, bookmark, page, version and last-modified fields are changed
/// (`tachibk::raw::patch_chapters`): every other byte of Komikku's file, including fields this
/// app doesn't know, is kept as it was. Nothing to write back: the same bytes are returned.
pub fn bridge_file(store: &crate::ProfileStore, file: &[u8], wall_ms: u64) -> crate::Result<(BridgeReport, Vec<u8>)> {
    let theirs = tachibk::Backup::decode_bytes(file)?;
    let (report, patches) = bridge_backup(store, &theirs, wall_ms)?;
    let out = tachibk::raw::patch_file(file, &patches).ok_or_else(|| crate::Error::Sync("Komikku's file couldn't be read field by field".into()))?;
    Ok((report, out))
}

/// Decides every chapter both sides have with [`bridge_chapter`]; takes the phone's newer
/// places into this Profile and returns the changes to make in the file.
pub fn bridge_backup(store: &crate::ProfileStore, theirs: &tachibk::Backup, wall_ms: u64) -> crate::Result<(BridgeReport, Vec<tachibk::raw::ChapterPatch>)> {
    use rusqlite::{OptionalExtension, params};
    let (_, state) = store.sync_capture(wall_ms)?;
    // Stamps here are in the shared time; the phone's are by its own clock.
    let offset = store.sync_clock()?.offset;
    let mut report = BridgeReport::default();
    let mut patches = Vec::new();
    for (mi, m) in theirs.manga.iter().enumerate() {
        let (source, Some(murl)) = (m.source_id(), m.url.clone()) else { continue };
        let Some(manga_id) = store.find_manga(source, &murl)? else {
            report.manga_not_here += 1;
            continue;
        };
        for (ci, c) in m.chapters.iter().enumerate() {
            let Some(curl) = c.url.clone() else { continue };
            let row: Option<(bool, bool, i64)> = store
                .db
                .query_row(
                    "SELECT read, bookmark, last_page_read FROM chapter WHERE manga_id = ?1 AND url = ?2",
                    params![manga_id, curl],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;
            let Some((read, bookmark, last_page_read)) = row else { continue };
            let ours = Place { read, bookmark, last_page_read };
            let key = format!("c\u{1f}{source}\u{1f}{murl}\u{1f}{curl}");
            let mut stamp = state.regs.get(&key).map(|r| r.stamp).unwrap_or_default();
            stamp.time = (stamp.time as i128 - offset as i128).max(0) as u64;
            match bridge_chapter(ours, stamp, c) {
                Bridge::Same => report.same += 1,
                Bridge::TakeTheirs(_) => {
                    store.db.execute(
                        "UPDATE chapter SET read = ?1, bookmark = ?2, last_page_read = ?3 WHERE manga_id = ?4 AND url = ?5",
                        params![c.read, c.bookmark, c.last_page_read, manga_id, curl],
                    )?;
                    report.taken += 1;
                }
                Bridge::WriteOurs { version, last_modified_at } => {
                    patches.push(tachibk::raw::ChapterPatch { manga: mi, chapter: ci, read, bookmark, last_page_read, last_modified_at, version });
                    report.written += 1;
                }
            }
        }
    }
    // What was taken from the phone is a change here like any other, and goes on to the
    // other copies of Inkreel at the next sync.
    store.sync_capture(wall_ms)?;
    Ok((report, patches))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tachibk::BackupChapter;

    fn place(page: i64) -> Place {
        Place { read: false, bookmark: false, last_page_read: page }
    }

    /// Komikku's rule, as the phone applies it to the file.
    fn phone_merge(local: &BackupChapter, file: &BackupChapter) -> BackupChapter {
        if local.version >= file.version { local.clone() } else { file.clone() }
    }

    fn written(ours: Place, b: Bridge, theirs: &BackupChapter) -> BackupChapter {
        match b {
            Bridge::WriteOurs { version, last_modified_at } => BackupChapter {
                read: ours.read, bookmark: ours.bookmark, last_page_read: ours.last_page_read, version, last_modified_at, ..theirs.clone()
            },
            _ => theirs.clone(),
        }
    }

    #[test]
    fn one_phone_and_inkreel_end_the_same_with_the_newer_place() {
        // Both changed the chapter once while apart: the tie that two Komikku phones never settle.
        let phone = BackupChapter { last_page_read: 5, version: 1, last_modified_at: 1_000, ..Default::default() };
        // Inkreel read further, later.
        let (ours, stamp) = (place(12), Stamp { time: 2_000_000, dev: 9 });
        let b = bridge_chapter(ours, stamp, &phone);
        assert_eq!(b, Bridge::WriteOurs { version: 2, last_modified_at: 2_000 });
        let phone_after = phone_merge(&phone, &written(ours, b, &phone));
        assert_eq!(Place::of(&phone_after), ours, "the phone takes Inkreel's newer place");
        assert_eq!(bridge_chapter(ours, stamp, &phone_after), Bridge::Same);

        // The other way round: the phone read later.
        let phone = BackupChapter { last_page_read: 20, version: 1, last_modified_at: 3_000, ..Default::default() };
        assert_eq!(bridge_chapter(ours, stamp, &phone), Bridge::TakeTheirs(Stamp { time: 3_000_000, dev: KOMIKKU_DEV }));
    }

    #[test]
    fn two_phones_still_tie_and_inkreel_cannot_see_it() {
        // Two Komikku phones each change the chapter once: both at version 1, different pages.
        let p1 = BackupChapter { last_page_read: 5, version: 1, last_modified_at: 1_000, ..Default::default() };
        let p2 = BackupChapter { last_page_read: 9, version: 1, last_modified_at: 1_500, ..Default::default() };
        assert_eq!(phone_merge(&p1, &p2).last_page_read, 5);
        assert_eq!(phone_merge(&p2, &p1).last_page_read, 9, "each keeps its own, for good");
        // Inkreel sees only the file, i.e. whichever phone uploaded last; it follows that one.
    }
}

#[cfg(test)]
mod phone_state_tests {
    use super::*;
    use crate::sync::store::{category_key, category_value, chapter_key, cmp_of, manga_key, member_key};
    use crate::sync::{Reg, State};
    use tachibk::{Backup, BackupCategory, BackupChapter, BackupManga};

    const OFFSET: i64 = 5;
    const NOW: u64 = 9_000_000_000;

    fn manga(url: Option<&str>, chapters: Vec<BackupChapter>) -> BackupManga {
        BackupManga { source: Some(42), url: url.map(Into::into), title: "M".into(), chapters, ..Default::default() }
    }

    fn chapter(url: &str, page: i64, lmt_s: i64) -> BackupChapter {
        BackupChapter { url: Some(url.into()), last_page_read: page, last_modified_at: lmt_s, ..Default::default() }
    }

    fn category(name: &str, order: i64) -> BackupCategory {
        BackupCategory { name: Some(name.into()), order, ..Default::default() }
    }

    fn state(file: &Backup, base: Option<&Backup>, held: &State) -> State {
        phone_state(file, base, held, OFFSET, NOW)
    }

    #[test]
    fn phone_reading_becomes_chapter_registers() {
        let file = Backup { manga: vec![manga(Some("/m/1"), vec![chapter("/m/1/c/1", 7, 1000)])], ..Default::default() };
        let st = state(&file, None, &State::default());
        let r = &st.regs[&chapter_key(42, "/m/1", "/m/1/c/1")];
        assert_eq!(cmp_of(r.value.as_deref().unwrap()), Some(serde_json::json!([0, 0, 7, 0, 0])));
        assert_eq!((r.stamp.time, r.stamp.dev), (1_000_000 + OFFSET as u64, KOMIKKU_DEV));
    }

    #[test]
    fn history_joins_its_chapter() {
        let mut m = manga(Some("/m/1"), vec![chapter("/m/1/c/1", 7, 1000)]);
        m.history = vec![tachibk::BackupHistory { url: Some("/m/1/c/1".into()), last_read: Some(3_000_000), read_duration: 60_000 }];
        let st = state(&Backup { manga: vec![m], ..Default::default() }, None, &State::default());
        let r = &st.regs[&chapter_key(42, "/m/1", "/m/1/c/1")];
        assert_eq!(cmp_of(r.value.as_deref().unwrap()), Some(serde_json::json!([0, 0, 7, 3_000_000, 60_000])));
        assert_eq!(r.stamp.time, 3_000_000 + OFFSET as u64, "the later of the chapter's change and its reading");
    }

    #[test]
    fn library_state_rides_on_favorite_modified_at() {
        let mut m = manga(Some("/m/1"), vec![]);
        m.favorite = Some(true);
        m.favorite_modified_at = Some(2_000); // seconds, as Komikku keeps it
        let st = state(&Backup { manga: vec![m], ..Default::default() }, None, &State::default());
        let r = &st.regs[&manga_key(42, "/m/1")];
        assert_eq!(cmp_of(r.value.as_deref().unwrap()), Some(serde_json::json!([1])));
        assert_eq!(r.stamp.time, 2_000_000 + OFFSET as u64);
    }

    #[test]
    fn existing_category_keeps_inkreels_value() {
        let mut held = State::default();
        let ours = category_value(4, 0, false);
        held.regs.insert(category_key("Reading"), Reg { stamp: Stamp { time: 10, dev: 9 }, value: Some(ours.clone()) });
        let file = Backup { categories: vec![category("Reading", 1), category("Later", 2)], ..Default::default() };
        let st = state(&file, None, &held);
        assert!(!st.regs.contains_key(&category_key("Reading")), "Komikku's order isn't our sort: nothing to take");
        assert_eq!(st.regs[&category_key("Later")].value.as_deref(), Some(&category_value(2, 0, false)[..]));
    }

    #[test]
    fn category_deleted_on_the_phone_is_a_removal() {
        let base = Backup { categories: vec![category("Later", 1)], ..Default::default() };
        let st = state(&Backup::default(), Some(&base), &State::default());
        let r = &st.regs[&category_key("Later")];
        assert_eq!((r.value.is_none(), r.stamp.time), (true, NOW));
    }

    #[test]
    fn membership_and_its_removal() {
        let mut m = manga(Some("/m/1"), vec![]);
        m.favorite = Some(true);
        m.favorite_modified_at = Some(2_000);
        m.categories = vec![1];
        let file = Backup { manga: vec![m.clone()], categories: vec![category("Reading", 1), category("Later", 2)], ..Default::default() };
        let st = state(&file, None, &State::default());
        let r = &st.regs[&member_key(42, "/m/1", "Reading")];
        assert_eq!((r.value.is_some(), r.stamp.time), (true, 2_000_000 + OFFSET as u64));
        // The phone takes it out of Reading and puts it in Later.
        let mut moved = m;
        moved.categories = vec![2];
        moved.favorite_modified_at = Some(2_500);
        let next = Backup { manga: vec![moved], categories: file.categories.clone(), ..Default::default() };
        let st = state(&next, Some(&file), &State::default());
        let gone = &st.regs[&member_key(42, "/m/1", "Reading")];
        assert_eq!((gone.value.is_none(), gone.stamp.time), (true, 2_500_000 + OFFSET as u64));
        assert!(st.regs[&member_key(42, "/m/1", "Later")].value.is_some());
    }

    #[test]
    fn manga_without_url_is_skipped() {
        let file = Backup { manga: vec![manga(None, vec![chapter("/c", 3, 10)])], ..Default::default() };
        assert!(state(&file, None, &State::default()).regs.is_empty());
    }

    #[test]
    fn zero_phone_time_is_old_news() {
        let file = Backup { manga: vec![manga(Some("/m/1"), vec![chapter("/m/1/c/1", 7, 0)])], ..Default::default() };
        let st = state(&file, None, &State::default());
        assert_eq!(st.regs[&chapter_key(42, "/m/1", "/m/1/c/1")].stamp.time, 1);
    }

    /// A base: the phone's last file. `f` changes a copy of it into the new one.
    fn after(base: &Backup, f: impl FnOnce(&mut Backup)) -> Backup {
        let mut file = base.clone();
        f(&mut file);
        file
    }

    fn one_manga() -> Backup {
        let mut m = manga(Some("/m/1"), vec![BackupChapter { version: 3, ..chapter("/m/1/c/1", 5, 1000) }]);
        m.favorite = Some(true);
        m.favorite_modified_at = Some(2_000);
        m.categories = vec![1];
        m.history = vec![tachibk::BackupHistory { url: Some("/m/1/c/1".into()), last_read: Some(1_000_000), read_duration: 10 }];
        Backup { manga: vec![m], categories: vec![category("Reading", 1)], ..Default::default() }
    }

    /// Everything in `base`, as this Profile already noted it (from an earlier sync).
    fn noted(base: &Backup) -> State {
        let mut held = state(base, None, &State::default());
        for r in held.regs.values_mut() {
            r.value = Some(b"something else".to_vec());
        }
        held
    }

    /// Komikku keeps a bookmark either side has, and its restore stamps the chapter with the
    /// phone's time without raising its version: that isn't a change made on the phone.
    #[test]
    fn chapter_the_phone_did_not_change_is_not_news() {
        let base = one_manga();
        let file = after(&base, |f| {
            f.manga[0].chapters[0].bookmark = true;
            f.manga[0].chapters[0].last_modified_at = 8_000_000;
        });
        let st = state(&file, Some(&base), &noted(&base));
        assert!(!st.regs.contains_key(&chapter_key(42, "/m/1", "/m/1/c/1")));
    }

    #[test]
    fn chapter_the_phone_changed_is_news() {
        let base = one_manga();
        let file = after(&base, |f| {
            f.manga[0].chapters[0].last_page_read = 9;
            f.manga[0].chapters[0].version = 4;
        });
        let st = state(&file, Some(&base), &noted(&base));
        assert_eq!(cmp_of(st.regs[&chapter_key(42, "/m/1", "/m/1/c/1")].value.as_deref().unwrap()).unwrap()[2], 9);
    }

    #[test]
    fn reading_on_the_phone_is_news() {
        let base = one_manga();
        let file = after(&base, |f| f.manga[0].history[0].last_read = Some(3_000_000));
        let st = state(&file, Some(&base), &noted(&base));
        assert!(st.regs.contains_key(&chapter_key(42, "/m/1", "/m/1/c/1")));
    }

    #[test]
    fn library_state_unchanged_since_the_last_file_is_not_news() {
        let base = one_manga();
        let st = state(&base.clone(), Some(&base), &noted(&base));
        assert!(st.regs.is_empty(), "nothing the phone did: {:?}", st.regs.keys().collect::<Vec<_>>());
    }

    #[test]
    fn library_removal_on_the_phone_is_news() {
        let base = one_manga();
        let file = after(&base, |f| {
            f.manga[0].favorite = Some(false);
            f.manga[0].favorite_modified_at = Some(2_100);
        });
        let st = state(&file, Some(&base), &noted(&base));
        let r = &st.regs[&manga_key(42, "/m/1")];
        assert_eq!((cmp_of(r.value.as_deref().unwrap()), r.stamp.time), (Some(serde_json::json!([0])), 2_100_000 + OFFSET as u64));
    }

    #[test]
    fn what_this_profile_has_is_not_news() {
        let file = one_manga();
        let held = state(&file, None, &State::default());
        assert!(state(&file, None, &held).regs.is_empty());
    }

    /// A phone clock running ahead can't stamp the future (it would drag the shared clock along).
    #[test]
    fn phone_time_ahead_of_now_is_now() {
        let file = Backup { manga: vec![manga(Some("/m/1"), vec![chapter("/m/1/c/1", 7, 99_999_999_999)])], ..Default::default() };
        let st = state(&file, None, &State::default());
        assert_eq!(st.regs[&chapter_key(42, "/m/1", "/m/1/c/1")].stamp.time, NOW);
    }
}

#[cfg(test)]
mod file_edits_tests {
    use super::*;
    use crate::sync::store::{MangaRide, category_key, category_value, chapter_key, chapter_value, manga_key, manga_value, member_key, member_value};
    use crate::sync::{Reg, State};
    use tachibk::raw::{ChapterPatch, MangaPatch};
    use tachibk::{Backup, BackupCategory, BackupChapter, BackupHistory, BackupManga};

    const OFFSET: i64 = 5;

    fn put(st: &mut State, key: String, time: u64, value: Option<Vec<u8>>) {
        st.regs.insert(key, Reg { stamp: Stamp { time, dev: 7 }, value });
    }

    fn ride(title: &str) -> MangaRide {
        MangaRide { title: title.into(), genre: r#"["Action"]"#.into(), ..Default::default() }
    }

    fn place(page: i64, last: i64, dur: i64) -> Vec<u8> {
        chapter_value([0, 0, page, last, dur], "Ch", None, 1.0, 0, 0)
    }

    /// A phone with one favorite manga of one chapter (page 3, version 2) in "Reading" (order 3).
    fn phone() -> Backup {
        Backup {
            manga: vec![BackupManga {
                source: Some(42),
                url: Some("/m/1".into()),
                title: "M".into(),
                favorite: Some(true),
                favorite_modified_at: Some(1_000),
                categories: vec![3],
                version: 4,
                chapters: vec![BackupChapter { url: Some("/m/1/c/1".into()), name: Some("Ch".into()), last_page_read: 3, version: 2, last_modified_at: 1000, chapter_number: 1.0, ..Default::default() }],
                ..Default::default()
            }],
            categories: vec![BackupCategory { name: Some("Reading".into()), order: 3, ..Default::default() }],
            ..Default::default()
        }
    }

    /// What the phone says, as registers: each test changes it to what this Profile has.
    fn same_as(file: &Backup) -> State {
        phone_state(file, None, &State::default(), OFFSET, u64::MAX)
    }

    #[test]
    fn nothing_differs_nothing_edited() {
        let mut file = phone();
        file.manga[0].history = vec![BackupHistory { url: Some("/m/1/c/1".into()), last_read: Some(900_000), read_duration: 60 }];
        assert!(file_edits(&file, &same_as(&file), OFFSET).is_empty());
    }

    #[test]
    fn newer_place_here_is_written_one_version_up() {
        let file = phone();
        let mut merged = same_as(&file);
        put(&mut merged, chapter_key(42, "/m/1", "/m/1/c/1"), 2_000_005, Some(place(9, 0, 0)));
        let e = file_edits(&file, &merged, OFFSET);
        assert_eq!(e.chapters, vec![ChapterPatch { manga: 0, chapter: 0, read: false, bookmark: false, last_page_read: 9, last_modified_at: 2000, version: 3 }]);
        assert!(e.manga.is_empty() && e.add_chapters.is_empty() && e.add_manga.is_empty() && e.add_categories.is_empty());
    }

    #[test]
    fn history_here_replaces_the_mangas_one_version_up() {
        let file = phone();
        let mut merged = same_as(&file);
        put(&mut merged, chapter_key(42, "/m/1", "/m/1/c/1"), 2_000_005, Some(place(3, 1_999_000, 60_000)));
        let e = file_edits(&file, &merged, OFFSET);
        assert!(e.chapters.is_empty(), "the place is the same");
        let p = &e.manga[0];
        assert_eq!((p.version, p.favorite), (Some(5), None), "history comes with the manga that wins");
        assert_eq!(p.history, Some(vec![BackupHistory { url: Some("/m/1/c/1".into()), last_read: Some(1_999_000), read_duration: 60_000 }]));
    }

    #[test]
    fn library_removal_here_is_written_with_its_time() {
        let file = phone();
        let mut merged = same_as(&file);
        put(&mut merged, manga_key(42, "/m/1"), 3_000_005, Some(manga_value(false, &ride("M"))));
        put(&mut merged, member_key(42, "/m/1", "Reading"), 3_000_005, None);
        let e = file_edits(&file, &merged, OFFSET);
        assert_eq!(
            e.manga,
            vec![MangaPatch { manga: 0, favorite: Some(false), favorite_modified_at: Some(3_000), date_added: None, categories: Some(vec![]), version: None, history: None }]
        );
    }

    /// Inkreel's change won at the same moment (by device id): Komikku must still take it.
    #[test]
    fn library_change_here_beats_the_phones_time() {
        let file = phone();
        let mut merged = same_as(&file);
        put(&mut merged, manga_key(42, "/m/1"), 1_000_000 + OFFSET as u64, Some(manga_value(false, &ride("M"))));
        assert_eq!(file_edits(&file, &merged, OFFSET).manga[0].favorite_modified_at, Some(1_001), "seconds, one past the phone's");
    }

    #[test]
    fn manga_only_here_is_added_to_the_file() {
        let file = Backup { categories: vec![BackupCategory { name: Some("Reading".into()), order: 3, ..Default::default() }], ..Default::default() };
        let mut merged = State::default();
        let mut r = ride("Here");
        r.date_added = 1_500_000;
        put(&mut merged, manga_key(7, "/here"), 2_000_005, Some(manga_value(true, &r)));
        put(&mut merged, chapter_key(7, "/here", "/here/1"), 2_100_005, Some(place(4, 2_100_000, 60_000)));
        put(&mut merged, category_key("Reading"), 10, Some(category_value(0, 0, false)));
        put(&mut merged, member_key(7, "/here", "Reading"), 2_000_005, Some(member_value()));
        put(&mut merged, manga_key(7, "/gone"), 2_000_005, Some(manga_value(false, &ride("Gone"))));
        let e = file_edits(&file, &merged, OFFSET);
        assert_eq!(e.add_manga.len(), 1, "only Library manga are added");
        let m = &e.add_manga[0];
        assert_eq!(
            (m.source, m.url.as_deref(), m.title.as_str(), m.favorite, m.favorite_modified_at, m.date_added),
            (Some(7), Some("/here"), "Here", Some(true), Some(2_000), 1_500_000)
        );
        assert_eq!((m.genre.clone(), m.categories.clone()), (vec!["Action".to_string()], vec![3]));
        let c = &m.chapters[..];
        assert_eq!(c.len(), 1);
        assert_eq!((c[0].url.as_deref(), c[0].name.as_deref(), c[0].last_page_read, c[0].version, c[0].chapter_number), (Some("/here/1"), Some("Ch"), 4, 1, 1.0));
        assert_eq!(m.history, [BackupHistory { url: Some("/here/1".into()), last_read: Some(2_100_000), read_duration: 60_000 }]);
        assert!(e.add_categories.is_empty(), "the phone has Reading");
    }

    #[test]
    fn chapter_only_here_is_added_to_its_manga() {
        let file = phone();
        let mut merged = same_as(&file);
        put(&mut merged, chapter_key(42, "/m/1", "/m/1/c/2"), 2_000_005, Some(chapter_value([1, 0, 0, 0, 0], "Two", Some("Team"), 2.0, 77, 1)));
        let e = file_edits(&file, &merged, OFFSET);
        let (mi, c) = &e.add_chapters[0];
        assert_eq!(
            (*mi, c.url.as_deref(), c.name.as_deref(), c.scanlator.as_deref(), c.read, c.chapter_number, c.date_upload, c.source_order, c.version),
            (0, Some("/m/1/c/2"), Some("Two"), Some("Team"), true, 2.0, 77, 1, 1)
        );
        assert_eq!(e.add_chapters.len(), 1);
        assert!(e.chapters.is_empty() && e.manga.is_empty());
    }

    #[test]
    fn category_only_here_is_added_after_the_others() {
        let file = phone();
        let mut merged = same_as(&file);
        put(&mut merged, category_key("Later"), 10, Some(category_value(1, 0, true)));
        put(&mut merged, member_key(42, "/m/1", "Later"), 2_000_005, Some(member_value()));
        let e = file_edits(&file, &merged, OFFSET);
        assert_eq!(e.add_categories, vec![BackupCategory { name: Some("Later".into()), order: 4, hidden: true, ..Default::default() }]);
        assert_eq!((e.manga[0].categories.clone(), e.manga[0].favorite), (Some(vec![3, 4]), Some(true)));
    }

    /// Komikku's sync never removes a category: a removal here isn't sent.
    #[test]
    fn category_removed_here_stays_on_the_phone() {
        let file = phone();
        let mut merged = same_as(&file);
        put(&mut merged, category_key("Reading"), 2_000_005, None);
        assert!(file_edits(&file, &merged, OFFSET).is_empty());
    }
}
