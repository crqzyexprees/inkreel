//! Things a Profile keeps an eye on between launches: Library Update failures and the
//! Download queue. Neither goes into Backups (Mihon has no place for them).

use rusqlite::{OptionalExtension, params};

use crate::{Result, library::ProfileStore, now_millis};

/// Mihon's "Completed" and "Cancelled": Library Update skips these, so they can't be failing.
pub const FINISHED_STATUSES: [i32; 2] = [2, 5];

/// A Library manga whose recent Library Updates failed.
#[derive(Clone, Debug, PartialEq)]
pub struct UpdateFailure {
    pub manga_id: i64,
    pub title: String,
    pub source: i64,
    /// When it started failing (epoch millis).
    pub since: i64,
    /// Library Updates in a row that failed for it.
    pub count: i64,
    /// Why the latest one failed.
    pub reason: String,
    /// The merged manga it's a Source of, which `title` then names: that's where it's listed.
    pub merged: Option<i64>,
}

/// Whether Library Update checks manga `m`: in the Library and no merged manga's Source (a
/// merged manga out of the Library still stands for it), or a Source of one in the Library
/// with "Check for new chapters" on.
fn checked_sql() -> String {
    format!(
        "((m.favorite = 1 AND {any} IS NULL) OR EXISTS (SELECT 1 FROM merged r JOIN manga mm ON mm.id = r.merge_id
           WHERE r.manga_id = m.id AND r.manga_source != 6969 AND mm.favorite = 1 AND r.get_chapter_updates = 1))",
        any = crate::library::MERGED_OF.replace('X', "m.id"),
    )
}

impl ProfileStore {
    /// One more failed Library Update for this manga: keeps when it started failing, counts
    /// this one, and keeps only the latest reason.
    pub fn record_update_failure(&self, manga_id: i64, reason: &str) -> Result<()> {
        self.db.execute(
            "INSERT INTO update_failure (manga_id, since, count, reason) VALUES (?1, ?2, 1, ?3)
             ON CONFLICT (manga_id) DO UPDATE SET count = count + 1, reason = excluded.reason",
            params![manga_id, now_millis(), reason],
        )?;
        Ok(())
    }

    /// The manga updated fine (or stopped being checked): it isn't failing any more.
    pub fn clear_update_failure(&self, manga_id: i64) -> Result<()> {
        self.db.execute("DELETE FROM update_failure WHERE manga_id = ?1", [manga_id])?;
        Ok(())
    }

    /// Forget failures of manga Library Update no longer checks: out of the Library, or
    /// finished (Completed / Cancelled). Returns how many were forgotten.
    pub fn forget_unchecked_update_failures(&self) -> Result<usize> {
        self.forget_failures_unchecked(None)
    }

    /// `forget_unchecked_update_failures` for one manga (it just left the Library, say).
    pub(crate) fn forget_failures_unchecked(&self, of: Option<i64>) -> Result<usize> {
        Ok(self.db.execute(
            // A merged manga's Sources are checked whether or not they're in the Library, while
            // it's in it.
            &format!(
                "DELETE FROM update_failure WHERE (?3 IS NULL OR manga_id = ?3) AND manga_id NOT IN
                   (SELECT m.id FROM manga m WHERE {checked} AND m.status NOT IN (?1, ?2))",
                checked = checked_sql()
            ),
            params![FINISHED_STATUSES[0], FINISHED_STATUSES[1], of],
        )?)
    }

    /// Manga failing to update, by title. Manga that stopped being checked are left out.
    pub fn update_failures(&self) -> Result<Vec<UpdateFailure>> {
        let mut stmt = self.db.prepare(
            // A Source of a merged manga is listed under the merged manga's title.
            &format!(
                "SELECT f.manga_id, COALESCE(me.title, mm.title, e.title, m.title) AS shown, m.source, f.since, f.count, f.reason, mm.id
                 FROM update_failure f JOIN manga m ON m.id = f.manga_id LEFT JOIN manga_edit e ON e.manga_id = m.id
                 LEFT JOIN manga mm ON mm.id = {merged} LEFT JOIN manga_edit me ON me.manga_id = mm.id
                 WHERE {checked} AND m.status NOT IN (?1, ?2)
                 ORDER BY shown COLLATE NOCASE",
                merged = crate::library::MERGED_IN_LIBRARY_OF.replace('X', "m.id"),
                checked = checked_sql()
            ),
        )?;
        let rows = stmt.query_map(params![FINISHED_STATUSES[0], FINISHED_STATUSES[1]], |r| {
            Ok(UpdateFailure {
                manga_id: r.get(0)?,
                title: r.get(1)?,
                source: r.get(2)?,
                since: r.get(3)?,
                count: r.get(4)?,
                reason: r.get(5)?,
                merged: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn update_failure(&self, manga_id: i64) -> Result<Option<UpdateFailure>> {
        Ok(self.update_failures()?.into_iter().find(|f| f.manga_id == manga_id))
    }

    // ---- Download queue -----------------------------------------------------------------------

    /// The saved Download queue in order: (chapter id, why it failed; `None` = waiting).
    pub fn download_queue(&self) -> Result<Vec<(i64, Option<String>)>> {
        let mut stmt = self.db.prepare("SELECT chapter_id, error FROM download_queue ORDER BY position")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Replace the saved Download queue with this one (in order).
    pub fn save_download_queue(&self, items: &[(i64, Option<&str>)]) -> Result<()> {
        let tx = self.write_tx()?;
        tx.execute("DELETE FROM download_queue", [])?;
        {
            let mut stmt = tx.prepare(
                "INSERT OR IGNORE INTO download_queue (chapter_id, position, error)
                 SELECT ?1, ?2, ?3 WHERE EXISTS (SELECT 1 FROM chapter WHERE id = ?1)",
            )?;
            for (pos, (id, err)) in items.iter().enumerate() {
                stmt.execute(params![id, pos as i64, err])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Whether the person paused the Download queue (kept across launches).
    pub fn download_queue_paused(&self) -> bool {
        self.db
            .query_row("SELECT value FROM setting WHERE key = 'download_queue_paused'", [], |r| r.get::<_, String>(0))
            .optional()
            .ok()
            .flatten()
            .as_deref()
            == Some("1")
    }

    pub fn set_download_queue_paused(&self, paused: bool) -> Result<()> {
        self.set_setting("download_queue_paused", if paused { "1" } else { "0" })
    }
}

#[cfg(test)]
mod tests {
    use crate::{DataDir, Profiles, library::{MangaDetails, SourceChapter}};

    fn setup() -> (tempfile::TempDir, crate::ProfileStore) {
        let dir = tempfile::tempdir().unwrap();
        let profiles = Profiles::open(DataDir::new(dir.path())).unwrap();
        let p = profiles.create("A", None).unwrap();
        let store = profiles.open_store(p.id).unwrap();
        (dir, store)
    }

    fn manga(store: &crate::ProfileStore, url: &str, title: &str) -> i64 {
        let id = store
            .upsert_manga(&MangaDetails { source: 1, url: url.into(), title: title.into(), status: 1, ..Default::default() })
            .unwrap();
        store.set_favorite(id, true).unwrap();
        id
    }

    #[test]
    fn failures_count_in_a_row_and_clear_on_success() {
        let (_d, store) = setup();
        let a = manga(&store, "/a", "Alpha");
        store.record_update_failure(a, "timeout").unwrap();
        let first = store.update_failure(a).unwrap().unwrap();
        assert_eq!((first.count, first.reason.as_str()), (1, "timeout"));
        std::thread::sleep(std::time::Duration::from_millis(5));
        store.record_update_failure(a, "HTTP 404").unwrap();
        let second = store.update_failure(a).unwrap().unwrap();
        assert_eq!((second.count, second.reason.as_str()), (2, "HTTP 404"));
        assert_eq!(second.since, first.since, "keeps when it started failing");
        store.clear_update_failure(a).unwrap();
        assert!(store.update_failures().unwrap().is_empty());
    }

    #[test]
    fn failures_go_when_the_manga_stops_being_checked() {
        let (_d, store) = setup();
        let removed = manga(&store, "/r", "Removed");
        let finished = manga(&store, "/f", "Finished");
        let kept = manga(&store, "/k", "Kept");
        for id in [removed, finished, kept] {
            store.record_update_failure(id, "x").unwrap();
        }
        store.set_favorite(removed, false).unwrap();
        // The Source now says it's Completed.
        store
            .upsert_manga(&MangaDetails { source: 1, url: "/f".into(), title: "Finished".into(), status: 2, ..Default::default() })
            .unwrap();
        let left: Vec<i64> = store.update_failures().unwrap().iter().map(|f| f.manga_id).collect();
        assert_eq!(left, [kept]);
        // Gone for good, not only hidden: adding it back doesn't bring the old failure back.
        store.set_favorite(removed, true).unwrap();
        assert_eq!(store.update_failures().unwrap().len(), 1);
        assert_eq!(store.forget_unchecked_update_failures().unwrap(), 0);
    }

    #[test]
    fn migrating_away_forgets_the_failure() {
        let (_d, store) = setup();
        let old = manga(&store, "/old", "Old");
        let new = store
            .upsert_manga(&MangaDetails { source: 2, url: "/new".into(), title: "New".into(), status: 1, ..Default::default() })
            .unwrap();
        store.sync_chapters(new, &[SourceChapter { url: "/c1".into(), chapter_number: 1.0, ..Default::default() }]).unwrap();
        store.record_update_failure(old, "gone").unwrap();
        store.migrate_manga(old, new, Default::default()).unwrap();
        assert!(store.update_failures().unwrap().is_empty());
        assert_eq!(store.forget_unchecked_update_failures().unwrap(), 0, "already deleted");
    }

    #[test]
    fn download_queue_round_trips_in_order() {
        let (_d, store) = setup();
        let m = manga(&store, "/a", "A");
        let chapters: Vec<SourceChapter> =
            (1..=3).map(|i| SourceChapter { url: format!("/c{i}"), chapter_number: i as f64, ..Default::default() }).collect();
        store.sync_chapters(m, &chapters).unwrap();
        let ids: Vec<i64> = store.chapters(m).unwrap().iter().map(|c| c.id).collect();
        store.save_download_queue(&[(ids[2], None), (ids[0], Some("HTTP 500")), (9999, None)]).unwrap();
        assert_eq!(store.download_queue().unwrap(), vec![(ids[2], None), (ids[0], Some("HTTP 500".into()))]);
        assert!(!store.download_queue_paused());
        store.set_download_queue_paused(true).unwrap();
        assert!(store.download_queue_paused());
        store.save_download_queue(&[]).unwrap();
        assert!(store.download_queue().unwrap().is_empty());
    }
}
