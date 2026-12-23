//! The bridge to a phone running Komikku: what to do with one chapter when Komikku's sync file
//! (`backup.proto`, not encrypted) and this Profile disagree.
//!
//! Komikku's own rule (`SyncService.mergeChapters`): each chapter has a `version` counter that
//! goes up by one per change; when merging, the phone takes the file's copy only if the file's
//! `version` is higher, and keeps its own on a tie. Inkreel can't change that rule, but it can
//! choose what it writes: when Inkreel's copy is the newer one it writes `version` one above
//! the phone's, so the phone takes it; when the phone's is newer Inkreel takes the phone's.

use super::Stamp;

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
