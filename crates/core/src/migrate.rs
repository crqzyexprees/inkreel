//! Migrate: move a manga to another Source and keep what the person did with it.
//!
//! Chapters are matched by chapter number, as Mihon does: everything up to the highest chapter
//! read on the old Source counts as read on the new one, and bookmarks, the page reached in an
//! unfinished chapter, page bookmarks and reading history carry over to the same-numbered
//! chapter. Categories, Trackers, the reading mode and the person's edits (Edit info) carry
//! over too.

use std::collections::HashMap;

use rusqlite::params;

use crate::{Result, library::ProfileStore};

#[derive(Clone, Copy, Debug)]
pub struct MigrateOptions {
    pub chapters: bool,
    pub categories: bool,
    pub tracking: bool,
    /// Take the old manga out of the Library ("Migrate"), or keep both ("Copy").
    pub remove_old: bool,
}

impl Default for MigrateOptions {
    fn default() -> Self {
        Self { chapters: true, categories: true, tracking: true, remove_old: true }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MigrateReport {
    pub chapters_read: usize,
    /// Read chapters on the old Source whose number isn't on the new one.
    pub unmatched_read: usize,
}

/// Same chapter number (ignores float noise). Number ≤ 0 means "unknown" and never matches.
pub(crate) fn key(n: f64) -> Option<i64> {
    (n > 0.0).then(|| (n * 1000.0).round() as i64)
}

impl ProfileStore {
    /// Carry `from`'s progress over to `to` (already in the store with its chapters synced) and
    /// put `to` in the Library.
    pub fn migrate_manga(&self, from: i64, to: i64, opts: MigrateOptions) -> Result<MigrateReport> {
        let tx = self.write_tx()?;
        // One of a merged manga's Sources: the new manga takes its place there, and is only
        // put in the Library if the old one was in it. Not for a Copy, which keeps the old one.
        let merged_in: Vec<i64> = if !opts.remove_old {
            Vec::new()
        } else {
            let mut stmt = tx.prepare("SELECT DISTINCT merge_id FROM merged WHERE manga_id = ?1 AND manga_source != 6969")?;
            stmt.query_map([from], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?
        };
        let stays_out = !merged_in.is_empty() && !tx.query_row("SELECT favorite FROM manga WHERE id = ?1", [from], |r| r.get::<_, bool>(0))?;
        let old = self.chapters(from)?;
        let new = self.chapters(to)?;
        let mut report = MigrateReport::default();

        if opts.chapters {
            let by_number: HashMap<i64, &crate::library::ChapterInfo> =
                new.iter().filter_map(|c| Some((key(c.chapter_number)?, c))).collect();
            let max_read = old.iter().filter(|c| c.read).map(|c| c.chapter_number).fold(0.0, f64::max);
            for c in &new {
                if c.chapter_number > 0.0 && c.chapter_number <= max_read && !c.read {
                    tx.execute("UPDATE chapter SET read = 1, last_page_read = 0 WHERE id = ?1", [c.id])?;
                    report.chapters_read += 1;
                }
            }
            for o in &old {
                let Some(n) = by_number.get(&key(o.chapter_number).unwrap_or(-1)) else {
                    if o.read {
                        report.unmatched_read += 1;
                    }
                    continue;
                };
                if o.read && !(n.chapter_number <= max_read) {
                    tx.execute("UPDATE chapter SET read = 1, last_page_read = 0 WHERE id = ?1", [n.id])?;
                    report.chapters_read += 1;
                }
                if o.bookmark {
                    tx.execute("UPDATE chapter SET bookmark = 1 WHERE id = ?1", [n.id])?;
                }
                if !o.read && o.last_page_read > 0 {
                    tx.execute("UPDATE chapter SET last_page_read = ?1 WHERE id = ?2 AND read = 0", params![o.last_page_read, n.id])?;
                }
                tx.execute(
                    "INSERT OR IGNORE INTO page_bookmark (kind, target, page, created_at)
                     SELECT 'chapter', ?1, page, created_at FROM page_bookmark WHERE kind = 'chapter' AND target = ?2",
                    params![n.id, o.id],
                )?;
                tx.execute(
                    "INSERT INTO history (manga_id, chapter_url, last_read, read_duration)
                     SELECT ?1, ?2, last_read, read_duration FROM history WHERE manga_id = ?3 AND chapter_url = ?4
                     ON CONFLICT (manga_id, chapter_url) DO UPDATE SET
                       last_read = max(last_read, excluded.last_read), read_duration = read_duration + excluded.read_duration",
                    params![to, n.url, from, o.url],
                )?;
            }
        }
        if opts.categories {
            tx.execute(
                "INSERT OR IGNORE INTO manga_category (manga_id, category_id) SELECT ?1, category_id FROM manga_category WHERE manga_id = ?2",
                params![to, from],
            )?;
        }
        if opts.tracking {
            tx.execute(
                "INSERT OR IGNORE INTO tracking (manga_id, sync_id, library_id, media_id, tracking_url, title, last_chapter_read,
                   total_chapters, score, status, started_reading_date, finished_reading_date, private)
                 SELECT ?1, sync_id, library_id, media_id, tracking_url, title, last_chapter_read, total_chapters, score, status,
                   started_reading_date, finished_reading_date, private FROM tracking WHERE manga_id = ?2",
                params![to, from],
            )?;
        }
        // The reading mode, and keep the old "date added" so Library sorting doesn't jump.
        tx.execute(
            "UPDATE manga SET viewer_flags = COALESCE(viewer_flags, (SELECT viewer_flags FROM manga WHERE id = ?2)),
               favorite = CASE WHEN ?4 THEN favorite ELSE 1 END, favorite_modified_at = ?3,
               date_added = CASE WHEN date_added = 0 THEN COALESCE(NULLIF((SELECT date_added FROM manga WHERE id = ?2), 0), ?3) ELSE date_added END
             WHERE id = ?1",
            params![to, from, crate::now_millis(), stays_out],
        )?;
        if !merged_in.is_empty() {
            tx.execute(
                "UPDATE OR IGNORE merged SET manga_id = ?1, manga_url = (SELECT url FROM manga WHERE id = ?1),
                   manga_source = (SELECT source FROM manga WHERE id = ?1)
                 WHERE manga_id = ?2 AND manga_source != 6969",
                params![to, from],
            )?;
            // Where the new manga was a Source already, the old one just leaves.
            tx.execute("DELETE FROM merged WHERE manga_id = ?1 AND manga_source != 6969", [from])?;
            for merged in &merged_in {
                self.copy_merge_info(*merged)?;
            }
        }
        // The person's edits; ones the new manga already has win.
        let (old_edit, new_edit) = (self.manga_edit(from)?, self.manga_edit(to)?);
        let had_cover = new_edit.cover.is_some();
        let cover = if old_edit.is_empty() { None } else { self.write_edit(to, new_edit.or(old_edit))?.cover };
        if opts.remove_old {
            tx.execute("DELETE FROM manga_edit WHERE manga_id = ?1", [from])?;
            tx.execute("UPDATE manga SET favorite = 0, favorite_modified_at = ?2 WHERE id = ?1", params![from, crate::now_millis()])?;
            tx.execute("DELETE FROM manga_category WHERE manga_id = ?1", [from])?;
            tx.execute("DELETE FROM update_failure WHERE manga_id = ?1", [from])?;
        }
        tx.commit()?;
        if let Some(cover) = cover.filter(|_| !had_cover)
            && let Ok(picture) = std::fs::read(self.custom_cover_path(from, &cover))
        {
            self.save_custom_cover(to, &cover, &picture)?;
        }
        if opts.remove_old {
            self.remove_custom_covers(from);
        }
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DataDir, Profiles, library::{MangaDetails, SourceChapter}};

    fn ch(url: &str, n: f64, order: i64) -> SourceChapter {
        SourceChapter { url: url.into(), name: url.into(), scanlator: None, date_upload: 0, chapter_number: n, source_order: order }
    }

    #[test]
    fn carries_progress_by_chapter_number() {
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::new(dir.path().join("data"));
        let p = Profiles::open(data.clone()).unwrap().create("A", None).unwrap();
        let store = ProfileStore::open(&data, p.id).unwrap();
        let old = store.upsert_manga(&MangaDetails { source: 1, url: "/old".into(), title: "M".into(), ..Default::default() }).unwrap();
        let new = store.upsert_manga(&MangaDetails { source: 2, url: "/new".into(), title: "M".into(), ..Default::default() }).unwrap();
        store.set_favorite(old, true).unwrap();
        let cat = store.create_category("Reading").unwrap();
        store.set_manga_categories(old, &[cat]).unwrap();
        // Old: 1, 2, 2.5 read; 3 half-read with a page bookmark.
        store.sync_chapters(old, &[ch("o3", 3.0, 1), ch("o25", 2.5, 2), ch("o2", 2.0, 3), ch("o1", 1.0, 4)]).unwrap();
        let oc: HashMap<String, i64> = store.chapters(old).unwrap().into_iter().map(|c| (c.url, c.id)).collect();
        store.set_chapters_read(&[oc["o1"], oc["o2"], oc["o25"]], true).unwrap();
        store.record_progress(oc["o3"], 14, false, 1000).unwrap();
        store.set_page_bookmark("chapter", oc["o3"], 9, true).unwrap();
        // New Source: no 2.5, has 1–4.
        store.sync_chapters(new, &[ch("n4", 4.0, 0), ch("n3", 3.0, 1), ch("n2", 2.0, 2), ch("n1", 1.0, 3)]).unwrap();

        let r = store.migrate_manga(old, new, MigrateOptions::default()).unwrap();
        let nc: HashMap<String, crate::library::ChapterInfo> = store.chapters(new).unwrap().into_iter().map(|c| (c.url.clone(), c)).collect();
        assert!(nc["n1"].read && nc["n2"].read);
        assert!(!nc["n3"].read && !nc["n4"].read);
        assert_eq!(nc["n3"].last_page_read, 14);
        assert_eq!(store.page_bookmarks("chapter", nc["n3"].id).unwrap(), [9]);
        assert_eq!(r, MigrateReport { chapters_read: 2, unmatched_read: 1 });
        let lib = store.library().unwrap();
        assert!(lib.iter().any(|m| m.id == new && m.categories == [cat]));
        assert!(!lib.iter().any(|m| m.id == old));
        assert!(store.recent(5).unwrap().iter().any(|(m, _)| m.id == new));
    }

    #[test]
    fn edits_move_with_the_manga() {
        use crate::{CustomCover, MangaEdit};
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::new(dir.path().join("data"));
        let p = Profiles::open(data.clone()).unwrap().create("A", None).unwrap();
        let store = ProfileStore::open(&data, p.id).unwrap();
        let add = |source, title: &str| {
            store.upsert_manga(&MangaDetails { source, url: format!("/{title}"), title: title.into(), ..Default::default() }).unwrap()
        };
        let edit = MangaEdit { title: Some("Mine".into()), author: Some("Me".into()), cover: Some(CustomCover::File), ..Default::default() };

        // Copy: both have them, each with its own picture; what the new one already had wins.
        let (old, new) = (add(1, "Old"), add(2, "New"));
        store.set_manga_edit(old, &edit).unwrap();
        store.save_custom_cover(old, &CustomCover::File, b"pic").unwrap();
        store.set_manga_edit(new, &MangaEdit { author: Some("Already".into()), ..Default::default() }).unwrap();
        store.migrate_manga(old, new, MigrateOptions { remove_old: false, ..Default::default() }).unwrap();
        assert_eq!(store.manga_edit(old).unwrap(), edit);
        assert_eq!(store.manga_edit(new).unwrap(), MangaEdit { author: Some("Already".into()), ..edit.clone() });
        assert_eq!(std::fs::read(store.custom_cover_path(old, &CustomCover::File)).unwrap(), b"pic");
        assert_eq!(std::fs::read(store.custom_cover_path(new, &CustomCover::File)).unwrap(), b"pic");

        // Migrate: they leave the old one. A title the new Source has anyway isn't an edit.
        let new = add(3, "Mine");
        store.migrate_manga(old, new, MigrateOptions::default()).unwrap();
        assert!(store.manga_edit(old).unwrap().is_empty());
        assert!(!store.custom_cover_path(old, &CustomCover::File).exists());
        assert_eq!(store.manga_edit(new).unwrap(), MangaEdit { title: None, ..edit });
        assert_eq!(std::fs::read(store.custom_cover_path(new, &CustomCover::File)).unwrap(), b"pic");
    }
}
