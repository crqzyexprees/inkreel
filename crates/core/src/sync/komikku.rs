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
