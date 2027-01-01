//! Restore a Mihon Backup into a Profile, and create a Backup from one Profile.
//!
//! Restore follows the glossary: it only *adds*. Nothing is ever removed, a manga in the
//! Library on either side stays in the Library, and a chapter read on either side counts as read.

use std::collections::{HashMap, HashSet};

use prost::Message;
use rusqlite::{OptionalExtension, params};
use tachibk::{
    Backup, BackupCategory, BackupChapter, BackupExtensionRepo, BackupFeed, BackupHistory, BackupManga, BackupSavedSearch,
    BackupSource, BackupTracking, SourcePreferences,
};

use crate::{CustomCover, MangaEdit, Result, library::ProfileStore};

impl ProfileStore {
    /// The Source settings the next Backup will carry: the phone's, with those changed here.
    pub fn source_prefs(&self) -> Result<Vec<SourcePreferences>> {
        let mut stmt = self.db.prepare("SELECT raw FROM mihon_pref WHERE kind = 'source' ORDER BY key")?;
        let rows = stmt.query_map([], |r| r.get::<_, Vec<u8>>(0))?.collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows.iter().filter_map(|raw| SourcePreferences::decode_raw(raw).ok()).collect())
    }

    /// Put these settings over the ones kept, one by one; settings not named here stay.
    pub fn merge_source_prefs(&self, prefs: &[SourcePreferences]) -> Result<()> {
        // Usually nothing changed (each Create Backup asks): then don't wait for the write lock.
        if prefs.iter().all(|p| p.prefs.is_empty()) {
            return Ok(());
        }
        let tx = self.write_tx()?;
        for new in prefs.iter().filter(|p| !p.prefs.is_empty()) {
            let kept: Option<Vec<u8>> = tx
                .query_row("SELECT raw FROM mihon_pref WHERE kind = 'source' AND key = ?1", [&new.source_key], |r| r.get(0))
                .optional()?;
            let mut all = kept
                .and_then(|raw| SourcePreferences::decode_raw(&raw).ok())
                .unwrap_or_else(|| SourcePreferences { source_key: new.source_key.clone(), prefs: Vec::new() });
            for p in &new.prefs {
                match all.prefs.iter_mut().find(|k| k.key == p.key) {
                    Some(k) => k.value = p.value.clone(),
                    None => all.prefs.push(p.clone()),
                }
            }
            tx.execute(
                "INSERT OR REPLACE INTO mihon_pref (kind, key, raw) VALUES ('source', ?1, ?2)",
                params![new.source_key, all.encode_raw()],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct RestoreReport {
    pub manga_added: usize,
    pub manga_merged: usize,
    pub chapters_added: usize,
    /// Chapters that were unread here and read in the Backup.
    pub chapters_newly_read: usize,
    pub categories_added: usize,
    /// Extension Repos in the Backup that this Profile doesn't have yet. They are *not* added:
    /// Repos are code from the internet, so the person confirms each one (see `ProfileStore::add_extension_repo`).
    pub new_repos: Vec<BackupExtensionRepo>,
    /// Saved searches added (one whose Source and name are already here is skipped).
    pub saved_searches_added: usize,
    /// Feeds added (one already here is skipped). The saved searches they brought along are
    /// counted in `saved_searches_added`.
    pub feeds_added: usize,
    /// Merged manga that gained at least one Source.
    pub merged_added: usize,
}

/// Just the key of a raw `BackupPreference` / `BackupSourcePreferences` message.
#[derive(Clone, PartialEq, Message)]
struct PrefKey {
    #[prost(string, tag = "1")]
    key: String,
}

/// A phone's Backup made after Inkreel sent it a later issue of a merged manga (see
/// [`crate::merge::issue_of`]) holds every issue of it: only the latest counts, as the merged
/// manga at its first address. `None`: the Backup has no later issue.
fn latest_issues_only(backup: &Backup) -> Option<Backup> {
    use crate::merge::issue_of;
    let merged = |m: &tachibk::BackupManga| m.source_id() == crate::MERGED_SOURCE;
    if !backup.manga.iter().filter(|m| merged(m)).any(|m| m.url.as_deref().is_some_and(|u| issue_of(u).1 > 0)) {
        return None;
    }
    // Each merged manga's latest issue, by identity: (issue, place in the Backup).
    let mut latest: HashMap<&str, (u32, usize)> = HashMap::new();
    for (i, m) in backup.manga.iter().enumerate().filter(|(_, m)| merged(m)) {
        let Some((identity, n)) = m.url.as_deref().map(issue_of) else { continue };
        let at = latest.entry(identity).or_insert((n, i));
        if n >= at.0 {
            *at = (n, i);
        }
    }
    let mut out = backup.clone();
    out.manga = Vec::with_capacity(backup.manga.len());
    for (i, m) in backup.manga.iter().enumerate() {
        let Some(url) = m.url.as_deref().filter(|_| merged(m)) else {
            out.manga.push(m.clone());
            continue;
        };
        let identity = issue_of(url).0;
        if latest.get(identity).map(|l| l.1) != Some(i) {
            continue;
        }
        let mut m = m.clone();
        for r in &mut m.merged_manga_references {
            if r.merge_url == url {
                r.merge_url = identity.to_owned();
            }
            if r.manga_source_id == crate::MERGED_SOURCE && r.manga_url == url {
                r.manga_url = identity.to_owned();
            }
        }
        m.url = Some(identity.to_owned());
        out.manga.push(m);
    }
    Some(out)
}

pub fn restore(store: &ProfileStore, backup: &Backup) -> Result<RestoreReport> {
    let latest = latest_issues_only(backup);
    let backup = latest.as_ref().unwrap_or(backup);
    let tx = store.write_tx()?;
    let mut report = RestoreReport::default();

    // Categories: Backup manga refer to categories by `order`. Like Mihon, a later category
    // with the same order wins.
    let mut by_order: HashMap<i64, i64> = HashMap::new();
    let mut cats: Vec<&BackupCategory> = backup.categories.iter().collect();
    cats.sort_by_key(|c| c.order);
    for c in cats {
        let name = c.name();
        if name.is_empty() {
            continue;
        }
        let existing: Option<i64> =
            tx.query_row("SELECT id FROM category WHERE name = ?1", [name], |r| r.get(0)).optional()?;
        let id = match existing {
            Some(id) => id,
            None => {
                let sort: i64 =
                    tx.query_row("SELECT COALESCE(MAX(sort) + 1, 0) FROM category", [], |r| r.get(0))?;
                tx.execute(
                    "INSERT INTO category (name, sort, flags, hidden) VALUES (?1, ?2, ?3, ?4)",
                    params![name, sort, c.flags, c.hidden],
                )?;
                report.categories_added += 1;
                tx.last_insert_rowid()
            }
        };
        by_order.insert(c.order, id);
    }

    for s in &backup.sources {
        tx.execute(
            "INSERT OR IGNORE INTO source (id, name) VALUES (?1, ?2)",
            params![s.source_id.unwrap_or_default(), s.name],
        )?;
    }

    for m in &backup.manga {
        let existing: Option<i64> = tx
            .query_row(
                "SELECT id FROM manga WHERE source = ?1 AND url = ?2",
                params![m.source_id(), m.url()],
                |r| r.get(0),
            )
            .optional()?;
        let genre = serde_json::to_string(&m.genre).unwrap_or_else(|_| "[]".into());
        let excluded = serde_json::to_string(&m.excluded_scanlators).unwrap_or_else(|_| "[]".into());
        let manga_id = match existing {
            None => {
                tx.execute(
                    r#"INSERT INTO manga (source, url, title, artist, author, description, genre, status,
                         thumbnail_url, date_added, favorite, favorite_modified_at, viewer_flags, chapter_flags,
                         update_strategy, excluded_scanlators, notes, initialized, memo, next_update)
                       VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20)"#,
                    params![
                        m.source_id(),
                        m.url(),
                        m.title,
                        m.artist,
                        m.author,
                        m.description,
                        genre,
                        m.status,
                        m.thumbnail_url,
                        m.date_added,
                        m.is_favorite(),
                        m.favorite_modified_at,
                        m.viewer_flags,
                        m.chapter_flags,
                        m.update_strategy,
                        excluded,
                        m.notes,
                        m.initialized,
                        m.memo,
                        m.next_update,
                    ],
                )?;
                report.manga_added += 1;
                tx.last_insert_rowid()
            }
            Some(id) => {
                tx.execute(
                    r#"UPDATE manga SET
                         favorite = MAX(favorite, ?2),
                         date_added = CASE WHEN date_added = 0 THEN ?3 ELSE date_added END,
                         title = CASE WHEN title = '' THEN ?4 ELSE title END,
                         artist = COALESCE(artist, ?5), author = COALESCE(author, ?6),
                         description = COALESCE(description, ?7),
                         thumbnail_url = COALESCE(thumbnail_url, ?8),
                         viewer_flags = COALESCE(viewer_flags, ?9),
                         notes = CASE WHEN notes = '' THEN ?10 ELSE notes END
                       WHERE id = ?1"#,
                    params![
                        id,
                        m.is_favorite(),
                        m.date_added,
                        m.title,
                        m.artist,
                        m.author,
                        m.description,
                        m.thumbnail_url,
                        m.viewer_flags,
                        m.notes
                    ],
                )?;
                report.manga_merged += 1;
                id
            }
        };

        // The person's edits, in Komikku's fields: only what isn't edited here already.
        let theirs = MangaEdit {
            title: m.custom_title.clone(),
            author: m.custom_author.clone(),
            artist: m.custom_artist.clone(),
            description: m.custom_description.clone(),
            genre: Some(m.custom_genre.clone()),
            status: Some(m.custom_status),
            cover: m.custom_thumbnail_url.clone().map(CustomCover::Url),
        };
        if let Some(source) = store.source_details(manga_id)? {
            let theirs = theirs.cleaned(&source);
            if !theirs.is_empty() {
                store.write_edit(manga_id, store.manga_edit(manga_id)?.or(theirs))?;
            }
        }

        for order in &m.categories {
            if let Some(cat) = by_order.get(order) {
                tx.execute(
                    "INSERT OR IGNORE INTO manga_category (manga_id, category_id) VALUES (?1, ?2)",
                    params![manga_id, cat],
                )?;
            }
        }

        for c in &m.chapters {
            let row: Option<(i64, bool)> = tx
                .query_row(
                    "SELECT id, read FROM chapter WHERE manga_id = ?1 AND url = ?2",
                    params![manga_id, c.url()],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            match row {
                None => {
                    tx.execute(
                        r#"INSERT INTO chapter (manga_id, url, name, scanlator, read, bookmark, last_page_read,
                             date_fetch, date_upload, chapter_number, source_order, memo)
                           VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)"#,
                        params![
                            manga_id,
                            c.url(),
                            c.name(),
                            c.scanlator,
                            c.read,
                            c.bookmark,
                            c.last_page_read,
                            c.date_fetch,
                            c.date_upload,
                            c.chapter_number as f64,
                            c.source_order,
                            c.memo
                        ],
                    )?;
                    report.chapters_added += 1;
                }
                Some((id, was_read)) => {
                    if c.read && !was_read {
                        report.chapters_newly_read += 1;
                    }
                    tx.execute(
                        r#"UPDATE chapter SET
                             read = MAX(read, ?2), bookmark = MAX(bookmark, ?3),
                             last_page_read = CASE WHEN MAX(read, ?2) = 1 THEN 0 ELSE MAX(last_page_read, ?4) END
                           WHERE id = ?1"#,
                        params![id, c.read, c.bookmark, c.last_page_read],
                    )?;
                }
            }
        }

        for h in &m.history {
            // MAX (not sum) so restoring the same Backup twice doesn't double the Reading Time.
            tx.execute(
                r#"INSERT INTO history (manga_id, chapter_url, last_read, read_duration) VALUES (?1, ?2, ?3, ?4)
                   ON CONFLICT (manga_id, chapter_url) DO UPDATE SET
                     last_read = MAX(last_read, excluded.last_read),
                     read_duration = MAX(read_duration, excluded.read_duration)"#,
                params![manga_id, h.url(), h.last_read.unwrap_or_default(), h.read_duration],
            )?;
        }

        for t in &m.tracking {
            tx.execute(
                r#"INSERT INTO tracking (manga_id, sync_id, library_id, media_id, tracking_url, title,
                     last_chapter_read, total_chapters, score, status, started_reading_date,
                     finished_reading_date, private)
                   VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)
                   ON CONFLICT (manga_id, sync_id) DO UPDATE SET
                     last_chapter_read = MAX(last_chapter_read, excluded.last_chapter_read),
                     total_chapters = MAX(total_chapters, excluded.total_chapters)"#,
                params![
                    manga_id,
                    t.sync_id.unwrap_or_default(),
                    t.library_id.unwrap_or_default(),
                    if t.media_id != 0 { t.media_id } else { t.media_id_int as i64 },
                    t.tracking_url,
                    t.title,
                    t.last_chapter_read as f64,
                    t.total_chapters,
                    t.score as f64,
                    t.status,
                    t.started_reading_date,
                    t.finished_reading_date,
                    t.private
                ],
            )?;
        }
    }

    // Merged manga, once every manga is in: their Sources (and themselves). Only added: a
    // reference already here keeps its settings.
    for m in backup.manga.iter().filter(|m| m.source_id() == crate::MERGED_SOURCE) {
        let merged: i64 =
            tx.query_row("SELECT id FROM manga WHERE source = ?1 AND url = ?2", params![crate::MERGED_SOURCE, m.url()], |r| r.get(0))?;
        let mut gained = false;
        // A Source new to a merged manga that has some here goes after them, whatever place
        // the file gives it (Komikku gives every Source 0).
        let mut last: Option<i64> = tx.query_row(
            "SELECT MAX(chapter_priority) FROM merged WHERE merge_id = ?1 AND manga_source != ?2",
            params![merged, crate::MERGED_SOURCE],
            |r| r.get(0),
        )?;
        // A merged manga new here: its Sources numbered in the file's order (Komikku gives every
        // Source 0 and goes by age, which is the file's order), as the order here is the numbers.
        let mut refs: Vec<&tachibk::BackupMergedMangaReference> = m.merged_manga_references.iter().filter(|r| r.merge_url == m.url()).collect();
        refs.sort_by_key(|r| (r.manga_source_id != crate::MERGED_SOURCE, r.chapter_priority));
        let mut next = 0;
        for r in refs {
            let own = r.manga_source_id == crate::MERGED_SOURCE;
            let manga: i64 = if own {
                merged
            } else {
                let found: Option<i64> = tx
                    .query_row("SELECT id FROM manga WHERE source = ?1 AND url = ?2", params![r.manga_source_id, r.manga_url], |r| r.get(0))
                    .optional()?;
                match found {
                    Some(id) => id,
                    // Not in the file (Komikku leaves out a Source that isn't in its Library):
                    // a bare manga holds its place, and a Refresh fills it in.
                    None => {
                        tx.execute(
                            "INSERT INTO manga (source, url, title, favorite) VALUES (?1, ?2, ?3, 0)",
                            params![r.manga_source_id, r.manga_url, m.title],
                        )?;
                        tx.last_insert_rowid()
                    }
                }
            };
            let added = tx.execute(
                "INSERT OR IGNORE INTO merged (info_manga, get_chapter_updates, chapter_sort_mode, chapter_priority,
                                               download_chapters, merge_id, merge_url, manga_id, manga_url, manga_source)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    r.is_info_manga,
                    r.get_chapter_updates,
                    r.chapter_sort_mode,
                    match last {
                        _ if own => r.chapter_priority as i64,
                        Some(n) => n + 1,
                        None => next,
                    },
                    r.download_chapters,
                    merged,
                    r.merge_url,
                    manga,
                    r.manga_url,
                    r.manga_source_id
                ],
            )?;
            if added > 0 && !own {
                match last.as_mut() {
                    Some(n) => *n += 1,
                    None => next += 1,
                }
            }
            // One whose manga had gone missing here has it again.
            tx.execute(
                "UPDATE merged SET manga_id = ?1 WHERE merge_id = ?2 AND manga_source = ?3 AND manga_url = ?4 AND manga_id IS NULL",
                params![manga, merged, r.manga_source_id, r.manga_url],
            )?;
            gained |= added > 0 && !own;
        }
        // Its reference to itself, if the file had none: every copy shown, as Komikku starts.
        tx.execute(
            "INSERT OR IGNORE INTO merged (info_manga, get_chapter_updates, chapter_sort_mode, chapter_priority,
                                           download_chapters, merge_id, merge_url, manga_id, manga_url, manga_source)
             VALUES (0, 0, 0, -1, 0, ?1, ?2, ?1, ?2, ?3)",
            params![merged, m.url(), crate::MERGED_SOURCE],
        )?;
        // One Info Source: the one that was here, else the file's first.
        tx.execute(
            "UPDATE merged SET info_manga = 0 WHERE merge_id = ?1 AND info_manga = 1
               AND id != (SELECT MIN(id) FROM merged WHERE merge_id = ?1 AND info_manga = 1)",
            [merged],
        )?;
        report.merged_added += gained as usize;
    }

    // Mihon preferences: kept for the next Backup, never overwriting ones already here.
    for (kind, list) in [("app", &backup.preferences), ("source", &backup.source_preferences)] {
        for raw in list {
            let key = PrefKey::decode(raw.as_slice()).map(|k| k.key).unwrap_or_default();
            tx.execute(
                "INSERT OR IGNORE INTO mihon_pref (kind, key, raw) VALUES (?1, ?2, ?3)",
                params![kind, key, raw],
            )?;
        }
    }

    for repo in &backup.extension_repos {
        let url = repo.index_url.clone().unwrap_or_default();
        let known: bool =
            tx.query_row("SELECT EXISTS(SELECT 1 FROM extension_repo WHERE index_url = ?1)", [&url], |r| r.get(0))?;
        if !known && !url.is_empty() {
            report.new_repos.push(repo.clone());
        }
    }

    // Saved searches: only added; one whose Source and name are already here stays as it is.
    for saved in &backup.saved_searches {
        let name = saved.name.trim();
        if name.is_empty() {
            continue;
        }
        let filters = if saved.filter_list.trim().is_empty() { "[]" } else { saved.filter_list.as_str() };
        report.saved_searches_added += tx.execute(
            "INSERT OR IGNORE INTO saved_search (source, name, query, filters_json) VALUES (?1, ?2, ?3, ?4)",
            params![saved.source, name, saved.query, filters],
        )?;
    }

    // Feeds: only added. Each carries its own copy of its saved search, matched here by Source
    // and name (the one already here stays as it is) and made if missing.
    for feed in &backup.feeds {
        let search_id = match &feed.saved_search {
            None => None,
            Some(saved) => {
                let name = saved.name.trim();
                if name.is_empty() {
                    continue;
                }
                let filters = if saved.filter_list.trim().is_empty() { "[]" } else { saved.filter_list.as_str() };
                report.saved_searches_added += tx.execute(
                    "INSERT OR IGNORE INTO saved_search (source, name, query, filters_json) VALUES (?1, ?2, ?3, ?4)",
                    params![saved.source, name, saved.query, filters],
                )?;
                Some(tx.query_row(
                    "SELECT id FROM saved_search WHERE source = ?1 AND name = ?2",
                    params![saved.source, name],
                    |r| r.get::<_, i64>(0),
                )?)
            }
        };
        report.feeds_added += tx.execute(
            "INSERT OR IGNORE INTO feed (source, saved_search, global, position)
             VALUES (?1, ?2, ?3, (SELECT COALESCE(MAX(position), 0) + 1 FROM feed))",
            params![feed.source, search_id, feed.is_global()],
        )?;
    }

    tx.commit()?;
    Ok(report)
}

/// Build a Backup of exactly this Profile's data.
pub fn create(store: &ProfileStore) -> Result<Backup> {
    let db = &store.db;
    let mut backup = Backup::default();

    // Categories get dense orders 0..n so every manga's category reference is unambiguous.
    let mut order_of: HashMap<i64, i64> = HashMap::new();
    {
        let mut stmt = db.prepare("SELECT id, name, flags, hidden FROM category ORDER BY sort, id")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, bool>(3)?)))?;
        for (i, row) in rows.enumerate() {
            let (id, name, flags, hidden) = row?;
            order_of.insert(id, i as i64);
            backup.categories.push(BackupCategory { name: Some(name), order: i as i64, id, flags, hidden, ..Default::default() });
        }
    }

    // Library manga, plus manga outside the Library that have reading history or tracking
    // (Mihon keeps those too; dropping them would lose Reading Time).
    let mut stmt = db.prepare(
        r#"SELECT id, source, url, title, artist, author, description, genre, status, thumbnail_url, date_added,
                  favorite, favorite_modified_at, viewer_flags, chapter_flags, update_strategy,
                  excluded_scanlators, notes, initialized, memo, next_update
           FROM manga m
           WHERE CASE WHEN source = 6969
              -- A merged manga whenever it has Sources, in the Library or not (it has no
              -- history of its own to qualify by). One without any (unmerged, or left by a
              -- restore from before merges were read) is not written: Komikku can't open it.
              THEN EXISTS (SELECT 1 FROM merged r WHERE r.merge_id = m.id AND r.manga_source != 6969)
              ELSE favorite = 1
                OR EXISTS (SELECT 1 FROM history h WHERE h.manga_id = m.id)
                OR EXISTS (SELECT 1 FROM tracking t WHERE t.manga_id = m.id)
                -- Each Source of a merged manga: Komikku drops a reference whose manga isn't in the file.
                OR id IN (SELECT manga_id FROM merged)
              END
           ORDER BY source = 6969, id"#,
    )?;
    let mut rows = stmt.query([])?;
    let mut used_sources = HashSet::new();
    while let Some(r) = rows.next()? {
        let id: i64 = r.get(0)?;
        let genre: String = r.get(7)?;
        let excluded: String = r.get(16)?;
        let source: i64 = r.get(1)?;
        used_sources.insert(source);
        let mut m = BackupManga {
            source: Some(source),
            url: Some(r.get(2)?),
            title: r.get(3)?,
            artist: r.get(4)?,
            author: r.get(5)?,
            description: r.get(6)?,
            genre: serde_json::from_str(&genre).unwrap_or_default(),
            status: r.get(8)?,
            thumbnail_url: r.get(9)?,
            date_added: r.get(10)?,
            favorite: Some(r.get(11)?),
            favorite_modified_at: r.get(12)?,
            viewer_flags: r.get(13)?,
            chapter_flags: r.get(14)?,
            update_strategy: r.get(15)?,
            excluded_scanlators: serde_json::from_str(&excluded).unwrap_or_default(),
            notes: r.get(17)?,
            initialized: r.get(18)?,
            memo: r.get(19)?,
            next_update: r.get(20)?,
            ..Default::default()
        };
        if source == crate::MERGED_SOURCE {
            // As Komikku writes them: every reference, its own (where the mode lives) included.
            let mut rs = db.prepare_cached(
                "SELECT info_manga, get_chapter_updates, chapter_sort_mode, chapter_priority, download_chapters,
                        merge_url, manga_url, manga_source FROM merged WHERE merge_id = ?1 ORDER BY id",
            )?;
            m.merged_manga_references = rs
                .query_map([id], |r| {
                    Ok(tachibk::BackupMergedMangaReference {
                        is_info_manga: r.get(0)?,
                        get_chapter_updates: r.get(1)?,
                        chapter_sort_mode: r.get(2)?,
                        chapter_priority: r.get(3)?,
                        download_chapters: r.get(4)?,
                        merge_url: r.get(5)?,
                        manga_url: r.get(6)?,
                        manga_source_id: r.get(7)?,
                    })
                })?
                .collect::<Result<_, _>>()?;
        }
        let edit = store.manga_edit(id)?;
        m.custom_title = edit.title;
        m.custom_author = edit.author;
        m.custom_artist = edit.artist;
        m.custom_description = edit.description;
        m.custom_genre = edit.genre.unwrap_or_default();
        m.custom_status = edit.status.unwrap_or_default();
        if let Some(CustomCover::Url(url)) = edit.cover {
            m.custom_thumbnail_url = Some(url);
        }

        let mut cs = db.prepare_cached("SELECT category_id FROM manga_category WHERE manga_id = ?1")?;
        m.categories = cs
            .query_map([id], |r| r.get::<_, i64>(0))?
            .filter_map(|c| c.ok().and_then(|c| order_of.get(&c).copied()))
            .collect();

        let mut cs = db.prepare_cached(
            "SELECT url, name, scanlator, read, bookmark, last_page_read, date_fetch, date_upload, chapter_number,
                    source_order, memo FROM chapter WHERE manga_id = ?1 ORDER BY source_order",
        )?;
        m.chapters = cs
            .query_map([id], |r| {
                Ok(BackupChapter {
                    url: Some(r.get(0)?),
                    name: Some(r.get(1)?),
                    scanlator: r.get(2)?,
                    read: r.get(3)?,
                    bookmark: r.get(4)?,
                    last_page_read: r.get(5)?,
                    date_fetch: r.get(6)?,
                    date_upload: r.get(7)?,
                    chapter_number: r.get::<_, f64>(8)? as f32,
                    source_order: r.get(9)?,
                    memo: r.get(10)?,
                    ..Default::default()
                })
            })?
            .collect::<Result<_, _>>()?;

        let mut hs = db.prepare_cached(
            "SELECT chapter_url, last_read, read_duration FROM history WHERE manga_id = ?1 ORDER BY last_read",
        )?;
        m.history = hs
            .query_map([id], |r| {
                Ok(BackupHistory { url: Some(r.get(0)?), last_read: Some(r.get(1)?), read_duration: r.get(2)? })
            })?
            .collect::<Result<_, _>>()?;

        let mut ts = db.prepare_cached(
            "SELECT sync_id, library_id, media_id, tracking_url, title, last_chapter_read, total_chapters, score,
                    status, started_reading_date, finished_reading_date, private FROM tracking WHERE manga_id = ?1",
        )?;
        m.tracking = ts
            .query_map([id], |r| {
                Ok(BackupTracking {
                    sync_id: Some(r.get(0)?),
                    library_id: Some(r.get(1)?),
                    media_id: r.get(2)?,
                    tracking_url: r.get(3)?,
                    title: r.get(4)?,
                    last_chapter_read: r.get::<_, f64>(5)? as f32,
                    total_chapters: r.get(6)?,
                    score: r.get::<_, f64>(7)? as f32,
                    status: r.get(8)?,
                    started_reading_date: r.get(9)?,
                    finished_reading_date: r.get(10)?,
                    private: r.get(11)?,
                    ..Default::default()
                })
            })?
            .collect::<Result<_, _>>()?;

        backup.manga.push(m);
    }

    for source in used_sources {
        let name: Option<String> =
            db.query_row("SELECT name FROM source WHERE id = ?1", [source], |r| r.get(0)).optional()?;
        backup.sources.push(BackupSource { name: name.unwrap_or_default(), source_id: Some(source) });
    }
    backup.sources.sort_by_key(|s| s.source_id);

    let mut ps = db.prepare("SELECT kind, raw FROM mihon_pref ORDER BY kind, key")?;
    for row in ps.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?)))? {
        let (kind, raw) = row?;
        if kind == "app" { backup.preferences.push(raw) } else { backup.source_preferences.push(raw) }
    }

    let mut rs = db.prepare("SELECT raw FROM extension_repo ORDER BY name")?;
    for raw in rs.query_map([], |r| r.get::<_, Vec<u8>>(0))? {
        if let Ok(repo) = BackupExtensionRepo::decode(raw?.as_slice()) {
            backup.extension_repos.push(repo);
        }
    }

    let mut ss = db.prepare("SELECT source, name, query, filters_json FROM saved_search ORDER BY id")?;
    for row in ss.query_map([], |r| {
        Ok(BackupSavedSearch { source: r.get(0)?, name: r.get(1)?, query: r.get(2)?, filter_list: r.get(3)? })
    })? {
        backup.saved_searches.push(row?);
    }

    for f in store.all_feeds()? {
        backup.feeds.push(BackupFeed {
            source: f.source,
            global: Some(f.global),
            saved_search: f.saved.map(|s| BackupSavedSearch { name: s.name, query: s.query, filter_list: s.filters_json, source: s.source }),
        });
    }

    Ok(backup)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DataDir, Profiles};

    fn store() -> (tempfile::TempDir, Profiles, ProfileStore) {
        let dir = tempfile::tempdir().unwrap();
        let profiles = Profiles::open(DataDir::new(dir.path())).unwrap();
        let p = profiles.create("Test", None).unwrap();
        let s = profiles.open_store(p.id).unwrap();
        (dir, profiles, s)
    }

    fn manga(url: &str, chapters: &[(&str, bool)], favorite: bool) -> BackupManga {
        BackupManga {
            source: Some(42),
            url: Some(url.into()),
            title: url.into(),
            favorite: Some(favorite),
            categories: vec![0],
            chapters: chapters
                .iter()
                .map(|(u, read)| BackupChapter {
                    url: Some((*u).into()),
                    name: Some((*u).into()),
                    read: *read,
                    ..Default::default()
                })
                .collect(),
            history: vec![BackupHistory { url: Some(chapters[0].0.into()), last_read: Some(10), read_duration: 500 }],
            ..Default::default()
        }
    }

    fn cat(name: &str, order: i64) -> BackupCategory {
        BackupCategory { name: Some(name.into()), order, ..Default::default() }
    }

    #[test]
    fn restore_only_adds_and_read_wins() {
        let (_d, _p, s) = store();
        let first = Backup {
            manga: vec![manga("/a", &[("/a/1", true), ("/a/2", false)], true)],
            categories: vec![cat("reading", 0)],
            ..Default::default()
        };
        restore(&s, &first).unwrap();

        // Second backup: /a/2 now read, /a/1 unread (must stay read), plus a new manga.
        let second = Backup {
            manga: vec![
                manga("/a", &[("/a/1", false), ("/a/2", true), ("/a/3", false)], false),
                manga("/b", &[("/b/1", false)], true),
            ],
            categories: vec![cat("reading", 0)],
            ..Default::default()
        };
        let report = restore(&s, &second).unwrap();
        assert_eq!(report.manga_added, 1);
        assert_eq!(report.chapters_added, 2);
        assert_eq!(report.chapters_newly_read, 1);

        let lib = s.library().unwrap();
        assert_eq!(lib.len(), 2, "/a stays in the Library even though the 2nd backup says not favorite");
        let a = lib.iter().find(|m| m.url == "/a").unwrap();
        let ch = s.chapters(a.id).unwrap();
        assert!(ch.iter().find(|c| c.url == "/a/1").unwrap().read);
        assert!(ch.iter().find(|c| c.url == "/a/2").unwrap().read);
        assert_eq!(a.categories.len(), 1);
        // Same history restored twice: Reading Time not doubled.
        assert_eq!(s.reading_time_by_manga().unwrap().iter().find(|r| r.1 == "/a").unwrap().2, 500);
    }

    fn saved(source: i64, name: &str, filter_list: &str) -> BackupSavedSearch {
        BackupSavedSearch { name: name.into(), query: format!("q-{name}"), filter_list: filter_list.into(), source }
    }

    #[test]
    fn restore_adds_saved_searches_once() {
        let (_d, _p, s) = store();
        s.save_search(42, "Romance", "mine", "[1]").unwrap();
        let backup = Backup {
            saved_searches: vec![
                saved(42, "romance", "[2]"),
                saved(42, "Isekai", "[3]"),
                saved(7, "Isekai", "[4]"),
                saved(7, "  ", "[5]"),
                saved(7, "No filters", ""),
            ],
            ..Default::default()
        };
        let report = restore(&s, &backup).unwrap();
        assert_eq!(report.saved_searches_added, 3);
        let at42 = s.saved_searches(42).unwrap();
        assert_eq!(at42.iter().map(|x| (x.name.as_str(), x.filters_json.as_str())).collect::<Vec<_>>(),
                   [("Romance", "[1]"), ("Isekai", "[3]")]);
        assert_eq!(at42[0].query, "mine");
        let at7 = s.saved_searches(7).unwrap();
        assert_eq!(at7.iter().map(|x| (x.name.as_str(), x.filters_json.as_str())).collect::<Vec<_>>(),
                   [("Isekai", "[4]"), ("No filters", "[]")]);
        assert_eq!(restore(&s, &backup).unwrap().saved_searches_added, 0);
    }

    fn feed(source: i64, global: bool, search: Option<BackupSavedSearch>) -> BackupFeed {
        BackupFeed { source, global: Some(global), saved_search: search }
    }

    /// "source" or "source:saved search name", every feed, in order; "(local)" marks a non-global one.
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
    fn restore_adds_feeds_and_their_saved_searches() {
        let (_tmp, _p, s) = store();
        let backup = Backup {
            // A feed's saved search needn't be in field 600: Komikku's restorer reads only the feed's copy.
            feeds: vec![feed(42, true, None), feed(42, true, Some(saved(42, "Romance", "[]"))), feed(7, false, None)],
            ..Default::default()
        };
        let report = restore(&s, &backup).unwrap();
        assert_eq!((report.feeds_added, report.saved_searches_added), (3, 1));
        assert_eq!(feed_list(&s), ["42", "42:Romance", "7(local)"]);
        assert_eq!(s.saved_searches(42).unwrap()[0].query, "q-Romance");
        let again = restore(&s, &backup).unwrap();
        assert_eq!((again.feeds_added, again.saved_searches_added), (0, 0));
        assert_eq!(feed_list(&s).len(), 3);
    }

    #[test]
    fn restore_matches_a_feeds_saved_search_by_source_and_name() {
        let (_tmp, _p, s) = store();
        let mine = s.save_search(42, "romance", "my own", "[]").unwrap();
        let backup = Backup { feeds: vec![feed(42, true, Some(saved(42, "Romance", "[]")))], ..Default::default() };
        let report = restore(&s, &backup).unwrap();
        assert_eq!((report.feeds_added, report.saved_searches_added), (1, 0));
        let feeds = s.feeds().unwrap();
        let search = feeds[0].saved.as_ref().unwrap();
        assert_eq!((search.id, search.query.as_str()), (mine, "my own"), "the one already here stays as it is");
    }

    #[test]
    fn two_feeds_with_the_same_saved_search_make_one() {
        let (_tmp, _p, s) = store();
        let backup = Backup {
            feeds: vec![feed(42, true, Some(saved(42, "Romance", "[]"))), feed(42, false, Some(saved(42, "Romance", "[]"))), feed(42, true, Some(saved(42, "ROMANCE", "[]")))],
            ..Default::default()
        };
        let report = restore(&s, &backup).unwrap();
        assert_eq!((report.feeds_added, report.saved_searches_added), (2, 1));
        assert_eq!(feed_list(&s), ["42:Romance", "42:Romance(local)"]);
    }

    #[test]
    fn a_feed_with_a_blank_saved_search_name_is_skipped() {
        let (_tmp, _p, s) = store();
        let backup = Backup { feeds: vec![feed(42, true, Some(saved(42, "  ", "[]"))), feed(9, true, None)], ..Default::default() };
        let report = restore(&s, &backup).unwrap();
        assert_eq!((report.feeds_added, report.saved_searches_added), (1, 0));
        assert_eq!(feed_list(&s), ["9"], "not turned into a Latest feed for Source 42");
    }

    #[test]
    fn a_feeds_empty_filter_list_is_stored_as_no_filters() {
        let (_tmp, _p, s) = store();
        restore(&s, &Backup { feeds: vec![feed(42, true, Some(saved(42, "Plain", "")))], ..Default::default() }).unwrap();
        assert_eq!(s.saved_searches(42).unwrap()[0].filters_json, "[]");
    }

    #[test]
    fn create_lists_feeds_in_order_with_the_search_embedded() {
        let (_tmp, _p, s) = store();
        let romance = s.save_search(42, "Romance", "love", r#"[{"_type":"TEXT"}]"#).unwrap();
        let a = s.add_feed(42, None, true).unwrap().unwrap();
        s.add_feed(42, Some(romance), true).unwrap();
        s.add_feed(7, None, false).unwrap();
        s.move_feed(a, false).unwrap();
        let out = create(&s).unwrap();
        let search = BackupSavedSearch { name: "Romance".into(), query: "love".into(), filter_list: r#"[{"_type":"TEXT"}]"#.into(), source: 42 };
        assert_eq!(out.feeds, [feed(42, true, Some(search)), feed(42, true, None), feed(7, false, None)]);
        // And back into an empty Profile.
        let (_tmp2, _p2, other) = store();
        restore(&other, &out).unwrap();
        assert_eq!(feed_list(&other), ["42:Romance", "42", "7(local)"]);
    }

    #[test]
    fn create_includes_every_saved_search() {
        let (_d, _p, s) = store();
        s.save_search(9, "B", "b", "[]").unwrap();
        s.save_search(5, "A", "a", "[]").unwrap();
        // Source 123 was never installed here (no `source` row): kept anyway.
        s.save_search(123, "C", "", "[]").unwrap();
        let out = create(&s).unwrap();
        assert_eq!(
            out.saved_searches.iter().map(|x| (x.source, x.name.as_str(), x.query.as_str())).collect::<Vec<_>>(),
            [(9, "B", "b"), (5, "A", "a"), (123, "C", "")]
        );
    }

    #[test]
    fn saved_search_json_passes_through_unchanged() {
        let (_d, _p, s) = store();
        let komikku = r#"[{"_type":"AUTOCOMPLETE","name":"Tags","state":["a","b"],"_cmaps":{"name":"java.lang.String"}}]"#;
        restore(&s, &Backup { saved_searches: vec![saved(3, "Tags", komikku)], ..Default::default() }).unwrap();
        assert_eq!(create(&s).unwrap().saved_searches[0].filter_list, komikku);
    }

    #[test]
    fn backup_contains_only_this_profile() {
        let dir = tempfile::tempdir().unwrap();
        let profiles = Profiles::open(DataDir::new(dir.path())).unwrap();
        let me = profiles.open_store(profiles.create("Me", None).unwrap().id).unwrap();
        let sib = profiles.open_store(profiles.create("Sibling", None).unwrap().id).unwrap();
        restore(&me, &Backup { manga: vec![manga("/mine", &[("/mine/1", true)], true)], ..Default::default() })
            .unwrap();
        restore(&sib, &Backup { manga: vec![manga("/theirs", &[("/t/1", true)], true)], ..Default::default() })
            .unwrap();
        let mine = create(&me).unwrap();
        assert_eq!(mine.manga.len(), 1);
        assert_eq!(mine.manga[0].url(), "/mine");
    }

    /// Full fidelity check against a real Mihon backup (set `INKREEL_TEST_BACKUP`).
    #[test]
    fn real_backup_restore_then_create_keeps_everything() {
        let Ok(path) = std::env::var("INKREEL_TEST_BACKUP") else { return };
        let original = Backup::read_file(path).unwrap();
        let (_d, _p, s) = store();
        let report = restore(&s, &original).unwrap();
        assert_eq!(report.manga_added, original.manga.len());
        let out = create(&s).unwrap();

        let key = |m: &BackupManga| (m.source_id(), m.url().to_owned());
        let out_by: HashMap<_, _> = out.manga.iter().map(|m| (key(m), m)).collect();
        // Every manga with library membership, history or tracking survives (Suwayomi dropped 13 of these).
        for m in &original.manga {
            if !(m.is_favorite() || !m.history.is_empty() || !m.tracking.is_empty()) {
                continue;
            }
            let o = out_by.get(&key(m)).unwrap_or_else(|| panic!("lost {}", m.title));
            assert_eq!(o.is_favorite(), m.is_favorite(), "{}", m.title);
            assert_eq!(o.chapters.len(), m.chapters.len(), "{}", m.title);
            let read = |x: &BackupManga| x.chapters.iter().filter(|c| c.read).count();
            assert_eq!(read(o), read(m), "{}", m.title);
            let dur = |x: &BackupManga| x.history.iter().map(|h| h.read_duration).sum::<i64>();
            assert_eq!(dur(o), dur(m), "reading time for {}", m.title);
            assert_eq!(o.viewer_flags, m.viewer_flags, "{}", m.title);
            let cat_names = |b: &Backup, x: &BackupManga| {
                let mut v: Vec<String> = x
                    .categories
                    .iter()
                    .filter_map(|o| b.categories.iter().rev().find(|c| c.order == *o).map(|c| c.name().to_owned()))
                    .collect();
                v.sort();
                v
            };
            assert_eq!(cat_names(&out, o), cat_names(&original, m), "{}", m.title);
        }
        assert_eq!(out.categories.len(), original.categories.len(), "no extra 'Default' category");
        assert_eq!(out.preferences.len(), original.preferences.len());
        assert_eq!(out.source_preferences.len(), original.source_preferences.len());
        // Repos are offered, not silently added.
        assert_eq!(report.new_repos.len(), original.extension_repos.len());
        assert!(out.extension_repos.is_empty());
        // The output must itself be a valid backup.
        Backup::decode_bytes(&out.encode_gzip().unwrap()).unwrap();
    }

    #[test]
    fn edits_travel_in_komikkus_fields() {
        let (_d, profiles, a) = store();
        restore(&a, &Backup { manga: vec![manga("/m", &[("/c1", false)], true)], ..Default::default() }).unwrap();
        let id = a.library().unwrap()[0].id;
        let edit = MangaEdit {
            title: Some("Mine".into()),
            author: Some("Me".into()),
            artist: Some("Also me".into()),
            description: Some("Text".into()),
            genre: Some(vec!["X".into(), "Y".into()]),
            status: Some(6),
            cover: Some(CustomCover::Url("https://mine/c.jpg".into())),
        };
        a.set_manga_edit(id, &edit).unwrap();
        // Through the file's bytes, as the phone would read it.
        let bytes = create(&a).unwrap().encode_to_vec();
        let out = Backup::decode(bytes.as_slice()).unwrap();
        let m = &out.manga[0];
        assert_eq!((m.title.as_str(), m.status, m.author.as_deref()), ("/m", 0, None), "the Source's own values stay");
        assert_eq!((m.custom_title.as_deref(), m.custom_status), (Some("Mine"), 6));
        assert_eq!((m.custom_author.as_deref(), m.custom_artist.as_deref()), (Some("Me"), Some("Also me")));
        assert_eq!((m.custom_description.as_deref(), m.custom_genre.as_slice()), (Some("Text"), &["X".to_owned(), "Y".to_owned()][..]));
        assert_eq!(m.custom_thumbnail_url.as_deref(), Some("https://mine/c.jpg"));

        let b = profiles.open_store(profiles.create("B", None).unwrap().id).unwrap();
        restore(&b, &out).unwrap();
        assert_eq!(b.manga_edit(b.library().unwrap()[0].id).unwrap(), edit);

        // A picture file has no place in a Backup.
        a.set_manga_edit(id, &MangaEdit { cover: Some(CustomCover::File), ..Default::default() }).unwrap();
        assert_eq!(create(&a).unwrap().manga[0].custom_thumbnail_url, None);
    }

    #[test]
    fn restore_adds_only_missing_edits() {
        let (_d, _p, a) = store();
        let phone = BackupManga {
            custom_title: Some("Phone title".into()),
            custom_author: Some("Phone author".into()),
            custom_artist: Some("  ".into()),
            custom_thumbnail_url: Some("https://phone/c.jpg".into()),
            ..manga("/m", &[("/c1", false)], true)
        };
        restore(&a, &Backup { manga: vec![manga("/m", &[("/c1", false)], true)], ..Default::default() }).unwrap();
        let id = a.library().unwrap()[0].id;
        a.set_manga_edit(id, &MangaEdit { title: Some("Here".into()), cover: Some(CustomCover::File), ..Default::default() }).unwrap();
        a.save_custom_cover(id, &CustomCover::File, b"pic").unwrap();
        let want = MangaEdit {
            title: Some("Here".into()),
            author: Some("Phone author".into()),
            cover: Some(CustomCover::File),
            ..Default::default()
        };
        for _ in 0..2 {
            restore(&a, &Backup { manga: vec![phone.clone()], ..Default::default() }).unwrap();
            assert_eq!(a.manga_edit(id).unwrap(), want);
        }
        assert_eq!(std::fs::read(a.custom_cover_path(id, &CustomCover::File)).unwrap(), b"pic");
    }

    #[test]
    fn hidden_categories_travel_but_never_change_one_that_is_here() {
        let (_a, _pa, from) = store();
        for (name, hidden) in [("Shelf", true), ("Reading", false), ("Mine", true)] {
            let id = from.create_category(name).unwrap();
            from.set_category_hidden(id, hidden).unwrap();
        }
        let out = Backup::decode_bytes(&create(&from).unwrap().encode_gzip().unwrap()).unwrap();
        let (_b, _pb, to) = store();
        to.create_category("Mine").unwrap();
        restore(&to, &out).unwrap();
        let mut got: Vec<_> = to.categories().unwrap().into_iter().map(|c| (c.name, c.hidden)).collect();
        got.sort();
        assert_eq!(got, [("Mine".to_owned(), false), ("Reading".to_owned(), false), ("Shelf".to_owned(), true)]);
    }

    #[test]
    fn source_settings_changed_here_go_over_the_phones() {
        use tachibk::{PrefValue, Preference, SourcePreferences};
        let sp = |source: &str, prefs: &[(&str, PrefValue)]| SourcePreferences {
            source_key: source.into(),
            prefs: prefs.iter().map(|(k, v)| Preference { key: (*k).into(), value: v.clone() }).collect(),
        };
        let text = |v: &str| PrefValue::String(v.into());
        let (_d, _p, store) = store();
        let phone = Backup {
            source_preferences: vec![sp("source_1", &[("lang", text("en")), ("saver", PrefValue::Bool(true))]).encode_raw()],
            ..Default::default()
        };
        restore(&store, &phone).unwrap();
        store.merge_source_prefs(&[sp("source_1", &[("lang", text("ko")), ("new", text("x"))]), sp("source_2", &[("q", text("hd"))])]).unwrap();
        store.merge_source_prefs(&[sp("source_3", &[])]).unwrap();
        let want = vec![
            sp("source_1", &[("lang", text("ko")), ("saver", PrefValue::Bool(true)), ("new", text("x"))]),
            sp("source_2", &[("q", text("hd"))]),
        ];
        assert_eq!(store.source_prefs().unwrap(), want);
        assert_eq!(create(&store).unwrap().decoded_source_preferences(), want);
        // A Restore alone (settings left out) keeps what's here.
        restore(&store, &phone).unwrap();
        assert_eq!(store.source_prefs().unwrap(), want);
    }
}
