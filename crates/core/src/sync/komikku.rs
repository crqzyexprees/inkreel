//! The bridge to a phone running Komikku: what to do with one chapter when Komikku's sync file
//! (`backup.proto`, not encrypted) and this Profile disagree.
//!
//! Komikku's own rule (`SyncService.mergeChapters`): each chapter has a `version` counter that
//! goes up by one per change; when merging, the phone takes the file's copy only if the file's
//! `version` is higher, and keeps its own on a tie. Inkreel can't change that rule, but it can
//! choose what it writes: when Inkreel's copy is the newer one it writes `version` one above
//! the phone's, so the phone takes it; when the phone's is newer Inkreel takes the phone's.

use std::collections::HashMap;

use super::store::{MangaRide, category_key, category_value, chapter_key, chapter_value, manga_key, manga_value, member_key, member_value};
use super::{Reg, Stamp, State};

/// Komikku's file read as sync registers, stamped with the phone's own times (shared time =
/// phone ms + `offset`; no time becomes 1, old news; nothing later than `now`, so a phone clock
/// running ahead can't drag the shared clock along). `base` is the phone's file before this
/// one: what it had and this one hasn't was removed on the phone. `held` is this Profile's last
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
    let member_names = |m: &tachibk::BackupManga, names: &HashMap<i64, String>| -> Vec<String> {
        m.categories.iter().filter_map(|o| names.get(o).cloned()).collect()
    };
    let mut st = State::default();
    let put = |st: &mut State, key: String, stamp: Stamp, value: Option<Vec<u8>>| {
        st.merge_reg(&key, &Reg { stamp, value });
    };

    let file_names = names(file);
    for m in &file.manga {
        let (source, Some(url)) = (m.source_id(), m.url.as_deref()) else { continue };
        let fav_at = at(m.favorite_modified_at.unwrap_or(0));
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
        put(&mut st, manga_key(source, url), fav_at, Some(manga_value(m.is_favorite(), &ride)));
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
            put(&mut st, chapter_key(source, url, curl), at((c.last_modified_at.saturating_mul(1000)).max(last)), Some(v));
        }
        for name in member_names(m, &file_names) {
            put(&mut st, member_key(source, url, &name), fav_at, Some(member_value()));
        }
    }
    for c in &file.categories {
        let Some(name) = c.name.as_deref() else { continue };
        let key = category_key(name);
        let ours = held.regs.get(&key).and_then(|r| r.value.clone());
        let v = ours.unwrap_or_else(|| category_value(c.order, c.flags, c.hidden));
        put(&mut st, key, at(c.last_modified_at.saturating_mul(1000)), Some(v));
    }

    // Removed on the phone since its last file.
    if let Some(base) = base {
        for c in &base.categories {
            let Some(name) = c.name.as_deref() else { continue };
            if !file_names.values().any(|n| n == name) {
                put(&mut st, category_key(name), now_stamp, None);
            }
        }
        let base_names = names(base);
        for old in &base.manga {
            let (source, Some(url)) = (old.source_id(), old.url.as_deref()) else { continue };
            let Some(new) = file.manga.iter().find(|m| m.source_id() == source && m.url.as_deref() == Some(url)) else { continue };
            let still = member_names(new, &file_names);
            let when = if new.favorite_modified_at.unwrap_or(0) > old.favorite_modified_at.unwrap_or(0) {
                at(new.favorite_modified_at.unwrap_or(0))
            } else {
                now_stamp
            };
            for name in member_names(old, &base_names) {
                if !still.contains(&name) {
                    put(&mut st, member_key(source, url, &name), when, None);
                }
            }
        }
    }
    st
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
        m.favorite_modified_at = Some(2_000_000);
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
        assert_eq!(st.regs[&category_key("Reading")].value.as_deref(), Some(&ours[..]), "Komikku's order isn't our sort");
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
        m.favorite_modified_at = Some(2_000_000);
        m.categories = vec![1];
        let file = Backup { manga: vec![m.clone()], categories: vec![category("Reading", 1), category("Later", 2)], ..Default::default() };
        let st = state(&file, None, &State::default());
        let r = &st.regs[&member_key(42, "/m/1", "Reading")];
        assert_eq!((r.value.is_some(), r.stamp.time), (true, 2_000_000 + OFFSET as u64));
        // The phone takes it out of Reading and puts it in Later.
        let mut moved = m;
        moved.categories = vec![2];
        moved.favorite_modified_at = Some(2_500_000);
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

    /// A phone clock running ahead can't stamp the future (it would drag the shared clock along).
    #[test]
    fn phone_time_ahead_of_now_is_now() {
        let file = Backup { manga: vec![manga(Some("/m/1"), vec![chapter("/m/1/c/1", 7, 99_999_999_999)])], ..Default::default() };
        let st = state(&file, None, &State::default());
        assert_eq!(st.regs[&chapter_key(42, "/m/1", "/m/1/c/1")].stamp.time, NOW);
    }
}
