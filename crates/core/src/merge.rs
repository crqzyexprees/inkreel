//! Merged manga: one Library entry for the same manga on several Sources (Komikku's merged
//! manga, kept the way Komikku keeps them so Backups and Sync carry them).
//!
//! The merged manga is a `manga` row of its own under the made-up Source [`MERGED_SOURCE`], with
//! the address of the manga it started from. Table `merged` has one reference per Source, and
//! one to the merged manga itself, where the duplicates mode lives. It has no chapters of its
//! own: its list is its Sources' own chapters, gathered.

use rusqlite::{OptionalExtension, params};

use crate::{Error, Result, library::ProfileStore, now_millis};

/// Komikku's `MERGED_SOURCE_ID`.
pub const MERGED_SOURCE: i64 = 6969;

/// What to do with a chapter that several Sources have (Komikku's `CHAPTER_SORT_*` numbers).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Duplicates {
    /// Show every copy.
    #[default]
    All = 0,
    /// Show a chapter number once, from the Source highest in the order.
    ByPriority = 1,
    /// Only the Source with the most chapters.
    MostChapters = 2,
    /// Only the Source that has the highest chapter.
    HighestChapter = 3,
}

impl Duplicates {
    pub const ALL: [Duplicates; 4] = [Duplicates::ByPriority, Duplicates::All, Duplicates::MostChapters, Duplicates::HighestChapter];

    /// A number Komikku doesn't know shows everything, as it does there.
    pub fn from_i64(n: i64) -> Self {
        match n {
            1 => Self::ByPriority,
            2 => Self::MostChapters,
            3 => Self::HighestChapter,
            _ => Self::All,
        }
    }
}

impl std::fmt::Display for Duplicates {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::All => "Show every copy",
            Self::ByPriority => "By priority (the Source highest in the list)",
            Self::MostChapters => "Only the Source with the most chapters",
            Self::HighestChapter => "Only the Source with the highest chapter",
        })
    }
}

/// One of a merged manga's Sources.
#[derive(Clone, Debug, PartialEq)]
pub struct MergeSource {
    pub ref_id: i64,
    /// `None`: the manga isn't here (it was deleted, or hasn't arrived).
    pub manga_id: Option<i64>,
    pub source: i64,
    pub url: String,
    pub title: String,
    /// Its title, cover and details are the merged manga's.
    pub info: bool,
    /// Checked for new chapters.
    pub updates: bool,
    pub priority: i64,
    /// Komikku's "download new chapters": kept for the phone, Inkreel has no such thing.
    pub downloads: bool,
    pub in_library: bool,
    pub chapters: i64,
}

/// What [`ProfileStore::merge_manga`] did; each carries the merged manga's id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Merged {
    New(i64),
    Added(i64),
    Already(i64),
}

impl Merged {
    pub fn id(self) -> i64 {
        match self {
            Merged::New(id) | Merged::Added(id) | Merged::Already(id) => id,
        }
    }
}

struct Row {
    id: i64,
    source: i64,
    url: String,
    favorite: bool,
}

impl ProfileStore {
    fn merge_row(&self, id: i64) -> Result<Row> {
        self.db
            .query_row("SELECT id, source, url, favorite FROM manga WHERE id = ?1", [id], |r| {
                Ok(Row { id: r.get(0)?, source: r.get(1)?, url: r.get(2)?, favorite: r.get(3)? })
            })
            .optional()?
            .ok_or_else(|| Error::Merge("That manga is no longer here".into()))
    }

    fn shown_title(&self, id: i64) -> String {
        self.db
            .query_row(
                "SELECT COALESCE(e.title, m.title) FROM manga m LEFT JOIN manga_edit e ON e.manga_id = m.id WHERE m.id = ?1",
                [id],
                |r| r.get(0),
            )
            .unwrap_or_default()
    }

    pub fn is_merged(&self, manga_id: i64) -> Result<bool> {
        Ok(self.db.query_row("SELECT source FROM manga WHERE id = ?1", [manga_id], |r| r.get::<_, i64>(0)).optional()? == Some(MERGED_SOURCE))
    }

    /// The merged manga in the Library that this manga is a Source of (the oldest, should the
    /// phone have put it in two).
    pub fn merged_for(&self, manga_id: i64) -> Result<Option<i64>> {
        Ok(self
            .db
            .query_row(
                "SELECT r.merge_id FROM merged r JOIN manga mm ON mm.id = r.merge_id
                 WHERE r.manga_id = ?1 AND r.manga_source != ?2 AND mm.favorite = 1
                 ORDER BY mm.date_added, mm.id LIMIT 1",
                params![manga_id, MERGED_SOURCE],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Merge `other` with `into`: a plain manga (a merged manga is made of the two) or a merged
    /// manga (`other` becomes one more of its Sources). As Komikku's `SmartSearchMerge`, and:
    /// `other` is put in the Library when it isn't in it (Sync only carries Library manga), and
    /// a merge made here handles duplicates by priority.
    pub fn merge_manga(&self, into: i64, other: i64) -> Result<Merged> {
        if into == other {
            return Err(Error::Merge("That's the same manga".into()));
        }
        let tx = self.write_tx()?;
        // A Source of a merged manga stands for that merged manga.
        let into = match self.merged_for(into)? {
            Some(m) => m,
            None => into,
        };
        let (a, b) = (self.merge_row(into)?, self.merge_row(other)?);
        if a.id == b.id {
            return Err(Error::Merge("That's the same manga".into()));
        }
        if b.source == MERGED_SOURCE {
            return Err(Error::Merge("A merged manga can't be merged into another".into()));
        }
        if a.source == 0 || b.source == 0 {
            return Err(Error::Merge("Local Library items can't be merged".into()));
        }
        if let Some(elsewhere) = self.merged_for(b.id)?
            && elsewhere != a.id
            && !(a.source != MERGED_SOURCE && self.find_manga(MERGED_SOURCE, &a.url)? == Some(elsewhere))
        {
            return Err(Error::Merge(format!("Already part of {}", self.shown_title(elsewhere))));
        }

        let (merged, outcome) = if a.source == MERGED_SOURCE {
            if self.reference(a.id, b.source, &b.url)?.is_some() {
                return Ok(Merged::Already(a.id));
            }
            (a.id, Merged::Added(a.id))
        } else {
            // Komikku's rule for a merged manga already at this address: in the Library it's
            // reused; out of it, it's dropped and made afresh.
            let old: Option<(i64, bool)> = self
                .db
                .query_row("SELECT id, favorite FROM manga WHERE source = ?1 AND url = ?2", params![MERGED_SOURCE, a.url], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })
                .optional()?;
            match old {
                Some((id, true)) => {
                    if self.reference(id, b.source, &b.url)?.is_some() && self.reference(id, a.source, &a.url)?.is_some() {
                        return Ok(Merged::Already(id));
                    }
                    let has_info: bool =
                        self.db.query_row("SELECT EXISTS (SELECT 1 FROM merged WHERE merge_id = ?1 AND info_manga = 1)", [id], |r| r.get(0))?;
                    self.add_reference(id, &a, !has_info, 0)?;
                    (id, Merged::Added(id))
                }
                other => {
                    if let Some((id, _)) = other {
                        self.db.execute("DELETE FROM manga WHERE id = ?1", [id])?;
                        self.remove_custom_covers(id);
                    }
                    let id = self.new_merged_manga(&a)?;
                    self.add_reference(id, &a, true, 0)?;
                    (id, Merged::New(id))
                }
            }
        };
        self.add_reference(merged, &b, false, 0)?;
        self.own_reference(merged)?;
        if matches!(outcome, Merged::New(_)) {
            self.db.execute(
                "UPDATE merged SET chapter_sort_mode = ?1 WHERE merge_id = ?2 AND manga_source = ?3",
                params![Duplicates::ByPriority as i64, merged, MERGED_SOURCE],
            )?;
        }
        // In the Library, in the merged manga's categories (it's hidden while merged).
        if !b.favorite {
            self.set_favorite(b.id, true)?;
            self.db.execute(
                "INSERT OR IGNORE INTO manga_category (manga_id, category_id) SELECT ?1, category_id FROM manga_category WHERE manga_id = ?2",
                params![b.id, merged],
            )?;
        }
        tx.commit()?;
        Ok(outcome)
    }

    fn reference(&self, merged: i64, source: i64, url: &str) -> Result<Option<i64>> {
        Ok(self
            .db
            .query_row("SELECT id FROM merged WHERE merge_id = ?1 AND manga_source = ?2 AND manga_url = ?3", params![merged, source, url], |r| r.get(0))
            .optional()?)
    }

    fn add_reference(&self, merged: i64, m: &Row, info: bool, priority: i64) -> Result<()> {
        self.db.execute(
            "INSERT OR IGNORE INTO merged (info_manga, get_chapter_updates, chapter_sort_mode, chapter_priority, download_chapters,
                                           merge_id, merge_url, manga_id, manga_url, manga_source)
             VALUES (?1, 1, 0, ?2, 1, ?3, (SELECT url FROM manga WHERE id = ?3), ?4, ?5, ?6)",
            params![info, priority, merged, m.id, m.url, m.source],
        )?;
        Ok(())
    }

    /// The merged manga's reference to itself (Komikku keeps the duplicates mode on it).
    fn own_reference(&self, merged: i64) -> Result<()> {
        self.db.execute(
            "INSERT OR IGNORE INTO merged (info_manga, get_chapter_updates, chapter_sort_mode, chapter_priority, download_chapters,
                                           merge_id, merge_url, manga_id, manga_url, manga_source)
             SELECT 0, 0, 0, -1, 0, id, url, id, url, ?2 FROM manga WHERE id = ?1",
            params![merged, MERGED_SOURCE],
        )?;
        Ok(())
    }

    /// A merged manga that looks like `a`: its details, the person's edits of it, its Reading
    /// Mode and chapter sort, its categories. In the Library.
    fn new_merged_manga(&self, a: &Row) -> Result<i64> {
        let now = now_millis();
        self.db.execute(
            "INSERT INTO manga (source, url, title, artist, author, description, genre, status, thumbnail_url, date_added,
                                favorite, favorite_modified_at, viewer_flags, chapter_flags, initialized)
             SELECT ?1, url, title, artist, author, description, genre, status, thumbnail_url, ?2, 1, ?2, viewer_flags, chapter_flags, 1
             FROM manga WHERE id = ?3",
            params![MERGED_SOURCE, now, a.id],
        )?;
        let id = self.db.last_insert_rowid();
        self.db.execute(
            "INSERT INTO manga_category (manga_id, category_id) SELECT ?1, category_id FROM manga_category WHERE manga_id = ?2",
            params![id, a.id],
        )?;
        self.db.execute(
            "INSERT INTO manga_edit (manga_id, title, author, artist, description, genre, status, cover_file, cover_url)
             SELECT ?1, title, author, artist, description, genre, status, cover_file, cover_url FROM manga_edit WHERE manga_id = ?2",
            params![id, a.id],
        )?;
        // The picked cover's picture, kept per manga.
        if let Some(cover) = self.manga_edit(a.id)?.cover {
            let (from, to) = (self.custom_cover_path(a.id, &cover), self.custom_cover_path(id, &cover));
            if from.is_file() {
                let _ = std::fs::copy(from, to);
            }
        }
        Ok(id)
    }

    /// A merged manga's Sources, in their order (the first wins a duplicate).
    pub fn merge_sources(&self, merged: i64) -> Result<Vec<MergeSource>> {
        let mut stmt = self.db.prepare(
            "SELECT r.id, m.id, r.manga_source, r.manga_url, COALESCE(e.title, m.title, ''), r.info_manga, r.get_chapter_updates,
                    r.chapter_priority, r.download_chapters, COALESCE(m.favorite, 0),
                    (SELECT COUNT(*) FROM chapter c WHERE c.manga_id = m.id)
             FROM merged r LEFT JOIN manga m ON m.id = r.manga_id LEFT JOIN manga_edit e ON e.manga_id = m.id
             WHERE r.merge_id = ?1 AND r.manga_source != ?2
             ORDER BY r.chapter_priority, r.id",
        )?;
        let rows = stmt.query_map(params![merged, MERGED_SOURCE], |r| {
            Ok(MergeSource {
                ref_id: r.get(0)?,
                manga_id: r.get(1)?,
                source: r.get(2)?,
                url: r.get(3)?,
                title: r.get(4)?,
                info: r.get(5)?,
                updates: r.get(6)?,
                priority: r.get(7)?,
                downloads: r.get(8)?,
                in_library: r.get(9)?,
                chapters: r.get(10)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn duplicates(&self, merged: i64) -> Result<Duplicates> {
        let n: Option<i64> = self
            .db
            .query_row("SELECT chapter_sort_mode FROM merged WHERE merge_id = ?1 AND manga_source = ?2", params![merged, MERGED_SOURCE], |r| r.get(0))
            .optional()?;
        Ok(Duplicates::from_i64(n.unwrap_or(0)))
    }

    pub fn set_duplicates(&self, merged: i64, mode: Duplicates) -> Result<()> {
        self.own_reference(merged)?;
        self.db.execute(
            "UPDATE merged SET chapter_sort_mode = ?1 WHERE merge_id = ?2 AND manga_source = ?3",
            params![mode as i64, merged, MERGED_SOURCE],
        )?;
        Ok(())
    }

    fn merged_of_reference(&self, ref_id: i64) -> Result<Option<i64>> {
        Ok(self.db.query_row("SELECT merge_id FROM merged WHERE id = ?1 AND manga_source != ?2", params![ref_id, MERGED_SOURCE], |r| r.get(0)).optional()?)
    }

    /// Move a Source up or down the order; nothing happens at an end.
    pub fn move_merge_source(&self, ref_id: i64, up: bool) -> Result<()> {
        let Some(merged) = self.merged_of_reference(ref_id)? else { return Ok(()) };
        let mut ids: Vec<i64> = self.merge_sources(merged)?.into_iter().map(|s| s.ref_id).collect();
        let Some(at) = ids.iter().position(|id| *id == ref_id) else { return Ok(()) };
        let to = if up { at.checked_sub(1) } else { (at + 1 < ids.len()).then_some(at + 1) };
        if let Some(to) = to {
            ids.swap(at, to);
        }
        let tx = self.write_tx()?;
        for (i, id) in ids.iter().enumerate() {
            tx.execute("UPDATE merged SET chapter_priority = ?1 WHERE id = ?2", params![i as i64, id])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Make this Source the Info Source: the merged manga shows its title, cover and details.
    pub fn set_merge_info(&self, ref_id: i64) -> Result<()> {
        let Some(merged) = self.merged_of_reference(ref_id)? else { return Ok(()) };
        let tx = self.write_tx()?;
        tx.execute("UPDATE merged SET info_manga = (id = ?1) WHERE merge_id = ?2", params![ref_id, merged])?;
        tx.commit()?;
        self.copy_merge_info(merged)
    }

    /// Bring the merged manga's details up to date with its Info Source's (after a Refresh).
    pub fn copy_merge_info(&self, merged: i64) -> Result<()> {
        self.db.execute(
            "UPDATE manga SET (title, artist, author, description, genre, status, thumbnail_url) =
               (SELECT s.title, s.artist, s.author, s.description, s.genre, s.status, s.thumbnail_url
                FROM merged r JOIN manga s ON s.id = r.manga_id
                WHERE r.merge_id = ?1 AND r.info_manga = 1 AND r.manga_source != ?2 LIMIT 1)
             WHERE id = ?1 AND EXISTS (SELECT 1 FROM merged r JOIN manga s ON s.id = r.manga_id
                                       WHERE r.merge_id = ?1 AND r.info_manga = 1 AND r.manga_source != ?2)",
            params![merged, MERGED_SOURCE],
        )?;
        Ok(())
    }

    pub fn set_merge_updates(&self, ref_id: i64, on: bool) -> Result<()> {
        self.db.execute("UPDATE merged SET get_chapter_updates = ?1 WHERE id = ?2 AND manga_source != ?3", params![on, ref_id, MERGED_SOURCE])?;
        Ok(())
    }

    /// Take a Source out of its merged manga. The manga itself is untouched. `false`: it's the
    /// last one, which stays (unmerge instead).
    pub fn remove_merge_source(&self, ref_id: i64) -> Result<bool> {
        let Some(merged) = self.merged_of_reference(ref_id)? else { return Ok(true) };
        let sources = self.merge_sources(merged)?;
        if sources.len() <= 1 {
            return Ok(false);
        }
        let was_info = sources.iter().any(|s| s.ref_id == ref_id && s.info);
        self.db.execute("DELETE FROM merged WHERE id = ?1", [ref_id])?;
        if was_info && let Some(next) = sources.iter().find(|s| s.ref_id != ref_id) {
            self.set_merge_info(next.ref_id)?;
        }
        Ok(true)
    }

    /// Undo a merge: the merged manga goes, with the edits and categories it was given; its
    /// Sources show in the Library again. If none of them is in the Library, the Info Source
    /// is put in it, in the merged manga's categories, so the manga doesn't vanish.
    pub fn unmerge(&self, merged: i64) -> Result<()> {
        if !self.is_merged(merged)? {
            return Ok(());
        }
        let sources = self.merge_sources(merged)?;
        let tx = self.write_tx()?;
        if !sources.iter().any(|s| s.in_library)
            && let Some(keep) = sources.iter().filter(|s| s.manga_id.is_some()).max_by_key(|s| s.info).and_then(|s| s.manga_id)
        {
            self.set_favorite(keep, true)?;
            self.db.execute(
                "INSERT OR IGNORE INTO manga_category (manga_id, category_id) SELECT ?1, category_id FROM manga_category WHERE manga_id = ?2",
                params![keep, merged],
            )?;
        }
        self.db.execute("DELETE FROM manga WHERE id = ?1", [merged])?;
        tx.commit()?;
        self.remove_custom_covers(merged);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DataDir, MangaEdit, Profiles, library::MangaDetails};

    pub(crate) fn store() -> (tempfile::TempDir, ProfileStore) {
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::new(dir.path().join("data"));
        let profiles = Profiles::open(data.clone()).unwrap();
        let p = profiles.create("A", None).unwrap();
        let store = ProfileStore::open(&data, p.id).unwrap();
        (dir, store)
    }

    /// A manga on `source`, in the Library or not.
    pub(crate) fn manga(store: &ProfileStore, source: i64, title: &str, favorite: bool) -> i64 {
        let id = store
            .upsert_manga(&MangaDetails {
                source,
                url: format!("/{source}/{title}"),
                title: title.to_owned(),
                author: Some(format!("author of {title}")),
                ..Default::default()
            })
            .unwrap();
        if favorite {
            store.set_favorite(id, true).unwrap();
        }
        id
    }

    /// (source, info, updates, mode, priority, downloads) of every reference, its own included.
    fn references(store: &ProfileStore, merged: i64) -> Vec<(i64, bool, bool, i64, i64, bool)> {
        let mut stmt = store
            .db
            .prepare("SELECT manga_source, info_manga, get_chapter_updates, chapter_sort_mode, chapter_priority, download_chapters FROM merged WHERE merge_id = ?1 ORDER BY id")
            .unwrap();
        stmt.query_map([merged], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))).unwrap().map(|r| r.unwrap()).collect()
    }

    fn titles(store: &ProfileStore, merged: i64) -> Vec<String> {
        store.merge_sources(merged).unwrap().into_iter().map(|s| s.title).collect()
    }

    #[test]
    fn merging_two_manga_makes_a_merged_one_like_komikkus() {
        let (_dir, store) = store();
        let cat = store.create_category("c").unwrap();
        let (a, b) = (manga(&store, 1, "A", true), manga(&store, 2, "B", false));
        store.set_manga_categories(a, &[cat]).unwrap();
        let Merged::New(m) = store.merge_manga(a, b).unwrap() else { panic!("a new merged manga") };

        let e = store.manga(m).unwrap().unwrap();
        assert_eq!((e.source, e.url.as_str(), e.title.as_str(), e.favorite), (MERGED_SOURCE, "/1/A", "A", true));
        assert_eq!(e.categories, [cat]);
        assert_eq!(e.author.as_deref(), Some("author of A"));
        assert!(store.is_merged(m).unwrap() && !store.is_merged(a).unwrap());
        // The original (info), the other, and itself with the mode: a merge made here goes by priority.
        assert_eq!(references(&store, m), [(1, true, true, 0, 0, true), (2, false, true, 0, 0, true), (MERGED_SOURCE, false, false, 1, -1, false)]);
        assert_eq!(store.duplicates(m).unwrap(), Duplicates::ByPriority);
        assert_eq!(titles(&store, m), ["A", "B"]);
        // B joined the Library, in A's category; A is as it was.
        let (a, b) = (store.manga(a).unwrap().unwrap(), store.manga(b).unwrap().unwrap());
        assert!(a.favorite && b.favorite);
        assert_eq!((a.categories, b.categories), (vec![cat], vec![cat]));
        assert_eq!(store.merged_for(a.id).unwrap(), Some(m));
        assert_eq!(store.merged_for(m).unwrap(), None, "its reference to itself doesn't make it its own Source");
    }

    #[test]
    fn merging_into_a_merged_manga_adds_a_source_once() {
        let (_dir, store) = store();
        let (a, b, c) = (manga(&store, 1, "A", true), manga(&store, 2, "B", true), manga(&store, 3, "C", false));
        let m = store.merge_manga(a, b).unwrap().id();
        assert_eq!(store.merge_manga(m, c).unwrap(), Merged::Added(m));
        assert_eq!(store.merge_manga(m, c).unwrap(), Merged::Already(m));
        // From one of its Sources' pages it's the same thing.
        assert_eq!(store.merge_manga(b, c).unwrap(), Merged::Already(m));
        assert_eq!(store.merge_manga(a, b).unwrap(), Merged::Already(m));
        assert_eq!(titles(&store, m), ["A", "B", "C"]);
        assert_eq!(references(&store, m).len(), 4);
        assert!(store.merge_manga(a, a).is_err());
        assert!(store.merge_manga(c, m).is_err(), "a merged manga isn't merged into another");
        let local = manga(&store, 0, "L", true);
        assert!(store.merge_manga(local, c).is_err());
    }

    #[test]
    fn a_source_of_another_merged_manga_is_refused() {
        let (_dir, store) = store();
        let (a, b, c, d) = (manga(&store, 1, "A", true), manga(&store, 2, "B", true), manga(&store, 3, "C", true), manga(&store, 4, "D", true));
        let m = store.merge_manga(a, b).unwrap().id();
        let _m2 = store.merge_manga(c, d).unwrap().id();
        let err = store.merge_manga(m, d).unwrap_err().to_string();
        assert_eq!(err, "Already part of C");
        assert_eq!(titles(&store, m), ["A", "B"]);
    }

    #[test]
    fn an_old_merged_manga_out_of_the_library_is_replaced_and_one_in_it_is_reused() {
        let (_dir, store) = store();
        let (a, b, c) = (manga(&store, 1, "A", true), manga(&store, 2, "B", true), manga(&store, 3, "C", true));
        let m = store.merge_manga(a, b).unwrap().id();
        // A is taken out of it; the merge lives on at A's address with B.
        let a_ref = store.merge_sources(m).unwrap()[0].ref_id;
        assert!(store.remove_merge_source(a_ref).unwrap());
        assert_eq!(store.merged_for(a).unwrap(), None);
        // In the Library: merging A again puts it back into that one.
        assert_eq!(store.merge_manga(a, c).unwrap(), Merged::Added(m));
        assert_eq!(titles(&store, m), ["B", "A", "C"]);
        // Out of the Library: it's dropped and a fresh one made.
        store.set_favorite(m, false).unwrap();
        let Merged::New(m2) = store.merge_manga(a, c).unwrap() else { panic!("a fresh one") };
        assert_eq!(titles(&store, m2), ["A", "C"], "B went with the old one");
        assert!(store.manga(m2).unwrap().unwrap().favorite);
        let merged_manga: i64 = store.db.query_row("SELECT COUNT(*) FROM manga WHERE source = ?1", [MERGED_SOURCE], |r| r.get(0)).unwrap();
        assert_eq!(merged_manga, 1);
    }

    #[test]
    fn as_edits_reading_mode_and_sort_come_along() {
        let (_dir, store) = store();
        let (a, b) = (manga(&store, 1, "A", true), manga(&store, 2, "B", true));
        store.set_manga_edit(a, &MangaEdit { title: Some("My A".into()), ..Default::default() }).unwrap();
        store.set_viewer_flags(a, Some(3)).unwrap();
        store.db.execute("UPDATE manga SET chapter_flags = 5 WHERE id = ?1", [a]).unwrap();
        let m = store.merge_manga(a, b).unwrap().id();
        let e = store.manga(m).unwrap().unwrap();
        assert_eq!((e.title.as_str(), e.source_title.as_str()), ("My A", "A"));
        let (viewer, chapter): (Option<i32>, i64) =
            store.db.query_row("SELECT viewer_flags, chapter_flags FROM manga WHERE id = ?1", [m], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((viewer, chapter), (Some(3), 5));
    }

    #[test]
    fn order_info_updates_and_removal() {
        let (_dir, store) = store();
        let (a, b, c) = (manga(&store, 1, "A", true), manga(&store, 2, "B", true), manga(&store, 3, "C", true));
        let m = store.merge_manga(a, b).unwrap().id();
        store.merge_manga(m, c).unwrap();
        let id = |title: &str| store.merge_sources(m).unwrap().into_iter().find(|s| s.title == title).unwrap().ref_id;

        store.move_merge_source(id("C"), true).unwrap();
        assert_eq!(titles(&store, m), ["A", "C", "B"]);
        store.move_merge_source(id("A"), true).unwrap(); // already first
        store.move_merge_source(id("A"), false).unwrap();
        assert_eq!(titles(&store, m), ["C", "A", "B"]);
        assert_eq!(store.merge_sources(m).unwrap().iter().map(|s| s.priority).collect::<Vec<_>>(), [0, 1, 2]);

        store.set_merge_info(id("B")).unwrap();
        let infos: Vec<bool> = store.merge_sources(m).unwrap().iter().map(|s| s.info).collect();
        assert_eq!(infos, [false, false, true], "one Info Source");
        let e = store.manga(m).unwrap().unwrap();
        assert_eq!((e.source_title.as_str(), e.author.as_deref(), e.url.as_str()), ("B", Some("author of B"), "/1/A"));

        store.set_merge_updates(id("C"), false).unwrap();
        assert!(!store.merge_sources(m).unwrap()[0].updates);

        // Removing the Info Source makes the first one left the Info Source.
        assert!(store.remove_merge_source(id("B")).unwrap());
        assert_eq!(titles(&store, m), ["C", "A"]);
        assert!(store.merge_sources(m).unwrap()[0].info);
        assert_eq!(store.manga(m).unwrap().unwrap().source_title, "C");
        assert!(store.manga(b).unwrap().unwrap().favorite, "the manga itself is untouched");
        assert!(store.remove_merge_source(id("A")).unwrap());
        assert!(!store.remove_merge_source(id("C")).unwrap(), "the last one stays");
        assert_eq!(titles(&store, m), ["C"]);

        store.set_duplicates(m, Duplicates::MostChapters).unwrap();
        assert_eq!(store.duplicates(m).unwrap(), Duplicates::MostChapters);
        assert_eq!(Duplicates::from_i64(9), Duplicates::All);
    }

    #[test]
    fn unmerge_puts_the_manga_back() {
        let (_dir, store) = store();
        let cat = store.create_category("c").unwrap();
        let (a, b) = (manga(&store, 1, "A", true), manga(&store, 2, "B", true));
        let m = store.merge_manga(a, b).unwrap().id();
        store.unmerge(m).unwrap();
        assert!(store.manga(m).unwrap().is_none());
        assert_eq!((store.merged_for(a).unwrap(), store.merged_for(b).unwrap()), (None, None));
        assert!(store.manga(a).unwrap().unwrap().favorite && store.manga(b).unwrap().unwrap().favorite);
        let left: i64 = store.db.query_row("SELECT COUNT(*) FROM merged", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0);

        // None of its Sources in the Library: the Info Source is put in it, in the merged manga's categories.
        let m = store.merge_manga(a, b).unwrap().id();
        store.set_manga_categories(m, &[cat]).unwrap();
        store.set_favorite(a, false).unwrap();
        store.set_favorite(b, false).unwrap();
        store.unmerge(m).unwrap();
        let (a, b) = (store.manga(a).unwrap().unwrap(), store.manga(b).unwrap().unwrap());
        assert!(a.favorite && !b.favorite);
        assert_eq!(a.categories, [cat]);
        // Not a merged manga: nothing happens.
        store.unmerge(a.id).unwrap();
        assert!(store.manga(a.id).unwrap().is_some());
    }

    #[test]
    fn merged_for_only_counts_merged_manga_in_the_library_and_picks_the_oldest() {
        let (_dir, store) = store();
        let (a, b, c) = (manga(&store, 1, "A", true), manga(&store, 2, "B", true), manga(&store, 3, "C", true));
        let m = store.merge_manga(a, b).unwrap().id();
        store.set_favorite(m, false).unwrap();
        assert_eq!(store.merged_for(b).unwrap(), None, "out of the Library, its Sources are plain manga again");
        store.set_favorite(m, true).unwrap();
        // As the phone could send it: B in a second merged manga too.
        let m2 = store.merge_manga(c, manga(&store, 4, "D", true)).unwrap().id();
        store.db.execute("UPDATE manga SET date_added = date_added + 1000 WHERE id = ?1", [m2]).unwrap();
        store
            .db
            .execute(
                "INSERT INTO merged (info_manga, get_chapter_updates, chapter_sort_mode, chapter_priority, download_chapters, merge_id, merge_url, manga_id, manga_url, manga_source)
                 VALUES (0, 1, 0, 0, 1, ?1, '/3/C', ?2, '/2/B', 2)",
                params![m2, b],
            )
            .unwrap();
        assert_eq!(store.merged_for(b).unwrap(), Some(m));
        // A reference whose manga is gone is still listed, without one.
        store.db.execute("DELETE FROM manga WHERE id = ?1", [a]).unwrap();
        let s = store.merge_sources(m).unwrap();
        assert_eq!((s[0].manga_id, s[0].source, s[0].url.as_str(), s[0].title.as_str()), (None, 1, "/1/A", ""));
    }
}
