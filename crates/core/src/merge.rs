//! Merged manga: one Library entry for the same manga on several Sources (Komikku's merged
//! manga, kept the way Komikku keeps them so Backups and Sync carry them).
//!
//! The merged manga is a `manga` row of its own under the made-up Source [`MERGED_SOURCE`], with
//! the address of the manga it started from. Table `merged` has one reference per Source, and
//! one to the merged manga itself, where the duplicates mode lives. It has no chapters of its
//! own: its list is its Sources' own chapters, gathered.

use std::collections::{HashMap, HashSet};

use rusqlite::{OptionalExtension, params};

use crate::{ChapterInfo, Error, Result, library::ProfileStore, now_millis};

/// A chapter's number, for telling copies apart; `None` when the Source gave none (the runner
/// says -1 then). Komikku's rule: 0 and up is a number, so a "chapter 0" on two Sources is one
/// chapter.
fn key(n: f64) -> Option<i64> {
    (n >= 0.0).then(|| (n * 1000.0).round() as i64)
}

/// Komikku's `MERGED_SOURCE_ID`.
pub const MERGED_SOURCE: i64 = 6969;

/// A merged manga has one identity, its first address. Komikku only ever adds Sources to a
/// merged manga it has, so a change it can't take is sent to the phone as a new issue of it at
/// `<first address>#inkreel-<n>` (see `sync::komikku`). No Source's address ends so; one that
/// ends in `#<digits>` is an address like any other.
const ISSUE_MARK: &str = "#inkreel-";

/// A merged manga's address on the phone: its identity, and which issue this is (0: the first).
pub(crate) fn issue_of(url: &str) -> (&str, u32) {
    match url.rsplit_once(ISSUE_MARK) {
        Some((first, n)) if !first.is_empty() && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => match n.parse() {
            Ok(n) => (first, n),
            Err(_) => (url, 0),
        },
        _ => (url, 0),
    }
}

/// The address of issue `n` of the merged manga `identity`.
pub(crate) fn issue_address(identity: &str, n: u32) -> String {
    if n == 0 { identity.to_owned() } else { format!("{identity}{ISSUE_MARK}{n}") }
}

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
    /// The Source's own title for it (what the runner is asked for), whatever it's edited to.
    pub source_title: String,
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

/// A merged manga already at the address a new merge would use, or the one merged into.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Earlier {
    /// The one merged into is out of the Library: it comes back to it, Sources and all.
    Back,
    /// In the Library: the merge goes into it.
    Reused,
    /// Out of the Library: it's deleted and made afresh; how many Sources go with it.
    Replaced(usize),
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

    /// The merged manga that this manga is a Source of, in the Library or not: it's one manga
    /// either way. Should the phone have put it in two, one in the Library, then the oldest.
    pub fn merged_for(&self, manga_id: i64) -> Result<Option<i64>> {
        Ok(self
            .db
            .query_row(
                "SELECT r.merge_id FROM merged r JOIN manga mm ON mm.id = r.merge_id
                 WHERE r.manga_id = ?1 AND r.manga_source != ?2
                 ORDER BY mm.favorite DESC, mm.date_added, mm.id LIMIT 1",
                params![manga_id, MERGED_SOURCE],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// The merged manga `other` is a Source of, when merging it with `into` can't take it from
    /// there (it can from an earlier merged manga at `into`'s address, which the merge replaces).
    pub fn merged_elsewhere(&self, into: i64, other: i64) -> Result<Option<i64>> {
        let into = self.merged_for(into)?.unwrap_or(into);
        let a = self.merge_row(into)?;
        let Some(elsewhere) = self.merged_for(other)?.filter(|&m| m != a.id) else { return Ok(None) };
        if a.source != MERGED_SOURCE && self.find_manga(MERGED_SOURCE, &a.url)? == Some(elsewhere) {
            return Ok(None);
        }
        Ok(Some(elsewhere))
    }

    /// What merging from this manga would meet: the merged manga it is (or is a Source of)
    /// out of the Library, or a merged manga made from it before.
    pub fn earlier_merge(&self, into: i64) -> Result<Option<Earlier>> {
        let a = self.merge_row(into)?;
        let merged = if a.source == MERGED_SOURCE { Some(a.id) } else { self.merged_for(into)? };
        if let Some(m) = merged {
            let back = !self.merge_row(m)?.favorite && !self.merge_sources(m)?.is_empty();
            return Ok(back.then_some(Earlier::Back));
        }
        let old: Option<(i64, bool)> = self
            .db
            .query_row("SELECT id, favorite FROM manga WHERE source = ?1 AND url = ?2", params![MERGED_SOURCE, a.url], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        Ok(match old {
            None => None,
            Some((id, favorite)) => match (self.merge_sources(id)?.len(), favorite) {
                // One that arrived bare is replaced without a word: there's nothing in it.
                (0, _) => None,
                (_, true) => Some(Earlier::Reused),
                (n, false) => Some(Earlier::Replaced(n)),
            },
        })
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
        if let Some(elsewhere) = self.merged_elsewhere(a.id, b.id)? {
            return Err(Error::Merge(format!("Already part of {}", self.shown_title(elsewhere))));
        }

        let (merged, outcome) = if a.source == MERGED_SOURCE {
            if self.reference(a.id, b.source, &b.url)?.is_some() {
                // Out of the Library, it comes back to it all the same.
                if !a.favorite {
                    self.put_in_library(a.id, true)?;
                    tx.commit()?;
                }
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
            // One that arrived without its Sources (an older sync or restore knew nothing of
            // them) is nothing to reuse: it's made afresh.
            let old = match old {
                Some((id, true)) if self.merge_sources(id)?.is_empty() => Some((id, false)),
                other => other,
            };
            match old {
                Some((id, true)) => {
                    if self.reference(id, b.source, &b.url)?.is_some() && self.reference(id, a.source, &a.url)?.is_some() {
                        return Ok(Merged::Already(id));
                    }
                    let has_info: bool =
                        self.db.query_row("SELECT EXISTS (SELECT 1 FROM merged WHERE merge_id = ?1 AND info_manga = 1)", [id], |r| r.get(0))?;
                    self.add_reference(id, &a, !has_info)?;
                    (id, Merged::Added(id))
                }
                other => {
                    if let Some((id, _)) = other {
                        self.db.execute("DELETE FROM manga WHERE id = ?1", [id])?;
                        // Now, not after the commit: the new one can have the same id.
                        self.remove_custom_covers(id);
                        self.remove_cached_cover(id);
                    }
                    let id = self.new_merged_manga(&a)?;
                    self.add_reference(id, &a, true)?;
                    (id, Merged::New(id))
                }
            }
        };
        self.add_reference(merged, &b, false)?;
        self.own_reference(merged)?;
        // One out of the Library comes back to it with its Sources.
        if a.source == MERGED_SOURCE && !a.favorite {
            self.put_in_library(merged, true)?;
        }
        if matches!(outcome, Merged::New(_)) {
            self.db.execute(
                "UPDATE merged SET chapter_sort_mode = ?1 WHERE merge_id = ?2 AND manga_source = ?3",
                params![Duplicates::ByPriority as i64, merged, MERGED_SOURCE],
            )?;
        }
        // In the Library, in the merged manga's categories (it's hidden while merged): Sync only
        // carries Library manga. The same for the manga merged from, should it not be in it.
        for m in [&a, &b] {
            if !m.favorite && m.source != MERGED_SOURCE {
                self.set_favorite(m.id, true)?;
                self.db.execute(
                    "INSERT OR IGNORE INTO manga_category (manga_id, category_id) SELECT ?1, category_id FROM manga_category WHERE manga_id = ?2",
                    params![m.id, merged],
                )?;
            }
        }
        tx.commit()?;
        Ok(outcome)
    }

    /// In the Library or out of it. A merged manga goes and comes back with its Sources: it's
    /// one manga, in the Library or not (its Sources open it, History shows it, Library Update
    /// checks them only while it's in the Library).
    pub fn set_in_library(&self, manga_id: i64, on: bool) -> Result<()> {
        let tx = self.write_tx()?;
        self.put_in_library(manga_id, on)?;
        tx.commit()?;
        Ok(())
    }

    /// [`Self::set_in_library`], in the caller's transaction.
    fn put_in_library(&self, manga_id: i64, on: bool) -> Result<()> {
        // The merged manga first: out of the Library, its Sources aren't checked any more.
        self.set_favorite(manga_id, on)?;
        if self.is_merged(manga_id)? {
            for id in self.merge_sources(manga_id)?.into_iter().filter_map(|s| s.manga_id) {
                self.set_favorite(id, on)?;
            }
        }
        Ok(())
    }

    fn reference(&self, merged: i64, source: i64, url: &str) -> Result<Option<i64>> {
        Ok(self
            .db
            .query_row("SELECT id FROM merged WHERE merge_id = ?1 AND manga_source = ?2 AND manga_url = ?3", params![merged, source, url], |r| r.get(0))
            .optional()?)
    }

    fn add_reference(&self, merged: i64, m: &Row, info: bool) -> Result<()> {
        self.db.execute(
            "INSERT OR IGNORE INTO merged (info_manga, get_chapter_updates, chapter_sort_mode, chapter_priority, download_chapters,
                                           merge_id, merge_url, manga_id, manga_url, manga_source)
             VALUES (?1, 1, 0,
                     -- Last in the order, with a number of its own: the order is the numbers
                     -- (see merge_sources), the same on every computer.
                     (SELECT COALESCE(MAX(chapter_priority) + 1, 0) FROM merged WHERE merge_id = ?2 AND manga_source != 6969),
                     1, ?2, (SELECT url FROM manga WHERE id = ?2), ?3, ?4, ?5)",
            params![info, merged, m.id, m.url, m.source],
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

    /// A merged manga's Sources, in their order (the first wins a duplicate): by priority, and
    /// equal ones (two computers each added one) by Source id and address, so every computer
    /// has the same order.
    pub fn merge_sources(&self, merged: i64) -> Result<Vec<MergeSource>> {
        let mut stmt = self.db.prepare(
            "SELECT r.id, m.id, r.manga_source, r.manga_url, COALESCE(e.title, m.title, ''), r.info_manga, r.get_chapter_updates,
                    r.chapter_priority, r.download_chapters, COALESCE(m.favorite, 0),
                    (SELECT COUNT(*) FROM chapter c WHERE c.manga_id = m.id), COALESCE(m.title, '')
             FROM merged r LEFT JOIN manga m ON m.id = r.manga_id LEFT JOIN manga_edit e ON e.manga_id = m.id
             WHERE r.merge_id = ?1 AND r.manga_source != ?2
             ORDER BY r.chapter_priority, r.manga_source, r.manga_url",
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
                source_title: r.get(11)?,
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
    /// Should it have none (the one it had left), the first Source becomes it.
    pub fn copy_merge_info(&self, merged: i64) -> Result<()> {
        let picture = |db: &rusqlite::Connection| -> Result<Option<String>> {
            Ok(db.query_row("SELECT thumbnail_url FROM manga WHERE id = ?1", [merged], |r| r.get(0)).optional()?.flatten())
        };
        let before = picture(&self.db)?;
        let sources = self.merge_sources(merged)?;
        if !sources.iter().any(|s| s.info)
            && let Some(first) = sources.iter().find(|s| s.manga_id.is_some()).or(sources.first())
        {
            self.db.execute("UPDATE merged SET info_manga = 1 WHERE id = ?1", [first.ref_id])?;
        }
        self.db.execute(
            "UPDATE manga SET (title, artist, author, description, genre, status, thumbnail_url) =
               (SELECT s.title, s.artist, s.author, s.description, s.genre, s.status, s.thumbnail_url
                FROM merged r JOIN manga s ON s.id = r.manga_id
                WHERE r.merge_id = ?1 AND r.info_manga = 1 AND r.manga_source != ?2 LIMIT 1)
             WHERE id = ?1 AND EXISTS (SELECT 1 FROM merged r JOIN manga s ON s.id = r.manga_id
                                       WHERE r.merge_id = ?1 AND r.info_manga = 1 AND r.manga_source != ?2)",
            params![merged, MERGED_SOURCE],
        )?;
        // Its cover is the Info Source's: a new picture is fetched again.
        if picture(&self.db)? != before {
            self.remove_cached_cover(merged);
        }
        Ok(())
    }

    /// The cover picture kept for `id` (the fetched one, not a picked one).
    pub(crate) fn remove_cached_cover(&self, id: i64) {
        let _ = std::fs::remove_file(self.covers_dir().join(format!("{id}.jpg")));
    }

    pub fn set_merge_updates(&self, ref_id: i64, on: bool) -> Result<()> {
        self.db.execute("UPDATE merged SET get_chapter_updates = ?1 WHERE id = ?2 AND manga_source != ?3", params![on, ref_id, MERGED_SOURCE])?;
        if !on {
            // No longer checked (unless by another merged manga), so it can't be failing to update.
            let manga: Option<i64> = self.db.query_row("SELECT manga_id FROM merged WHERE id = ?1", [ref_id], |r| r.get(0)).optional()?.flatten();
            if let Some(id) = manga {
                self.forget_failures_unchecked(Some(id))?;
            }
        }
        Ok(())
    }

    /// The Sources of every merged manga in the Library: (the Source's manga, the merged
    /// manga, whether it's checked for new chapters). A manga in two merged manga is listed
    /// once, under the older first, and checked if either says so.
    pub fn merged_update_sources(&self) -> Result<Vec<(i64, Vec<i64>, bool)>> {
        let mut stmt = self.db.prepare(
            "SELECT r.manga_id, r.merge_id, r.get_chapter_updates FROM merged r JOIN manga mm ON mm.id = r.merge_id
             WHERE r.manga_id IS NOT NULL AND r.manga_source != ?1 AND mm.favorite = 1
             ORDER BY mm.date_added, mm.id, r.chapter_priority, r.manga_source, r.manga_url",
        )?;
        let rows = stmt.query_map([MERGED_SOURCE], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        let mut out: Vec<(i64, Vec<i64>, bool)> = Vec::new();
        for row in rows {
            let (manga, merged, updates): (i64, i64, bool) = row?;
            match out.iter_mut().find(|x| x.0 == manga) {
                Some(first) => {
                    first.1.push(merged);
                    first.2 |= updates;
                }
                None => out.push((manga, vec![merged], updates)),
            }
        }
        Ok(out)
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
    /// Sources show in the Library again. If the merged manga was in the Library and none of
    /// them is, the Info Source is put in it, in the merged manga's categories, so the manga
    /// doesn't vanish.
    pub fn unmerge(&self, merged: i64) -> Result<()> {
        if !self.is_merged(merged)? {
            return Ok(());
        }
        let sources = self.merge_sources(merged)?;
        let tx = self.write_tx()?;
        self.take_apart(merged, &sources)?;
        tx.commit()?;
        self.remove_custom_covers(merged);
        Ok(())
    }

    /// Unmerge's work, in the caller's transaction; `sources`: the Sources it had (Sync passes
    /// the ones it has just removed). The custom cover files are the caller's to remove.
    pub(crate) fn take_apart(&self, merged: i64, sources: &[MergeSource]) -> Result<()> {
        let in_library = |s: &MergeSource| -> Result<bool> {
            let Some(id) = s.manga_id else { return Ok(false) };
            Ok(self.db.query_row("SELECT favorite FROM manga WHERE id = ?1", [id], |r| r.get(0)).optional()?.unwrap_or(false))
        };
        // (Sync applies the merged manga's Library state first: one taken out of it elsewhere
        // before it was unmerged is out of it here too.)
        let was_in: bool = self.db.query_row("SELECT favorite FROM manga WHERE id = ?1", [merged], |r| r.get(0)).optional()?.unwrap_or(false);
        let mut any_in = false;
        for s in sources {
            any_in |= in_library(s)?;
        }
        if was_in && !any_in && let Some(keep) = sources.iter().filter(|s| s.manga_id.is_some()).max_by_key(|s| s.info).and_then(|s| s.manga_id) {
            self.set_favorite(keep, true)?;
            self.db.execute(
                "INSERT OR IGNORE INTO manga_category (manga_id, category_id) SELECT ?1, category_id FROM manga_category WHERE manga_id = ?2",
                params![keep, merged],
            )?;
        }
        // The row stays, out of the Library and empty: that is how Sync tells the other
        // computers (a manga that vanished would say nothing). Merging again starts afresh.
        self.db.execute("DELETE FROM merged WHERE merge_id = ?1", [merged])?;
        self.db.execute("DELETE FROM manga_category WHERE manga_id = ?1", [merged])?;
        self.db.execute("DELETE FROM manga_edit WHERE manga_id = ?1", [merged])?;
        self.set_favorite(merged, false)?;
        Ok(())
    }
}

/// A merged manga's one chapter list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gathered {
    /// The list as shown, newest first by chapter number. A chapter here is read (or
    /// bookmarked) when it or a hidden copy of it is; `source_order` is its place in this list.
    pub shown: Vec<ChapterInfo>,
    /// The copies hidden behind a shown chapter (same chapter number, another of the Sources).
    pub copies: HashMap<i64, Vec<ChapterInfo>>,
}

/// Gather the Sources' chapter lists into one. `lists`: each Source's (place in the order,
/// reference id, chapters); a lower place comes first, the reference id settles a tie.
///
/// By priority is Komikku's rule exactly: going through the Sources in order, a chapter with
/// a recognised number is skipped when a Source before it already gave that number. So two
/// scanlators' versions on one Source both stay, and chapters without a number are all shown.
pub fn gather(mut lists: Vec<(i64, i64, Vec<ChapterInfo>)>, mode: Duplicates) -> Gathered {
    lists.sort_by_key(|(priority, reference, _)| (*priority, *reference));
    let lists: Vec<Vec<ChapterInfo>> = lists.into_iter().map(|(_, _, l)| l).collect();
    let (mut shown, mut hidden): (Vec<ChapterInfo>, Vec<ChapterInfo>) = (Vec::new(), Vec::new());
    match mode {
        Duplicates::All => shown = lists.into_iter().flatten().collect(),
        Duplicates::ByPriority => {
            for list in lists {
                // Numbers the Sources before this one gave.
                let taken: HashSet<i64> = shown.iter().filter_map(|c| key(c.chapter_number)).collect();
                for c in list {
                    if key(c.chapter_number).is_some_and(|k| taken.contains(&k)) { hidden.push(c) } else { shown.push(c) }
                }
            }
        }
        Duplicates::MostChapters | Duplicates::HighestChapter => {
            let score = |l: &Vec<ChapterInfo>| match mode {
                Duplicates::MostChapters => l.len() as f64,
                _ => l.iter().map(|c| c.chapter_number).fold(f64::MIN, f64::max),
            };
            // The first of the best, in the Sources' order.
            let mut best: Option<(usize, f64)> = None;
            for (i, l) in lists.iter().enumerate() {
                if !l.is_empty() && best.is_none_or(|(_, s)| score(l) > s) {
                    best = Some((i, score(l)));
                }
            }
            for (i, l) in lists.into_iter().enumerate() {
                if Some(i) == best.map(|(b, _)| b) { shown = l } else { hidden.extend(l) }
            }
        }
    }

    // Newest first by number. A chapter without one goes by its date among the numbered.
    let (mut numbered, mut rest): (Vec<ChapterInfo>, Vec<ChapterInfo>) = shown.into_iter().partition(|c| key(c.chapter_number).is_some());
    numbered.sort_by(|a, b| b.chapter_number.total_cmp(&a.chapter_number));
    rest.sort_by_key(|c| std::cmp::Reverse(c.date_upload));
    let mut shown = Vec::with_capacity(numbered.len() + rest.len());
    let mut rest = rest.into_iter().peekable();
    for c in numbered {
        while rest.peek().is_some_and(|r| r.date_upload > c.date_upload) {
            shown.extend(rest.next());
        }
        shown.push(c);
    }
    shown.extend(rest);

    // What was read on a hidden copy is read: every shown chapter of that number from
    // another manga stands for it (a Source can have two versions of one chapter).
    let mut copies: HashMap<i64, Vec<ChapterInfo>> = HashMap::new();
    for h in hidden {
        let Some(k) = key(h.chapter_number) else { continue };
        for s in shown.iter().filter(|s| s.manga_id != h.manga_id && key(s.chapter_number) == Some(k)) {
            copies.entry(s.id).or_default().push(h.clone());
        }
    }
    for (i, c) in shown.iter_mut().enumerate() {
        if let Some(l) = copies.get(&c.id) {
            c.read |= l.iter().any(|x| x.read);
            c.bookmark |= l.iter().any(|x| x.bookmark);
        }
        c.source_order = i as i64;
    }
    Gathered { shown, copies }
}

impl ProfileStore {
    /// A merged manga's chapter list: each Source's chapters without the scanlators that Source
    /// hides, then without the ones the merged manga hides, then duplicates handled.
    pub fn gathered(&self, merged: i64) -> Result<Gathered> {
        let own_hidden = self.excluded_scanlators(merged)?;
        let mut lists = Vec::new();
        for (place, s) in self.merge_sources(merged)?.into_iter().enumerate() {
            // A reference whose manga isn't here has nothing to show.
            let Some(id) = s.manga_id else { continue };
            let mut list = self.chapters_shown(id)?;
            if !own_hidden.is_empty() {
                list.retain(|c| c.scanlator.as_ref().is_none_or(|x| !own_hidden.contains(x)));
            }
            lists.push((place as i64, s.ref_id, list));
        }
        Ok(gather(lists, self.duplicates(merged)?))
    }

    /// The manga whose chapters are this manga's: a merged manga's Sources, else itself.
    pub fn chapter_owners(&self, manga_id: i64) -> Result<Vec<i64>> {
        if !self.is_merged(manga_id)? {
            return Ok(vec![manga_id]);
        }
        Ok(self.merge_sources(manga_id)?.into_iter().filter_map(|s| s.manga_id).collect())
    }

    /// Take a chapter's bookmark off on a merged manga's list: off its hidden copies too, or
    /// the row would still show it.
    pub fn clear_bookmark_with_copies(&self, merged: i64, chapter_id: i64) -> Result<()> {
        let g = self.gathered(merged)?;
        for id in std::iter::once(chapter_id).chain(g.copies.get(&chapter_id).into_iter().flatten().map(|c| c.id)) {
            self.set_bookmark(id, false)?;
        }
        Ok(())
    }

    /// Mark chapters of a merged manga's list read or unread, and the copies hidden behind
    /// them with them, so a change of order doesn't bring them back as unread.
    pub fn set_chapters_read_with_copies(&self, merged: i64, chapter_ids: &[i64], read: bool) -> Result<()> {
        let g = self.gathered(merged)?;
        let mut ids = chapter_ids.to_vec();
        for id in chapter_ids {
            ids.extend(g.copies.get(id).into_iter().flatten().map(|c| c.id));
        }
        self.set_chapters_read(&ids, read)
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
        // The original (info), the other, and itself with the mode: a merge made here goes by
        // priority. Each Source has a number of its own (Komikku gives them all 0).
        assert_eq!(references(&store, m), [(1, true, true, 0, 0, true), (2, false, true, 0, 1, true), (MERGED_SOURCE, false, false, 1, -1, false)]);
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
        // Merged from a manga that isn't in the Library: it joins it too.
        let (x, y) = (manga(&store, 7, "X", false), manga(&store, 8, "Y", false));
        store.merge_manga(x, y).unwrap();
        assert!(store.manga(x).unwrap().unwrap().favorite && store.manga(y).unwrap().unwrap().favorite);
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
        // Out of the Library with A in it: it's still A's merged manga, and comes back.
        store.set_in_library(m, false).unwrap();
        assert_eq!(store.merge_manga(a, c).unwrap(), Merged::Already(m));
        assert!(store.manga(m).unwrap().unwrap().favorite && store.manga(b).unwrap().unwrap().favorite);
        // Out of the Library with A taken out of it: it's dropped and a fresh one made.
        let a_ref = store.merge_sources(m).unwrap().into_iter().find(|s| s.manga_id == Some(a)).unwrap().ref_id;
        assert!(store.remove_merge_source(a_ref).unwrap());
        store.set_in_library(m, false).unwrap();
        assert_eq!(store.earlier_merge(a).unwrap(), Some(Earlier::Replaced(2)));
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
    fn unmerge_leaves_the_merged_manga_out_of_the_library_without_sources() {
        let (_dir, store) = store();
        let cat = store.create_category("c").unwrap();
        let (a, b) = (manga(&store, 1, "A", true), manga(&store, 2, "B", true));
        let m = store.merge_manga(a, b).unwrap().id();
        store.set_manga_categories(m, &[cat]).unwrap();
        store.db.execute("INSERT INTO manga_edit (manga_id, title) VALUES (?1, 'Mine')", [m]).unwrap();
        store.unmerge(m).unwrap();
        // It stays, out of the Library and empty: that is what Sync tells the other computers.
        assert_eq!(store.find_manga(MERGED_SOURCE, "/1/A").unwrap(), Some(m));
        let e = store.manga(m).unwrap().unwrap();
        assert!(!e.favorite && e.categories.is_empty());
        assert_eq!(e.title, "A", "its edits went with it");
        assert!(store.merge_sources(m).unwrap().is_empty());
        let mut ids: Vec<i64> = store.library().unwrap().iter().map(|x| x.id).collect();
        ids.sort_unstable();
        assert_eq!(ids, [a, b]);
        assert!(crate::backup::create(&store).unwrap().manga.iter().all(|x| x.source != Some(6969)));
        // Merged again: a fresh one.
        let again = store.merge_manga(a, b).unwrap();
        assert!(matches!(again, Merged::New(_)), "{again:?}");
        assert_eq!(store.duplicates(again.id()).unwrap(), Duplicates::ByPriority);
        assert_eq!(titles(&store, again.id()), ["A", "B"]);
    }

    #[test]
    fn unmerge_puts_the_manga_back() {
        let (_dir, store) = store();
        let cat = store.create_category("c").unwrap();
        let (a, b) = (manga(&store, 1, "A", true), manga(&store, 2, "B", true));
        let m = store.merge_manga(a, b).unwrap().id();
        store.unmerge(m).unwrap();
        assert!(!store.manga(m).unwrap().unwrap().favorite);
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
    fn merged_for_prefers_one_in_the_library_then_the_oldest() {
        let (_dir, store) = store();
        let (a, b, c) = (manga(&store, 1, "A", true), manga(&store, 2, "B", true), manga(&store, 3, "C", true));
        let m = store.merge_manga(a, b).unwrap().id();
        store.set_favorite(m, false).unwrap();
        assert_eq!(store.merged_for(b).unwrap(), Some(m), "out of the Library, it's still what its Sources stand for");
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
        store.set_favorite(m, false).unwrap();
        assert_eq!(store.merged_for(b).unwrap(), Some(m2), "the one in the Library");
        store.set_favorite(m, true).unwrap();
        // A reference whose manga is gone is still listed, without one.
        store.db.execute("DELETE FROM manga WHERE id = ?1", [a]).unwrap();
        let s = store.merge_sources(m).unwrap();
        assert_eq!((s[0].manga_id, s[0].source, s[0].url.as_str(), s[0].title.as_str()), (None, 1, "/1/A", ""));
    }

    // ---- out of the Library: still one manga ----------------------------------------------

    #[test]
    fn a_merged_manga_out_of_the_library_is_one_manga_still() {
        let (_dir, store) = store();
        let (a, b) = (manga(&store, 1, "A", true), manga(&store, 2, "B", true));
        let m = store.merge_manga(a, b).unwrap().id();
        store.set_manga_edit(m, &MangaEdit { title: Some("Mine".into()), ..Default::default() }).unwrap();
        store.set_in_library(m, false).unwrap();
        let fav = |id| store.manga(id).unwrap().unwrap().favorite;
        assert!(!fav(m) && !fav(a) && !fav(b), "its Sources go with it");
        assert!(store.library().unwrap().is_empty());
        assert_eq!((store.merged_for(a).unwrap(), store.merged_for(b).unwrap()), (Some(m), Some(m)), "its Sources still stand for it");
        store.set_in_library(m, true).unwrap();
        assert!(fav(m) && fav(a) && fav(b), "and come back with it");
        assert_eq!(store.library().unwrap().iter().map(|e| e.id).collect::<Vec<_>>(), [m]);
        assert_eq!(store.manga_edit(m).unwrap().title.as_deref(), Some("Mine"));
        assert_eq!(store.merge_sources(m).unwrap().len(), 2);
        // Out of the Library on the phone only (Komikku leaves its Sources in it): they don't
        // show on their own here.
        store.set_favorite(m, false).unwrap();
        assert!(store.library().unwrap().is_empty());
        assert_eq!(store.merged_sources().unwrap(), [a, b].into());
        // A plain manga is only itself.
        let c = manga(&store, 3, "C", true);
        store.set_in_library(c, false).unwrap();
        assert!(!fav(c) && fav(a));
    }

    #[test]
    fn merging_with_a_source_of_a_merged_manga_out_of_the_library_brings_it_back() {
        let (_dir, store) = store();
        let (a, b, c) = (manga(&store, 1, "A", true), manga(&store, 2, "B", true), manga(&store, 3, "C", false));
        let m = store.merge_manga(a, b).unwrap().id();
        store.set_in_library(m, false).unwrap();
        assert_eq!(store.earlier_merge(b).unwrap(), Some(Earlier::Back));
        assert_eq!(store.earlier_merge(m).unwrap(), Some(Earlier::Back));
        assert_eq!(store.merge_manga(b, c).unwrap(), Merged::Added(m));
        let fav = |id| store.manga(id).unwrap().unwrap().favorite;
        assert!(fav(m) && fav(a) && fav(b) && fav(c));
        assert_eq!(store.merge_sources(m).unwrap().len(), 3);
        assert_eq!(store.earlier_merge(b).unwrap(), None);
    }

    #[test]
    fn unmerging_a_merged_manga_out_of_the_library_leaves_its_sources_out() {
        let (_dir, store) = store();
        let (a, b) = (manga(&store, 1, "A", true), manga(&store, 2, "B", true));
        let m = store.merge_manga(a, b).unwrap().id();
        store.set_in_library(m, false).unwrap();
        store.unmerge(m).unwrap();
        assert!(store.library().unwrap().is_empty(), "nothing was in the Library to vanish");
        assert_eq!(store.merged_for(a).unwrap(), None);
    }

    #[test]
    fn history_and_failures_of_a_merged_manga_out_of_the_library() {
        let (_dir, store) = store();
        let (a, b) = (manga(&store, 1, "A", true), manga(&store, 2, "B", true));
        store.sync_chapters(a, &[crate::library::SourceChapter { url: "/a/1".into(), name: "1".into(), chapter_number: 1.0, ..Default::default() }]).unwrap();
        let m = store.merge_manga(a, b).unwrap().id();
        let ch = store.chapters(a).unwrap()[0].id;
        store.record_progress(ch, 3, false, 1000).unwrap();
        store.record_update_failure(b, "HTTP error 404").unwrap();
        store.set_in_library(m, false).unwrap();
        // History shows the merged manga, not its Source, so it opens it.
        assert_eq!(store.recent(10).unwrap().into_iter().map(|(e, _)| e.id).collect::<Vec<_>>(), [m]);
        assert_eq!(store.history(10).unwrap().into_iter().map(|h| h.manga_id).collect::<Vec<_>>(), [m]);
        assert_eq!(store.reading_time_by_manga().unwrap().into_iter().map(|r| r.0).collect::<Vec<_>>(), [m]);
        // Not checked any more: no failures for it.
        store.record_update_failure(b, "HTTP error 404").unwrap();
        assert!(store.update_failures().unwrap().is_empty());
        // Its Sources left in the Library (by the phone): still not checked for it.
        store.set_favorite(a, true).unwrap();
        store.record_update_failure(a, "HTTP error 404").unwrap();
        assert!(store.update_failures().unwrap().is_empty());
        store.forget_unchecked_update_failures().unwrap();
        assert!(store.update_failures().unwrap().is_empty());
    }

    #[test]
    fn a_new_info_source_picture_drops_the_cached_cover() {
        let (_dir, store) = store();
        let pic = |id: i64, url: &str| {
            store.db.execute("UPDATE manga SET thumbnail_url = ?1 WHERE id = ?2", params![url, id]).unwrap();
        };
        let (a, b) = (manga(&store, 1, "A", true), manga(&store, 2, "B", true));
        pic(a, "https://a/cover.jpg");
        pic(b, "https://b/cover.jpg");
        let m = store.merge_manga(a, b).unwrap().id();
        let cached = store.covers_dir().join(format!("{m}.jpg"));
        std::fs::create_dir_all(cached.parent().unwrap()).unwrap();
        std::fs::write(&cached, b"jpg").unwrap();
        // The same picture: kept.
        store.copy_merge_info(m).unwrap();
        assert!(cached.is_file());
        // Another Info Source with another picture (set here, by migrating, or by Sync): fetched again.
        let b_ref = store.merge_sources(m).unwrap()[1].ref_id;
        store.set_merge_info(b_ref).unwrap();
        assert!(!cached.is_file());
        // A merged manga made afresh where an old one was (the id can be the same): no old picture.
        std::fs::write(&cached, b"jpg").unwrap();
        store.unmerge(m).unwrap();
        store.set_favorite(m, false).unwrap();
        let c = manga(&store, 3, "C", true);
        let Merged::New(m2) = store.merge_manga(a, c).unwrap() else { panic!("a fresh one") };
        assert!(!store.covers_dir().join(format!("{m2}.jpg")).is_file() && !cached.is_file());
    }

    #[test]
    fn a_sources_update_failure_follows_whether_its_checked() {
        let (_dir, store) = store();
        let (a, b) = (manga(&store, 1, "A", true), manga(&store, 2, "B", true));
        let m = store.merge_manga(a, b).unwrap().id();
        let listed = || store.update_failures().unwrap().into_iter().map(|f| f.manga_id).collect::<Vec<_>>();
        store.record_update_failure(b, "HTTP error 404").unwrap();
        // Out of the Library itself, it's still checked for the merged manga: its failure stays.
        store.set_favorite(b, false).unwrap();
        assert_eq!(listed(), [b]);
        store.forget_unchecked_update_failures().unwrap();
        assert_eq!(listed(), [b]);
        // With "Check for new chapters" off it isn't checked.
        let b_ref = store.merge_sources(m).unwrap()[1].ref_id;
        store.set_merge_updates(b_ref, false).unwrap();
        store.record_update_failure(b, "HTTP error 404").unwrap();
        assert!(listed().is_empty());
        store.forget_unchecked_update_failures().unwrap();
        store.set_merge_updates(b_ref, true).unwrap();
        assert!(listed().is_empty());
    }

    // ---- one chapter list -------------------------------------------------------------------

    use crate::library::SourceChapter;

    /// Give a manga chapters: (number, scanlator), newest first. -1 = no recognised number.
    fn chapters(store: &ProfileStore, manga: i64, list: &[(f64, &str)]) {
        let list: Vec<SourceChapter> = list
            .iter()
            .enumerate()
            .map(|(i, (n, scan))| SourceChapter {
                url: format!("/{manga}/{n}/{scan}"),
                name: format!("{manga}:{n}{scan}"),
                scanlator: (!scan.is_empty()).then(|| scan.to_string()),
                date_upload: if *n < 0.0 { 3500 } else { (*n * 1000.0) as i64 },
                chapter_number: *n,
                source_order: i as i64,
            })
            .collect();
        store.sync_chapters(manga, &list).unwrap();
    }

    fn names(list: &[ChapterInfo]) -> Vec<&str> {
        list.iter().map(|c| c.name.as_str()).collect()
    }

    fn chapter(store: &ProfileStore, manga: i64, name: &str) -> ChapterInfo {
        store.chapters(manga).unwrap().into_iter().find(|c| c.name == name).unwrap()
    }

    /// A (source 1): 3 by x, 3 by y, 2, 1. B (source 2): 4, 3, and one without a number.
    fn two(store: &ProfileStore) -> (i64, i64, i64) {
        let (a, b) = (manga(store, 1, "A", true), manga(store, 2, "B", true));
        chapters(store, a, &[(3.0, "x"), (3.0, "y"), (2.0, ""), (1.0, "")]);
        chapters(store, b, &[(4.0, ""), (-1.0, ""), (3.0, "")]);
        let m = store.merge_manga(a, b).unwrap().id();
        (m, a, b)
    }

    #[test]
    fn by_priority_skips_a_number_an_earlier_source_gave() {
        let (_dir, store) = store();
        let (m, a, b) = two(&store);
        let g = store.gathered(m).unwrap();
        // Newest first; A's two versions of 3 both stay, B's 3 is behind them; the chapter
        // without a number (dated between 3 and 4) is kept.
        assert_eq!(names(&g.shown), [format!("{b}:4"), format!("{b}:-1"), format!("{a}:3x"), format!("{a}:3y"), format!("{a}:2"), format!("{a}:1")]);
        assert_eq!(g.shown.iter().map(|c| c.source_order).collect::<Vec<_>>(), [0, 1, 2, 3, 4, 5]);
        let a3 = chapter(&store, a, &format!("{a}:3x")).id;
        // B's 3 is behind both of A's versions of it.
        assert_eq!(names(&g.copies[&a3]), [format!("{b}:3")]);
        assert_eq!(g.copies.len(), 2);
        assert_eq!(store.chapters_shown(m).unwrap(), g.shown);
        assert!(g.shown.iter().all(|c| c.manga_id == a || c.manga_id == b), "each chapter stays its own manga's");

        // B first: its 3 is shown once, A's two are behind it, A fills in 2 and 1.
        let b_ref = store.merge_sources(m).unwrap()[1].ref_id;
        store.move_merge_source(b_ref, true).unwrap();
        let g = store.gathered(m).unwrap();
        assert_eq!(names(&g.shown), [format!("{b}:4"), format!("{b}:-1"), format!("{b}:3"), format!("{a}:2"), format!("{a}:1")]);
        assert_eq!(g.copies[&chapter(&store, b, &format!("{b}:3")).id].len(), 2);
    }

    #[test]
    fn the_other_modes() {
        let (_dir, store) = store();
        let (m, a, b) = two(&store);
        store.set_duplicates(m, Duplicates::All).unwrap();
        let g = store.gathered(m).unwrap();
        assert_eq!(g.shown.len(), 7);
        assert!(g.copies.is_empty());
        store.set_duplicates(m, Duplicates::MostChapters).unwrap();
        assert!(store.gathered(m).unwrap().shown.iter().all(|c| c.manga_id == a));
        assert_eq!(store.gathered(m).unwrap().shown.len(), 4);
        store.set_duplicates(m, Duplicates::HighestChapter).unwrap();
        let g = store.gathered(m).unwrap();
        assert!(g.shown.iter().all(|c| c.manga_id == b));
        assert_eq!(g.copies[&chapter(&store, b, &format!("{b}:3")).id].len(), 2, "A's 3s are behind B's");
        // Nothing to gather: an empty list, not a panic.
        assert_eq!(gather(Vec::new(), Duplicates::MostChapters), Gathered::default());
        assert_eq!(gather(vec![(0, 1, Vec::new())], Duplicates::HighestChapter), Gathered::default());
    }

    #[test]
    fn read_on_a_hidden_copy_counts_as_read() {
        let (_dir, store) = store();
        let (m, a, b) = two(&store);
        let (a3, b3) = (chapter(&store, a, &format!("{a}:3x")).id, chapter(&store, b, &format!("{b}:3")).id);
        assert_eq!(store.manga(m).unwrap().unwrap().unread_chapters, 6);
        // Read on B (on the phone, say), where it's hidden here.
        store.set_chapters_read(&[b3], true).unwrap();
        let shown = store.chapters_shown(m).unwrap();
        assert!(shown.iter().find(|c| c.id == a3).unwrap().read);
        let e = store.manga(m).unwrap().unwrap();
        assert_eq!((e.total_chapters, e.unread_chapters, e.started), (6, 4, true), "both of A's versions of 3 count as read");
        // Marking the shown one unread clears the copy too, and read marks it.
        store.set_chapters_read_with_copies(m, &[a3], false).unwrap();
        assert!(!chapter(&store, b, &format!("{b}:3")).read);
        assert_eq!(store.manga(m).unwrap().unwrap().unread_chapters, 6);
        store.set_chapters_read_with_copies(m, &[a3], true).unwrap();
        assert!(chapter(&store, b, &format!("{b}:3")).read && chapter(&store, a, &format!("{a}:3x")).read);
        // After a change of order the chapter is still read.
        let b_ref = store.merge_sources(m).unwrap()[1].ref_id;
        store.move_merge_source(b_ref, true).unwrap();
        assert!(store.chapters_shown(m).unwrap().iter().find(|c| c.id == b3).unwrap().read);
    }

    #[test]
    fn the_library_shows_the_merged_manga_and_hides_its_sources() {
        let (_dir, store) = store();
        let (m, a, b) = two(&store);
        let other = manga(&store, 3, "Z", true);
        let ids = |l: Vec<crate::LibraryEntry>| l.into_iter().map(|e| e.id).collect::<Vec<_>>();
        assert_eq!(ids(store.library().unwrap()), [m, other]);
        assert_eq!(ids(store.library_all().unwrap()), [a, m, b, other]);
        let e = store.library().unwrap().into_iter().find(|e| e.id == m).unwrap();
        assert_eq!((e.total_chapters, e.unread_chapters, e.started, e.downloaded_chapters), (6, 6, false, 0));
        assert_eq!(store.chapter_owners(m).unwrap(), [a, b]);
        assert_eq!(store.chapter_owners(a).unwrap(), [a]);

        store.set_setting(crate::library::SHOW_MERGED_SOURCES_KEY, "1").unwrap();
        assert_eq!(store.library().unwrap().len(), 4);
        store.set_setting(crate::library::SHOW_MERGED_SOURCES_KEY, "0").unwrap();
        // Out of the Library (the phone left its Sources in it there): it still stands for them.
        store.set_favorite(m, false).unwrap();
        assert_eq!(ids(store.library().unwrap()), [other]);
    }

    #[test]
    fn history_and_reading_time_come_under_the_merged_manga() {
        let (_dir, store) = store();
        let (m, a, b) = two(&store);
        let other = manga(&store, 3, "Z", true);
        chapters(&store, other, &[(1.0, "")]);
        store.record_progress(chapter(&store, a, &format!("{a}:1")).id, 3, false, 1000).unwrap();
        store.record_progress(chapter(&store, other, &format!("{other}:1")).id, 1, false, 500).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(3));
        store.record_progress(chapter(&store, b, &format!("{b}:4")).id, 2, true, 2000).unwrap();

        let h = store.history(10).unwrap();
        assert_eq!(h.iter().map(|e| e.manga_id).collect::<Vec<_>>(), [m, other], "one line for the merged manga, newest first");
        assert_eq!((h[0].title.as_str(), h[0].chapter.as_ref().map(|c| c.manga_id)), ("A", Some(b)));
        assert_eq!(store.reading_time_by_manga().unwrap(), [(m, "A".to_owned(), 3000), (other, "Z".to_owned(), 500)]);
        let recent = store.recent(10).unwrap();
        assert_eq!(recent.iter().map(|(e, _)| e.id).collect::<Vec<_>>(), [m, other]);
        assert!(recent[0].0.last_read > 0 && recent[0].0.started);
        // Taking it off History covers every Source.
        store.remove_from_history(m).unwrap();
        assert_eq!(store.history(10).unwrap().iter().map(|e| e.manga_id).collect::<Vec<_>>(), [other]);
    }

    #[test]
    fn downloads_and_page_counts_cover_every_source() {
        let (dir, store) = store();
        let (m, a, b) = two(&store);
        let (a1, b4, b3) = (chapter(&store, a, &format!("{a}:1")).id, chapter(&store, b, &format!("{b}:4")).id, chapter(&store, b, &format!("{b}:3")).id);
        for id in [a1, b4, b3] {
            store.record_download(id, &dir.path().join(format!("{id}.cbz")), 10, 100).unwrap();
        }
        store.set_chapter_pages(b4, 20).unwrap();
        store.set_page_bookmark("chapter", a1, 2, true).unwrap();
        assert_eq!(store.downloaded_chapters(m).unwrap(), [a1, b4, b3].into_iter().collect());
        assert_eq!(store.chapter_page_counts(m).unwrap()[&b4], 20);
        assert_eq!(store.manga_page_bookmarks(m).unwrap().len(), 1);
        // b3 is a hidden copy: its Download shows on the chapter in front of it, counted once.
        assert_eq!(store.manga(m).unwrap().unwrap().downloaded_chapters, 3);
        assert_eq!(store.downloaded_chapters(a).unwrap(), [a1].into_iter().collect());
    }

    #[test]
    fn a_reference_without_its_manga_is_skipped() {
        let (_dir, store) = store();
        let (m, a, b) = two(&store);
        store.db.execute("DELETE FROM manga WHERE id = ?1", [a]).unwrap();
        let shown = store.chapters_shown(m).unwrap();
        assert_eq!(shown.len(), 3);
        assert!(shown.iter().all(|c| c.manga_id == b));
        assert_eq!(store.chapter_owners(m).unwrap(), [b]);
        assert_eq!(store.manga(m).unwrap().unwrap().total_chapters, 3);
        assert_eq!(store.merge_sources(m).unwrap().len(), 2, "still listed, so it can be removed");
    }

    #[test]
    fn hidden_scanlators_apply_before_duplicates() {
        let (_dir, store) = store();
        let (m, a, b) = two(&store);
        // A hides x itself; the merged manga hides y everywhere: B's 3 fills the gap.
        store.set_excluded_scanlators(a, &["x".to_owned()]).unwrap();
        store.set_excluded_scanlators(m, &["y".to_owned()]).unwrap();
        let g = store.gathered(m).unwrap();
        assert_eq!(names(&g.shown), [format!("{b}:4"), format!("{b}:-1"), format!("{b}:3"), format!("{a}:2"), format!("{a}:1")]);
        assert!(g.copies.is_empty());
    }

    // ---- Backups ----------------------------------------------------------------------------

    type Ref<'a> = (bool, bool, i32, i32, bool, &'a str, &'a str, i64);

    fn refs(m: &tachibk::BackupManga) -> Vec<Ref<'_>> {
        m.merged_manga_references
            .iter()
            .map(|r| (r.is_info_manga, r.get_chapter_updates, r.chapter_sort_mode, r.chapter_priority, r.download_chapters, r.merge_url.as_str(), r.manga_url.as_str(), r.manga_source_id))
            .collect()
    }

    /// A and B merged, B out of the Library, the mode "most chapters"; and its Backup.
    fn backed_up() -> (tempfile::TempDir, ProfileStore, i64, tachibk::Backup) {
        let (dir, store) = store();
        let (m, _a, b) = two(&store);
        store.set_favorite(b, false).unwrap();
        store.set_duplicates(m, Duplicates::MostChapters).unwrap();
        let backup = crate::backup::create(&store).unwrap();
        (dir, store, m, backup)
    }

    #[test]
    fn a_backup_carries_a_merged_manga_as_komikku_writes_it() {
        let (_dir, _store, _m, backup) = backed_up();
        let sources: Vec<i64> = backup.manga.iter().map(|m| m.source.unwrap_or(0)).collect();
        assert_eq!(sources, [1, 2, 6969], "the Source out of the Library is written too: Komikku drops a reference whose manga isn't in the file");
        let merged = &backup.manga[2];
        assert_eq!(merged.url.as_deref(), Some("/1/A"));
        assert!(merged.chapters.is_empty());
        assert_eq!(refs(merged), [
            (true, true, 0, 0, true, "/1/A", "/1/A", 1),
            (false, true, 0, 1, true, "/1/A", "/2/B", 2),
            (false, false, 2, -1, false, "/1/A", "/1/A", 6969),
        ]);
        assert!(backup.manga[..2].iter().all(|m| m.merged_manga_references.is_empty()));
    }

    #[test]
    fn a_backup_restores_a_merged_manga_into_an_empty_profile() {
        let (_dir, first, m, backup) = backed_up();
        let (_dir2, second) = store();
        let report = crate::backup::restore(&second, &backup).unwrap();
        assert_eq!(report.merged_added, 1);
        let got = second.find_manga(MERGED_SOURCE, "/1/A").unwrap().expect("the merged manga");
        assert_eq!(titles(&second, got), ["A", "B"]);
        assert_eq!(second.duplicates(got).unwrap(), Duplicates::MostChapters);
        let list = |s: &ProfileStore, id| s.gathered(id).unwrap().shown.iter().map(|c| c.url.clone()).collect::<Vec<_>>();
        assert_eq!(list(&second, got), list(&first, m));
        assert_eq!(second.library().unwrap().iter().map(|e| e.id).collect::<Vec<_>>(), [got]);
        // Again: nothing more.
        let report = crate::backup::restore(&second, &backup).unwrap();
        assert_eq!((report.merged_added, report.manga_added), (0, 0));
        assert_eq!(titles(&second, got), ["A", "B"]);
    }

    #[test]
    fn merging_again_after_unmerge_keeps_the_picked_cover() {
        let (_d, store) = store();
        let (a, b) = (manga(&store, 1, "A", true), manga(&store, 2, "B", true));
        store.set_manga_edit(a, &MangaEdit { cover: Some(crate::CustomCover::File), ..Default::default() }).unwrap();
        store.save_custom_cover(a, &crate::CustomCover::File, b"mine").unwrap();
        let first = store.merge_manga(a, b).unwrap().id();
        store.unmerge(first).unwrap();
        let again = store.merge_manga(a, b).unwrap().id();
        assert!(store.custom_cover_path(again, &crate::CustomCover::File).exists());
    }

    #[test]
    fn a_komikku_file_that_gives_every_source_0_keeps_its_order() {
        let (_dir, _first, _m, mut backup) = backed_up();
        // As Komikku writes it: every Source 0, in the order they were added (B before A here).
        let merged = backup.manga.iter_mut().find(|m| m.source == Some(MERGED_SOURCE)).unwrap();
        merged.merged_manga_references.swap(0, 1);
        for r in merged.merged_manga_references.iter_mut().filter(|r| r.manga_source_id != MERGED_SOURCE) {
            r.chapter_priority = 0;
        }
        let (_dir2, second) = store();
        crate::backup::restore(&second, &backup).unwrap();
        let got = second.find_manga(MERGED_SOURCE, "/1/A").unwrap().unwrap();
        let s = second.merge_sources(got).unwrap();
        assert_eq!(s.iter().map(|x| (x.url.as_str(), x.priority)).collect::<Vec<_>>(), [("/2/B", 0), ("/1/A", 1)]);
    }

    #[test]
    fn a_reference_to_a_manga_not_in_the_file_gets_a_bare_one() {
        // As the phone writes it: the Source it merged with isn't in its Library, nor in the file.
        let (_dir, _first, _m, mut backup) = backed_up();
        backup.manga.remove(1);
        let (_dir2, second) = store();
        crate::backup::restore(&second, &backup).unwrap();
        let got = second.find_manga(MERGED_SOURCE, "/1/A").unwrap().unwrap();
        let s = second.merge_sources(got).unwrap();
        assert_eq!(s.iter().map(|x| (x.source, x.url.as_str(), x.title.as_str(), x.in_library, x.chapters)).collect::<Vec<_>>(), [
            (1, "/1/A", "A", true, 4),
            (2, "/2/B", "A", false, 0),
        ]);
        assert!(s[1].manga_id.is_some(), "a bare manga holds the place until a Refresh fills it");
    }

    #[test]
    fn restoring_over_a_merge_made_here_keeps_its_settings() {
        let (_dir, first) = store();
        let (m, _a, _b) = two(&first);
        let c = manga(&first, 3, "C", true);
        first.merge_manga(m, c).unwrap();
        first.set_duplicates(m, Duplicates::All).unwrap();
        // There, C is the Info Source.
        first.set_merge_info(first.merge_sources(m).unwrap()[2].ref_id).unwrap();
        let backup = crate::backup::create(&first).unwrap();

        let (_dir2, here) = store();
        let (mine, _a, _b) = two(&here);
        let b_ref = here.merge_sources(mine).unwrap()[1].ref_id;
        here.set_merge_updates(b_ref, false).unwrap();
        here.set_duplicates(mine, Duplicates::HighestChapter).unwrap();
        let report = crate::backup::restore(&here, &backup).unwrap();
        assert_eq!(report.merged_added, 1);
        let s = here.merge_sources(mine).unwrap();
        assert_eq!(s.iter().map(|x| (x.title.as_str(), x.updates, x.info)).collect::<Vec<_>>(), [("A", true, true), ("B", false, false), ("C", true, false)]);
        assert_eq!(here.duplicates(mine).unwrap(), Duplicates::HighestChapter);
    }

    #[test]
    fn a_merged_manga_without_its_own_reference_or_with_a_stray_one_restores() {
        let (_dir, _first, _m, mut backup) = backed_up();
        let refs = &mut backup.manga[2].merged_manga_references;
        refs.truncate(1);
        refs.push(tachibk::BackupMergedMangaReference { merge_url: "/nowhere".into(), manga_url: "/9/Z".into(), manga_source_id: 9, ..Default::default() });
        let (_dir2, second) = store();
        crate::backup::restore(&second, &backup).unwrap();
        let got = second.find_manga(MERGED_SOURCE, "/1/A").unwrap().unwrap();
        assert_eq!(titles(&second, got), ["A"]);
        assert_eq!(second.duplicates(got).unwrap(), Duplicates::All);
        assert!(second.find_manga(9, "/9/Z").unwrap().is_none());
        // It can be changed like any other.
        second.set_duplicates(got, Duplicates::ByPriority).unwrap();
        assert_eq!(second.duplicates(got).unwrap(), Duplicates::ByPriority);
    }

    #[test]
    fn a_merged_manga_that_has_no_sources_is_not_written() {
        // Left by an older restore: in the Library, nothing behind it. Komikku would call it corrupted.
        let (_dir, store) = store();
        let bare = store.upsert_manga(&MangaDetails { source: MERGED_SOURCE, url: "/x".into(), title: "X".into(), ..Default::default() }).unwrap();
        store.set_favorite(bare, true).unwrap();
        assert!(crate::backup::create(&store).unwrap().manga.is_empty());
    }

    #[test]
    fn a_restored_source_goes_last_and_a_lost_one_is_found_again() {
        let (_dir, first) = store();
        let (m, _a, _b) = two(&first);
        first.merge_manga(m, manga(&first, 3, "C", true)).unwrap();
        let backup = crate::backup::create(&first).unwrap();
        // Here: B before A, and B's manga has gone missing.
        let (_dir2, here) = store();
        let (mine, _a, b) = two(&here);
        let b_ref = here.merge_sources(mine).unwrap()[1].ref_id;
        here.move_merge_source(b_ref, true).unwrap();
        here.db.execute("DELETE FROM manga WHERE id = ?1", [b]).unwrap();
        crate::backup::restore(&here, &backup).unwrap();
        let s = here.merge_sources(mine).unwrap();
        assert_eq!(s.iter().map(|x| x.url.as_str()).collect::<Vec<_>>(), ["/2/B", "/1/A", "/3/C"], "C (priority 0 in the file) doesn't jump the order");
        assert!(s[0].manga_id.is_some(), "B came back with the Backup and is B's place again");
    }

    #[test]
    fn a_source_whose_manga_is_gone_is_still_written() {
        let (_dir, store) = store();
        let (m, _a, b) = two(&store);
        store.db.execute("DELETE FROM manga WHERE id = ?1", [b]).unwrap();
        let backup = crate::backup::create(&store).unwrap();
        let merged = backup.manga.iter().find(|x| x.source == Some(6969)).unwrap();
        assert_eq!(refs(merged).iter().map(|r| r.6).collect::<Vec<_>>(), ["/1/A", "/2/B", "/1/A"]);
        assert_eq!(store.merge_sources(m).unwrap().len(), 2);
    }

    #[test]
    fn migrating_a_source_moves_its_place_in_the_merge() {
        let (_dir, store) = store();
        let (m, a, b) = two(&store);
        let c = manga(&store, 3, "C", false);
        chapters(&store, c, &[(3.0, ""), (2.0, ""), (1.0, "")]);
        let b_ref = store.merge_sources(m).unwrap()[1].ref_id;
        store.set_merge_updates(b_ref, false).unwrap();
        // The Info Source (A) moves to C: same place, still the Info Source, the title follows.
        store.migrate_manga(a, c, crate::migrate::MigrateOptions::default()).unwrap();
        let s = store.merge_sources(m).unwrap();
        assert_eq!(s.iter().map(|x| (x.manga_id, x.source, x.url.as_str(), x.info, x.updates, x.priority)).collect::<Vec<_>>(), [
            (Some(c), 3, "/3/C", true, true, 0),
            (Some(b), 2, "/2/B", false, false, 1),
        ]);
        assert_eq!(store.manga(m).unwrap().unwrap().source_title, "C");
        assert_eq!((store.merged_for(c).unwrap(), store.merged_for(a).unwrap()), (Some(m), None));
        assert!(store.manga(c).unwrap().unwrap().favorite, "A was in the Library, so C is");
        // B isn't in the Library: what it migrates to stays out too.
        store.set_favorite(b, false).unwrap();
        let d = manga(&store, 4, "D", false);
        store.migrate_manga(b, d, crate::migrate::MigrateOptions::default()).unwrap();
        assert!(!store.manga(d).unwrap().unwrap().favorite);
        assert_eq!(store.merged_for(d).unwrap(), Some(m));
        // A Copy keeps the old one, in the merge too.
        let e = manga(&store, 5, "E", false);
        store.migrate_manga(d, e, crate::migrate::MigrateOptions { remove_old: false, ..Default::default() }).unwrap();
        assert_eq!((store.merged_for(d).unwrap(), store.merged_for(e).unwrap()), (Some(m), None));
        // Migrating onto a manga that's a Source already: the old one just leaves.
        store.migrate_manga(d, c, crate::migrate::MigrateOptions::default()).unwrap();
        assert_eq!(store.merge_sources(m).unwrap().iter().map(|x| x.manga_id).collect::<Vec<_>>(), [Some(c)]);
    }

    #[test]
    fn failures_are_listed_under_the_merged_manga() {
        let (_dir, store) = store();
        let (m, a, b) = two(&store);
        store.set_favorite(b, false).unwrap();
        store.record_update_failure(b, "boom").unwrap();
        assert_eq!(store.forget_unchecked_update_failures().unwrap(), 0, "a Source out of the Library is still checked");
        let f = store.update_failures().unwrap();
        assert_eq!(f.iter().map(|f| (f.manga_id, f.title.as_str(), f.source, f.merged)).collect::<Vec<_>>(), [(b, "A", 2, Some(m))]);
        assert_eq!(store.merged_update_sources().unwrap(), [(a, vec![m], true), (b, vec![m], true)]);
        // Not checked any more: not failing any more.
        let b_ref = store.merge_sources(m).unwrap()[1].ref_id;
        store.set_merge_updates(b_ref, false).unwrap();
        assert!(store.update_failures().unwrap().is_empty());
        assert_eq!(store.merged_update_sources().unwrap(), [(a, vec![m], true), (b, vec![m], false)]);
    }

    // ---- found by review ----------------------------------------------------------------------

    #[test]
    fn a_merged_manga_that_arrived_without_sources_is_set_up_as_new() {
        let (_dir, store) = store();
        let (a, b) = (manga(&store, 1, "A", true), manga(&store, 2, "B", true));
        // As an older sync or restore could leave it: the row, in the Library, nothing else.
        let bare = store.upsert_manga(&MangaDetails { source: MERGED_SOURCE, url: "/1/A".into(), title: "From the phone".into(), ..Default::default() }).unwrap();
        store.set_favorite(bare, true).unwrap();
        let m = store.merge_manga(a, b).unwrap();
        assert!(matches!(m, Merged::New(_)), "{m:?}");
        assert_eq!(store.duplicates(m.id()).unwrap(), Duplicates::ByPriority);
        assert_eq!(titles(&store, m.id()), ["A", "B"]);
        assert_eq!(store.manga(m.id()).unwrap().unwrap().title, "A");
    }

    #[test]
    fn a_read_copy_counts_for_every_version_shown_in_front_of_it() {
        let (_dir, store) = store();
        let (m, a, b) = two(&store);
        // B's 3 was read; A (first) has two versions of 3: both count as read.
        store.set_chapters_read(&[chapter(&store, b, &format!("{b}:3")).id], true).unwrap();
        let shown = store.chapters_shown(m).unwrap();
        let read: Vec<&str> = shown.iter().filter(|c| c.read).map(|c| c.name.as_str()).collect();
        assert_eq!(read, [format!("{a}:3x"), format!("{a}:3y")]);
        assert_eq!(store.manga(m).unwrap().unwrap().unread_chapters, 4);
    }

    #[test]
    fn chapter_zero_is_a_number_and_minus_one_is_not() {
        let (_dir, store) = store();
        let (a, b) = (manga(&store, 1, "A", true), manga(&store, 2, "B", true));
        chapters(&store, a, &[(1.0, ""), (0.0, "p")]);
        chapters(&store, b, &[(1.0, ""), (0.0, "p"), (-1.0, "extra")]);
                let m = store.merge_manga(a, b).unwrap().id();
        // The prologue (chapter 0) is on both: shown once. B's unnumbered extra is kept.
        assert_eq!(names(&store.gathered(m).unwrap().shown), [format!("{b}:-1extra"), format!("{a}:1"), format!("{a}:0p")]);
    }

    #[test]
    fn an_added_source_goes_last_and_a_merge_always_has_an_info_source() {
        let (_dir, store) = store();
        let (a, b, c) = (manga(&store, 1, "A", true), manga(&store, 2, "B", true), manga(&store, 3, "C", true));
        let m = store.merge_manga(a, b).unwrap().id();
        let b_ref = store.merge_sources(m).unwrap()[1].ref_id;
        store.move_merge_source(b_ref, true).unwrap();
        store.merge_manga(m, c).unwrap();
        assert_eq!(titles(&store, m), ["B", "A", "C"]);
        // The Info Source (A) migrates onto C, which is a Source already: one of those left is it.
        store.migrate_manga(a, c, crate::migrate::MigrateOptions::default()).unwrap();
        let s = store.merge_sources(m).unwrap();
        assert_eq!(s.iter().map(|x| x.title.as_str()).collect::<Vec<_>>(), ["B", "C"]);
        assert_eq!(s.iter().filter(|x| x.info).count(), 1);
    }
}
