//! One Profile's storage: Library, chapters, categories, history, settings.

use std::path::PathBuf;

use rusqlite::{Connection, OptionalExtension, params};

use crate::{DataDir, Result, now_millis, schema};

pub struct ProfileStore {
    pub(crate) db: Connection,
    pub(crate) dir: PathBuf,
    profile_id: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Category {
    pub id: i64,
    pub name: String,
    pub sort: i64,
    /// No tab in the Library, and manga only in hidden categories aren't listed there.
    pub hidden: bool,
}

/// A manga as shown: the person's edits (Edit info) laid over the Source's values.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LibraryEntry {
    pub id: i64,
    pub source: i64,
    pub url: String,
    pub title: String,
    pub author: Option<String>,
    pub artist: Option<String>,
    pub description: Option<String>,
    pub genre: Vec<String>,
    pub status: i32,
    pub thumbnail_url: Option<String>,
    pub favorite: bool,
    pub viewer_flags: Option<i32>,
    pub total_chapters: i64,
    pub unread_chapters: i64,
    pub categories: Vec<i64>,
    /// Last time any chapter was read (epoch millis), 0 if never.
    pub last_read: i64,
    pub date_added: i64,
    /// Chapters with a Download.
    pub downloaded_chapters: i64,
    /// Chapters with Mihon's chapter bookmark.
    pub bookmarked_chapters: i64,
    /// Any chapter read or opened (Mihon's "Started").
    pub started: bool,
    /// The Source's own title: what the runner is asked for and Downloads are filed under.
    pub source_title: String,
    /// The Source's own status: whether Library Update checks it.
    pub source_status: i32,
    /// Shown instead of `thumbnail_url` (always the Source's) when set.
    pub custom_cover: Option<crate::CustomCover>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChapterInfo {
    pub id: i64,
    pub manga_id: i64,
    pub url: String,
    pub name: String,
    pub scanlator: Option<String>,
    pub read: bool,
    pub bookmark: bool,
    pub last_page_read: i64,
    pub date_upload: i64,
    pub chapter_number: f64,
    pub source_order: i64,
}

/// One line of the History screen: a manga and the chapter of it read most recently.
#[derive(Clone, Debug, PartialEq)]
pub struct HistoryEntry {
    pub manga_id: i64,
    pub title: String,
    /// The chapter read last; `None` if it's no longer in the chapter list.
    pub chapter: Option<ChapterInfo>,
    /// The chapter's url as stored in the history (kept when the chapter itself is gone).
    pub chapter_url: String,
    /// When it was read (epoch millis).
    pub last_read: i64,
}

/// Manga details as reported by a Source (used when adding/updating from the runner).
#[derive(Clone, Debug, Default)]
pub struct MangaDetails {
    pub source: i64,
    pub url: String,
    pub title: String,
    pub artist: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    pub genre: Vec<String>,
    pub status: i32,
    pub thumbnail_url: Option<String>,
}

/// A chapter as reported by a Source.
#[derive(Clone, Debug, Default)]
pub struct SourceChapter {
    pub url: String,
    pub name: String,
    pub scanlator: Option<String>,
    pub date_upload: i64,
    pub chapter_number: f64,
    /// Position in the Source's list (0 = newest), as Mihon stores it.
    pub source_order: i64,
}

/// Setting: "1" shows a merged manga's Sources in the Library next to it.
pub const SHOW_MERGED_SOURCES_KEY: &str = "library_show_merged_sources";

// Chapter counts leave out scanlators the manga hides (Mihon does the same).
const LIBRARY_SELECT: &str = r#"
SELECT m.id, m.source, m.url, COALESCE(e.title, m.title), COALESCE(e.author, m.author),
       COALESCE(e.description, m.description), COALESCE(e.genre, m.genre), COALESCE(e.status, m.status),
       m.thumbnail_url, m.favorite, m.viewer_flags,
       (SELECT COUNT(*) FROM chapter c WHERE c.manga_id = m.id AND #SHOWN#),
       (SELECT COUNT(*) FROM chapter c WHERE c.manga_id = m.id AND c.read = 0 AND #SHOWN#),
       (SELECT group_concat(category_id) FROM manga_category mc WHERE mc.manga_id = m.id),
       (SELECT COALESCE(MAX(last_read), 0) FROM history h WHERE h.manga_id = m.id),
       m.date_added,
       (SELECT COUNT(*) FROM download d JOIN chapter c ON c.id = d.chapter_id WHERE c.manga_id = m.id AND #SHOWN#),
       (SELECT COUNT(*) FROM chapter c WHERE c.manga_id = m.id AND c.bookmark = 1 AND #SHOWN#),
       EXISTS (SELECT 1 FROM chapter c WHERE c.manga_id = m.id AND (c.read = 1 OR c.last_page_read > 0) AND #SHOWN#),
       COALESCE(e.artist, m.artist), m.title, m.status, e.cover_file, e.cover_url
FROM manga m LEFT JOIN manga_edit e ON e.manga_id = m.id
"#;

fn library_select() -> String {
    LIBRARY_SELECT.replace(
        "#SHOWN#",
        "(m.excluded_scanlators = '[]' OR c.scanlator IS NULL OR c.scanlator NOT IN (SELECT value FROM json_each(m.excluded_scanlators)))",
    )
}

fn entry_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<LibraryEntry> {
    let genre: String = r.get(6)?;
    let cats: Option<String> = r.get(13)?;
    Ok(LibraryEntry {
        id: r.get(0)?,
        source: r.get(1)?,
        url: r.get(2)?,
        title: r.get(3)?,
        author: r.get(4)?,
        description: r.get(5)?,
        genre: serde_json::from_str(&genre).unwrap_or_default(),
        status: r.get(7)?,
        thumbnail_url: r.get(8)?,
        favorite: r.get(9)?,
        viewer_flags: r.get(10)?,
        total_chapters: r.get(11)?,
        unread_chapters: r.get(12)?,
        categories: cats
            .map(|s| s.split(',').filter_map(|x| x.parse().ok()).collect())
            .unwrap_or_default(),
        last_read: r.get(14)?,
        date_added: r.get(15)?,
        downloaded_chapters: r.get(16)?,
        bookmarked_chapters: r.get(17)?,
        started: r.get(18)?,
        artist: r.get(19)?,
        source_title: r.get(20)?,
        source_status: r.get(21)?,
        custom_cover: crate::edit::cover_from_row(r, 22)?,
    })
}

fn chapter_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<ChapterInfo> {
    Ok(ChapterInfo {
        id: r.get(0)?,
        manga_id: r.get(1)?,
        url: r.get(2)?,
        name: r.get(3)?,
        scanlator: r.get(4)?,
        read: r.get(5)?,
        bookmark: r.get(6)?,
        last_page_read: r.get(7)?,
        date_upload: r.get(8)?,
        chapter_number: r.get(9)?,
        source_order: r.get(10)?,
    })
}

/// The manga whose chapters are manga `?1`'s: itself, and for a merged manga its Sources.
pub(crate) const OWNERS: &str =
    "(SELECT ?1 UNION SELECT manga_id FROM merged WHERE merge_id = ?1 AND manga_source != 6969 AND manga_id IS NOT NULL)";

/// The merged manga that manga `X` is a Source of, in the Library or not (one in it first), or
/// NULL (`X` is replaced): a merged manga is one manga either way.
pub(crate) const MERGED_OF: &str = "(SELECT r.merge_id FROM merged r JOIN manga mm ON mm.id = r.merge_id      WHERE r.manga_id = X AND r.manga_source != 6969 ORDER BY mm.favorite DESC, mm.date_added, mm.id LIMIT 1)";

/// [`MERGED_OF`], only a merged manga in the Library (the one Library Update checks `X` for).
pub(crate) const MERGED_IN_LIBRARY_OF: &str = "(SELECT r.merge_id FROM merged r JOIN manga mm ON mm.id = r.merge_id      WHERE r.manga_id = X AND r.manga_source != 6969 AND mm.favorite = 1 ORDER BY mm.date_added, mm.id LIMIT 1)";

const CHAPTER_SELECT: &str = "SELECT id, manga_id, url, name, scanlator, read, bookmark, last_page_read, \
     date_upload, chapter_number, source_order FROM chapter";

/// Runs `f` again while SQLite answers "busy", starting no new try after 5 seconds (one started
/// just before may still wait out the connection's own busy timeout).
///
/// The busy timeout alone doesn't cover opening a database: switching a file to WAL takes a read
/// lock and then wants to write, and where two connections do that at once SQLite fails one at
/// once rather than wait, since waiting could deadlock. Which one loses is a matter of timing,
/// so it showed up every time under Wine and now and then on Linux. Only that case has been
/// seen; the other statements of opening are wrapped too, to be safe.
///
/// Only for a statement run outside a transaction: inside one, a refusal doesn't go away by
/// trying the statement again (the whole transaction would have to start again).
pub(crate) fn while_busy<T>(mut f: impl FnMut() -> rusqlite::Result<T>) -> rusqlite::Result<T> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        match f() {
            Err(rusqlite::Error::SqliteFailure(e, _))
                if e.code == rusqlite::ErrorCode::DatabaseBusy && std::time::Instant::now() < deadline =>
            {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            r => return r,
        }
    }
}

/// Profiles made before 1.4 have no `category.hidden`.
fn add_category_hidden(db: &Connection) -> Result<()> {
    let there = || {
        while_busy(|| db.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('category') WHERE name = 'hidden')", [], |r| r.get::<_, bool>(0)))
    };
    if !there()?
        && let Err(e) = while_busy(|| db.execute_batch("ALTER TABLE category ADD COLUMN hidden INTEGER NOT NULL DEFAULT 0"))
        // Another connection (Library Update, Downloads) may have added it just now.
        && !there()?
    {
        return Err(e.into());
    }
    Ok(())
}

impl ProfileStore {
    pub fn open(data: &DataDir, profile_id: i64) -> Result<Self> {
        let dir = data.profile_dir(profile_id);
        std::fs::create_dir_all(&dir)?;
        let db = Connection::open(dir.join("profile.db"))?;
        // Background work (Library Update, Downloads) opens its own connection; wait for a
        // writer rather than failing with SQLITE_BUSY.
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        while_busy(|| db.pragma_update(None, "journal_mode", "WAL"))?;
        db.pragma_update(None, "synchronous", "NORMAL")?;
        while_busy(|| db.execute_batch(schema::PROFILE))?;
        add_category_hidden(&db)?;
        Ok(Self { db, dir, profile_id })
    }

    /// A transaction for writing, holding the write lock from the start. One begun the default
    /// way takes it at its first write; if another connection (a Library Update, Downloads)
    /// wrote after this one's first read, SQLite then refuses at once, whatever the busy
    /// timeout. Taken at the start, the busy timeout waits for the other writer instead.
    pub(crate) fn write_tx(&self) -> rusqlite::Result<rusqlite::Transaction<'_>> {
        rusqlite::Transaction::new_unchecked(&self.db, rusqlite::TransactionBehavior::Immediate)
    }

    pub fn profile_id(&self) -> i64 {
        self.profile_id
    }

    pub fn covers_dir(&self) -> PathBuf {
        self.dir.join("covers")
    }

    /// Where this Profile's extension runner keeps its Extensions and Source settings (ADR 0003).
    pub fn runner_dir(&self) -> PathBuf {
        self.dir.join("runner")
    }

    pub fn downloads_dir(&self) -> PathBuf {
        self.dir.join("downloads")
    }

    /// Where a chapter's CBZ goes: `downloads/<Source>/<Manga>/<Chapter>.cbz` (like Mihon).
    pub fn download_target(&self, source_name: &str, manga_title: &str, chapter: &ChapterInfo) -> PathBuf {
        let mut file = String::new();
        if let Some(s) = chapter.scanlator.as_deref().filter(|s| !s.is_empty()) {
            file.push_str(s);
            file.push('_');
        }
        file.push_str(&chapter.name);
        self.downloads_dir()
            .join(safe_name(source_name))
            .join(safe_name(manga_title))
            .join(format!("{}_{}.cbz", safe_name(&file), chapter.id))
    }

    pub fn record_download(&self, chapter_id: i64, path: &std::path::Path, pages: i64, bytes: i64) -> Result<()> {
        self.db.execute(
            "INSERT OR REPLACE INTO download (chapter_id, path, pages, bytes, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![chapter_id, path.to_string_lossy(), pages, bytes, crate::now_millis()],
        )?;
        Ok(())
    }

    /// The chapter's CBZ, if it's downloaded and the file is still there.
    pub fn download_path(&self, chapter_id: i64) -> Result<Option<PathBuf>> {
        let p: Option<String> =
            self.db.query_row("SELECT path FROM download WHERE chapter_id = ?1", [chapter_id], |r| r.get(0)).optional()?;
        Ok(p.map(PathBuf::from).filter(|p| p.is_file()))
    }

    /// Chapter ids of this manga that are downloaded.
    pub fn downloaded_chapters(&self, manga_id: i64) -> Result<std::collections::HashSet<i64>> {
        let mut stmt = self.db.prepare(
            &format!("SELECT d.chapter_id FROM download d JOIN chapter c ON c.id = d.chapter_id WHERE c.manga_id IN {OWNERS}"),
        )?;
        let ids = stmt.query_map([manga_id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(ids)
    }

    /// Forget a download and delete its file (only files inside this Profile's downloads folder).
    pub fn delete_download(&self, chapter_id: i64) -> Result<()> {
        let p: Option<String> =
            self.db.query_row("SELECT path FROM download WHERE chapter_id = ?1", [chapter_id], |r| r.get(0)).optional()?;
        if let Some(p) = p.map(PathBuf::from) {
            if p.starts_with(self.downloads_dir()) {
                let _ = std::fs::remove_file(&p);
                // Tidy empty manga/source folders.
                let mut dir = p.parent();
                while let Some(d) = dir.filter(|d| *d != self.downloads_dir()) {
                    if std::fs::remove_dir(d).is_err() {
                        break;
                    }
                    dir = d.parent();
                }
            }
        }
        self.db.execute("DELETE FROM download WHERE chapter_id = ?1", [chapter_id])?;
        Ok(())
    }

    /// (downloaded chapters, total bytes).
    pub fn download_totals(&self) -> Result<(i64, i64)> {
        Ok(self.db.query_row("SELECT COUNT(*), COALESCE(SUM(bytes), 0) FROM download", [], |r| Ok((r.get(0)?, r.get(1)?)))?)
    }

    // ---- categories -------------------------------------------------------------------------

    pub fn categories(&self) -> Result<Vec<Category>> {
        let mut stmt = self.db.prepare("SELECT id, name, sort, hidden FROM category ORDER BY sort, id")?;
        let rows = stmt.query_map([], |r| Ok(Category { id: r.get(0)?, name: r.get(1)?, sort: r.get(2)?, hidden: r.get(3)? }))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn create_category(&self, name: &str) -> Result<i64> {
        if let Some(id) = self
            .db
            .query_row("SELECT id FROM category WHERE name = ?1", [name], |r| r.get(0))
            .optional()?
        {
            return Ok(id);
        }
        let sort: i64 =
            self.db.query_row("SELECT COALESCE(MAX(sort) + 1, 0) FROM category", [], |r| r.get(0))?;
        self.db.execute("INSERT INTO category (name, sort) VALUES (?1, ?2)", params![name, sort])?;
        Ok(self.db.last_insert_rowid())
    }

    pub fn set_category_hidden(&self, id: i64, hidden: bool) -> Result<()> {
        self.db.execute("UPDATE category SET hidden = ?1 WHERE id = ?2", params![hidden, id])?;
        Ok(())
    }

    pub fn delete_category(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM category WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Renames a category. `Ok(false)` when another category already has that name (names
    /// are unique, as in Mihon); renaming to its own name, or only changing case, is fine.
    pub fn rename_category(&self, id: i64, name: &str) -> Result<bool> {
        let taken: bool = self.db.query_row(
            "SELECT EXISTS (SELECT 1 FROM category WHERE name = ?1 AND id != ?2)",
            params![name, id],
            |r| r.get(0),
        )?;
        if taken {
            return Ok(false);
        }
        self.db.execute("UPDATE category SET name = ?1 WHERE id = ?2", params![name, id])?;
        Ok(true)
    }

    /// Moves a category `delta` places (−1 = one up, +1 = one down), clamped to the ends.
    /// Afterwards the sort values are dense (0, 1, 2…), whatever they were before.
    pub fn move_category(&self, id: i64, delta: i64) -> Result<()> {
        // Read inside the transaction, so another connection can't change the order meanwhile.
        let tx = self.write_tx()?;
        let mut ids: Vec<i64> = self.categories()?.into_iter().map(|c| c.id).collect();
        let Some(from) = ids.iter().position(|&c| c == id) else { return Ok(()) };
        let to = (from as i64 + delta).clamp(0, ids.len() as i64 - 1) as usize;
        let moved = ids.remove(from);
        ids.insert(to, moved);
        for (sort, id) in ids.iter().enumerate() {
            tx.execute("UPDATE category SET sort = ?1 WHERE id = ?2", params![sort as i64, id])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn set_manga_categories(&self, manga_id: i64, categories: &[i64]) -> Result<()> {
        let tx = self.write_tx()?;
        tx.execute("DELETE FROM manga_category WHERE manga_id = ?1", [manga_id])?;
        for c in categories {
            tx.execute(
                "INSERT OR IGNORE INTO manga_category (manga_id, category_id) VALUES (?1, ?2)",
                params![manga_id, c],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    // ---- library ----------------------------------------------------------------------------

    /// Manga in the Library (favorites), newest first within the UI's chosen sort.
    /// The Library as it's shown: a merged manga stands for its Sources, which are left out
    /// (unless the person asked to see them too, setting [`SHOW_MERGED_SOURCES_KEY`]), also
    /// when it's out of the Library itself.
    pub fn library(&self) -> Result<Vec<LibraryEntry>> {
        let mut all = self.library_all()?;
        if self.setting(SHOW_MERGED_SOURCES_KEY)?.as_deref() != Some("1") {
            let hidden = self.merged_sources()?;
            all.retain(|m| !hidden.contains(&m.id));
        }
        Ok(all)
    }

    /// Every manga in the Library, the Sources of merged manga included.
    pub fn library_all(&self) -> Result<Vec<LibraryEntry>> {
        let sql = format!("{} WHERE m.favorite = 1 ORDER BY COALESCE(e.title, m.title) COLLATE NOCASE", library_select());
        let mut stmt = self.db.prepare(&sql)?;
        let rows = stmt.query_map([], entry_from_row)?;
        let mut all: Vec<LibraryEntry> = rows.collect::<Result<_, _>>()?;
        for m in all.iter_mut().filter(|m| m.source == crate::MERGED_SOURCE) {
            self.fill_merged_counts(m)?;
        }
        Ok(all)
    }

    /// Sources of merged manga in the Library that aren't in the Library themselves (as
    /// after restoring a phone Backup): they too are read from, so need their Extensions.
    pub fn merged_sources_outside(&self) -> Result<Vec<LibraryEntry>> {
        let sql = format!(
            "{} WHERE m.favorite = 0 AND m.source != 6969 AND m.id IN
               (SELECT r.manga_id FROM merged r JOIN manga mm ON mm.id = r.merge_id WHERE mm.favorite = 1)",
            library_select()
        );
        let mut stmt = self.db.prepare(&sql)?;
        let rows = stmt.query_map([], entry_from_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn manga(&self, id: i64) -> Result<Option<LibraryEntry>> {
        let sql = format!("{} WHERE m.id = ?1", library_select());
        let mut found = self.db.query_row(&sql, [id], entry_from_row).optional()?;
        if let Some(m) = found.as_mut().filter(|m| m.source == crate::MERGED_SOURCE) {
            self.fill_merged_counts(m)?;
        }
        Ok(found)
    }

    pub fn find_manga(&self, source: i64, url: &str) -> Result<Option<i64>> {
        Ok(self
            .db
            .query_row("SELECT id FROM manga WHERE source = ?1 AND url = ?2", params![source, url], |r| r.get(0))
            .optional()?)
    }

    /// Insert or refresh a manga's details from its Source. Returns the manga id.
    /// Existing Library membership, categories and progress are kept.
    pub fn upsert_manga(&self, d: &MangaDetails) -> Result<i64> {
        let genre = serde_json::to_string(&d.genre).unwrap_or_else(|_| "[]".into());
        self.db.execute(
            r#"INSERT INTO manga (source, url, title, artist, author, description, genre, status, thumbnail_url, initialized)
               VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1)
               ON CONFLICT (source, url) DO UPDATE SET
                 title = CASE WHEN excluded.title != '' THEN excluded.title ELSE title END,
                 artist = COALESCE(excluded.artist, artist),
                 author = COALESCE(excluded.author, author),
                 description = COALESCE(excluded.description, description),
                 genre = CASE WHEN excluded.genre != '[]' THEN excluded.genre ELSE genre END,
                 status = CASE WHEN excluded.status != 0 THEN excluded.status ELSE status END,
                 thumbnail_url = COALESCE(excluded.thumbnail_url, thumbnail_url),
                 initialized = 1"#,
            params![d.source, d.url, d.title, d.artist, d.author, d.description, genre, d.status, d.thumbnail_url],
        )?;
        let id = self.find_manga(d.source, &d.url)?.expect("just inserted");
        // A finished series isn't checked by Library Update any more, so it can't be failing.
        if crate::watch::FINISHED_STATUSES.contains(&d.status) {
            self.clear_update_failure(id)?;
        }
        Ok(id)
    }

    pub fn set_favorite(&self, manga_id: i64, favorite: bool) -> Result<()> {
        let now = now_millis();
        self.db.execute(
            "UPDATE manga SET favorite = ?1, favorite_modified_at = ?2,
               date_added = CASE WHEN ?1 = 1 AND date_added = 0 THEN ?2 ELSE date_added END
             WHERE id = ?3",
            params![favorite, now, manga_id],
        )?;
        if !favorite {
            // Out of the Library = no longer checked by Library Update (unless it's a Source of
            // a merged manga in it).
            self.forget_failures_unchecked(Some(manga_id))?;
        }
        Ok(())
    }

    pub fn set_viewer_flags(&self, manga_id: i64, flags: Option<i32>) -> Result<()> {
        self.db.execute("UPDATE manga SET viewer_flags = ?1 WHERE id = ?2", params![flags, manga_id])?;
        Ok(())
    }

    pub fn set_source_name(&self, source: i64, name: &str) -> Result<()> {
        self.db.execute(
            "INSERT INTO source (id, name) VALUES (?1, ?2) ON CONFLICT(id) DO UPDATE SET name = excluded.name",
            params![source, name],
        )?;
        Ok(())
    }

    pub fn source_name(&self, source: i64) -> Result<Option<String>> {
        Ok(self.db.query_row("SELECT name FROM source WHERE id = ?1", [source], |r| r.get(0)).optional()?)
    }

    // ---- chapters ---------------------------------------------------------------------------

    /// Chapters newest-first (Source order).
    pub fn chapters(&self, manga_id: i64) -> Result<Vec<ChapterInfo>> {
        let sql = format!("{CHAPTER_SELECT} WHERE manga_id = ?1 ORDER BY source_order ASC, chapter_number DESC");
        let mut stmt = self.db.prepare(&sql)?;
        let rows = stmt.query_map([manga_id], chapter_from_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// [`Self::chapters`] without the scanlators this manga hides (Mihon's "Filter scanlators").
    /// This is the list to read from: Continue, the reader and Home all skip hidden ones.
    ///
    /// For a merged manga: its Sources' chapters as one list (see [`crate::merge::gather`]).
    pub fn chapters_shown(&self, manga_id: i64) -> Result<Vec<ChapterInfo>> {
        if self.is_merged(manga_id)? {
            return Ok(self.gathered(manga_id)?.shown);
        }
        let hidden = self.excluded_scanlators(manga_id)?;
        let mut list = self.chapters(manga_id)?;
        if !hidden.is_empty() {
            list.retain(|c| c.scanlator.as_ref().is_none_or(|s| !hidden.contains(s)));
        }
        Ok(list)
    }

    /// Scanlators whose chapters this manga hides (kept in Backups as `excludedScanlators`).
    pub fn excluded_scanlators(&self, manga_id: i64) -> Result<Vec<String>> {
        let json: Option<String> = self
            .db
            .query_row("SELECT excluded_scanlators FROM manga WHERE id = ?1", [manga_id], |r| r.get(0))
            .optional()?;
        Ok(json.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default())
    }

    pub fn set_excluded_scanlators(&self, manga_id: i64, scanlators: &[String]) -> Result<()> {
        let json = serde_json::to_string(scanlators).unwrap_or_else(|_| "[]".into());
        self.db.execute("UPDATE manga SET excluded_scanlators = ?1 WHERE id = ?2", params![json, manga_id])?;
        Ok(())
    }

    /// Mihon's `chapterFlags`: how the chapter list is sorted and filtered (see [`crate::ChapterView`]).
    pub fn chapter_view(&self, manga_id: i64) -> Result<crate::ChapterView> {
        let flags: Option<i64> =
            self.db.query_row("SELECT chapter_flags FROM manga WHERE id = ?1", [manga_id], |r| r.get(0)).optional()?;
        Ok(crate::ChapterView(flags.unwrap_or(0)))
    }

    pub fn set_chapter_view(&self, manga_id: i64, view: crate::ChapterView) -> Result<()> {
        self.db.execute("UPDATE manga SET chapter_flags = ?1 WHERE id = ?2", params![view.0, manga_id])?;
        Ok(())
    }

    pub fn chapter(&self, id: i64) -> Result<Option<ChapterInfo>> {
        let sql = format!("{CHAPTER_SELECT} WHERE id = ?1");
        Ok(self.db.query_row(&sql, [id], chapter_from_row).optional()?)
    }

    /// Merge a Source's chapter list into the stored one. Returns how many chapters are new.
    /// Chapters the Source no longer lists are kept (with their progress).
    pub fn sync_chapters(&self, manga_id: i64, chapters: &[SourceChapter]) -> Result<usize> {
        let tx = self.write_tx()?;
        let now = now_millis();
        let mut new = 0;
        for c in chapters {
            let exists: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM chapter WHERE manga_id = ?1 AND url = ?2)",
                params![manga_id, c.url],
                |r| r.get(0),
            )?;
            tx.execute(
                r#"INSERT INTO chapter (manga_id, url, name, scanlator, date_fetch, date_upload, chapter_number, source_order)
                   VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                   ON CONFLICT (manga_id, url) DO UPDATE SET
                     name = excluded.name, scanlator = excluded.scanlator,
                     date_upload = CASE WHEN excluded.date_upload > 0 THEN excluded.date_upload ELSE date_upload END,
                     chapter_number = excluded.chapter_number, source_order = excluded.source_order"#,
                params![manga_id, c.url, c.name, c.scanlator, now, c.date_upload, c.chapter_number, c.source_order],
            )?;
            if !exists {
                new += 1;
            }
        }
        tx.commit()?;
        Ok(new)
    }

    pub fn set_chapters_read(&self, chapter_ids: &[i64], read: bool) -> Result<()> {
        let tx = self.write_tx()?;
        for id in chapter_ids {
            tx.execute(
                "UPDATE chapter SET read = ?1, last_page_read = CASE WHEN ?1 THEN 0 ELSE last_page_read END WHERE id = ?2",
                params![read, id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn set_bookmark(&self, chapter_id: i64, bookmark: bool) -> Result<()> {
        self.db.execute("UPDATE chapter SET bookmark = ?1 WHERE id = ?2", params![bookmark, chapter_id])?;
        Ok(())
    }

    /// Record reading progress: the page reached, whether the chapter is finished,
    /// and time spent (added to the chapter's Reading Time).
    pub fn record_progress(&self, chapter_id: i64, page: i64, finished: bool, spent_ms: i64) -> Result<()> {
        let tx = self.write_tx()?;
        let Some(ch) = self.chapter(chapter_id)? else { return Ok(()) };
        if finished {
            tx.execute("UPDATE chapter SET read = 1, last_page_read = 0 WHERE id = ?1", [chapter_id])?;
        } else if !ch.read {
            tx.execute("UPDATE chapter SET last_page_read = ?1 WHERE id = ?2", params![page, chapter_id])?;
        }
        tx.execute(
            r#"INSERT INTO history (manga_id, chapter_url, last_read, read_duration) VALUES (?1, ?2, ?3, ?4)
               ON CONFLICT (manga_id, chapter_url) DO UPDATE SET
                 last_read = excluded.last_read, read_duration = read_duration + excluded.read_duration"#,
            params![ch.manga_id, ch.url, now_millis(), spent_ms.max(0)],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Reading history, newest first: one entry per manga, for the chapter read most recently
    /// (like Mihon's History). Entries removed from History (`last_read` = 0) are left out.
    pub fn history(&self, limit: i64) -> Result<Vec<HistoryEntry>> {
        // SQLite fills the bare columns from the row that has the MAX().
        let mut stmt = self.db.prepare(
            // What's read on a Source of a merged manga is listed under the merged manga.
            &format!(
                "WITH hh AS (SELECT h.*, COALESCE({merged}, h.manga_id) AS shown FROM history h WHERE h.last_read > 0)
                 SELECT hh.shown, COALESCE(e.title, m.title), hh.chapter_url, MAX(hh.last_read) AS t,
                        c.id, c.manga_id, c.url, c.name, c.scanlator, c.read, c.bookmark, c.last_page_read,
                        c.date_upload, c.chapter_number, c.source_order
                 FROM hh
                 JOIN manga m ON m.id = hh.shown
                 LEFT JOIN manga_edit e ON e.manga_id = m.id
                 LEFT JOIN chapter c ON c.manga_id = hh.manga_id AND c.url = hh.chapter_url
                 GROUP BY hh.shown
                 ORDER BY t DESC
                 LIMIT ?1",
                merged = MERGED_OF.replace('X', "h.manga_id")
            ),
        )?;
        let rows = stmt.query_map([limit], |r| {
            let chapter = match r.get::<_, Option<i64>>(4)? {
                Some(id) => Some(ChapterInfo {
                    id,
                    manga_id: r.get(5)?,
                    url: r.get(6)?,
                    name: r.get(7)?,
                    scanlator: r.get(8)?,
                    read: r.get(9)?,
                    bookmark: r.get(10)?,
                    last_page_read: r.get(11)?,
                    date_upload: r.get(12)?,
                    chapter_number: r.get(13)?,
                    source_order: r.get(14)?,
                }),
                None => None,
            };
            Ok(HistoryEntry { manga_id: r.get(0)?, title: r.get(1)?, chapter_url: r.get(2)?, last_read: r.get(3)?, chapter })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Take a manga off the History screen. Like Mihon, this resets when it was read rather
    /// than deleting the rows, so its Reading Time stays in Stats.
    pub fn remove_from_history(&self, manga_id: i64) -> Result<()> {
        self.db.execute(&format!("UPDATE history SET last_read = 0 WHERE manga_id IN {OWNERS}"), [manga_id])?;
        Ok(())
    }

    /// Total Reading Time per manga (millis), most-read first. Includes manga no longer in the Library.
    pub fn reading_time_by_manga(&self) -> Result<Vec<(i64, String, i64)>> {
        let mut stmt = self.db.prepare(
            &format!(
                "WITH hh AS (SELECT h.read_duration, COALESCE({merged}, h.manga_id) AS shown FROM history h)
                 SELECT m.id, COALESCE(e.title, m.title), SUM(hh.read_duration) AS t
                 FROM hh JOIN manga m ON m.id = hh.shown LEFT JOIN manga_edit e ON e.manga_id = m.id
                 GROUP BY m.id HAVING t > 0 ORDER BY t DESC",
                merged = MERGED_OF.replace('X', "h.manga_id")
            ),
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// (titles tracked, mean score of scored entries, distinct Trackers in use).
    pub fn tracking_summary(&self) -> Result<(i64, f64, i64)> {
        Ok(self.db.query_row(
            "SELECT COUNT(DISTINCT manga_id), COALESCE(AVG(NULLIF(score, 0)), 0), COUNT(DISTINCT sync_id) FROM tracking",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?)
    }

    /// Recently read manga (history), newest first.
    pub fn recent(&self, limit: i64) -> Result<Vec<(LibraryEntry, i64)>> {
        // A Source of a merged manga counts for the merged manga.
        let sql = format!(
            "SELECT COALESCE({merged}, h.manga_id) AS shown, MAX(h.last_read) AS t
             FROM history h WHERE h.last_read > 0 GROUP BY shown ORDER BY t DESC LIMIT ?1",
            merged = MERGED_OF.replace('X', "h.manga_id")
        );
        let mut stmt = self.db.prepare(&sql)?;
        let rows: Vec<(i64, i64)> = stmt.query_map([limit], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        let mut out = Vec::with_capacity(rows.len());
        for (id, t) in rows {
            if let Some(e) = self.manga(id)? {
                out.push((e, t));
            }
        }
        Ok(out)
    }

    /// The Sources of every merged manga (in the Library or not): it stands for them.
    pub fn merged_sources(&self) -> Result<std::collections::HashSet<i64>> {
        let mut stmt = self.db.prepare(
            "SELECT r.manga_id FROM merged r JOIN manga mm ON mm.id = r.merge_id
             WHERE r.manga_id IS NOT NULL AND r.manga_source != 6969",
        )?;
        let ids = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(ids)
    }

    /// A merged manga's counts, from its one chapter list (it has no chapters of its own).
    fn fill_merged_counts(&self, m: &mut LibraryEntry) -> Result<()> {
        let g = self.gathered(m.id)?;
        let downloaded = self.downloaded_chapters(m.id)?;
        let any = |c: &ChapterInfo, f: &dyn Fn(&ChapterInfo) -> bool| f(c) || g.copies.get(&c.id).is_some_and(|l| l.iter().any(f));
        m.total_chapters = g.shown.len() as i64;
        m.unread_chapters = g.shown.iter().filter(|c| !c.read).count() as i64;
        m.bookmarked_chapters = g.shown.iter().filter(|c| c.bookmark).count() as i64;
        // Each Download once, though a copy's may stand behind two versions of its chapter.
        let in_list: std::collections::HashSet<i64> =
            g.shown.iter().flat_map(|c| std::iter::once(c.id).chain(g.copies.get(&c.id).into_iter().flatten().map(|x| x.id))).collect();
        m.downloaded_chapters = in_list.intersection(&downloaded).count() as i64;
        m.started = g.shown.iter().any(|c| any(c, &|x| x.read || x.last_page_read > 0));
        m.last_read = self.db.query_row(
            &format!("SELECT COALESCE(MAX(last_read), 0) FROM history WHERE manga_id IN {OWNERS}"),
            [m.id],
            |r| r.get(0),
        )?;
        Ok(())
    }

    // ---- page bookmarks & page counts ----------------------------------------------------------

    /// Bookmarked pages (0-based) of a chapter (`kind` "chapter") or Local item (`kind` "local").
    pub fn page_bookmarks(&self, kind: &str, target: i64) -> Result<Vec<i64>> {
        let mut stmt = self.db.prepare("SELECT page FROM page_bookmark WHERE kind = ?1 AND target = ?2 ORDER BY page")?;
        let rows = stmt.query_map(params![kind, target], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn set_page_bookmark(&self, kind: &str, target: i64, page: i64, on: bool) -> Result<()> {
        if on {
            self.db.execute(
                "INSERT OR IGNORE INTO page_bookmark (kind, target, page, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![kind, target, page, now_millis()],
            )?;
        } else {
            self.db.execute("DELETE FROM page_bookmark WHERE kind = ?1 AND target = ?2 AND page = ?3", params![kind, target, page])?;
        }
        Ok(())
    }

    /// A manga's page bookmarks in reading order: (chapter id, chapter name, page).
    pub fn manga_page_bookmarks(&self, manga_id: i64) -> Result<Vec<(i64, String, i64)>> {
        let mut stmt = self.db.prepare(
            &format!(
                "SELECT c.id, c.name, b.page FROM page_bookmark b JOIN chapter c ON c.id = b.target
                 WHERE b.kind = 'chapter' AND c.manga_id IN {OWNERS}
                 ORDER BY c.source_order DESC, c.chapter_number ASC, b.page ASC"
            ),
        )?;
        let rows = stmt.query_map([manga_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn set_chapter_pages(&self, chapter_id: i64, pages: i64) -> Result<()> {
        self.db.execute(
            "INSERT INTO chapter_pages (chapter_id, pages) VALUES (?1, ?2) ON CONFLICT (chapter_id) DO UPDATE SET pages = excluded.pages",
            params![chapter_id, pages],
        )?;
        Ok(())
    }

    /// Known page counts of a manga's chapters (from reading or downloading them).
    pub fn chapter_page_counts(&self, manga_id: i64) -> Result<std::collections::HashMap<i64, i64>> {
        let mut stmt = self.db.prepare(
            &format!(
                "SELECT c.id, COALESCE(p.pages, d.pages) FROM chapter c
                 LEFT JOIN chapter_pages p ON p.chapter_id = c.id LEFT JOIN download d ON d.chapter_id = c.id
                 WHERE c.manga_id IN {OWNERS} AND COALESCE(p.pages, d.pages) > 0"
            ),
        )?;
        let rows = stmt.query_map([manga_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    // ---- extension repos & settings -----------------------------------------------------------

    pub fn extension_repos(&self) -> Result<Vec<(String, String)>> {
        let mut stmt = self.db.prepare("SELECT index_url, name FROM extension_repo ORDER BY name")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn add_extension_repo(&self, repo: &tachibk::BackupExtensionRepo) -> Result<()> {
        use prost::Message;
        let url = repo.index_url.clone().unwrap_or_default();
        let name = repo.name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| url.clone());
        self.db.execute(
            "INSERT INTO extension_repo (index_url, name, raw) VALUES (?1, ?2, ?3)
             ON CONFLICT(index_url) DO UPDATE SET name = excluded.name, raw = excluded.raw",
            params![url, name, repo.encode_to_vec()],
        )?;
        Ok(())
    }

    pub fn remove_extension_repo(&self, index_url: &str) -> Result<()> {
        self.db.execute("DELETE FROM extension_repo WHERE index_url = ?1", [index_url])?;
        Ok(())
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self.db.query_row("SELECT value FROM setting WHERE key = ?1", [key], |r| r.get(0)).optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.db.execute(
            "INSERT INTO setting (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }
}

/// A file/folder name that works on Linux and Windows.
pub fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() { '_' } else { c })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches('.').trim();
    let mut out: String = trimmed.chars().take(120).collect();
    if out.is_empty() {
        out.push('_');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Profiles, library::MangaDetails};

    #[test]
    fn a_listing_without_a_status_keeps_the_known_one() {
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::new(dir.path().join("data"));
        let p = Profiles::open(data.clone()).unwrap().create("A", None).unwrap();
        let store = ProfileStore::open(&data, p.id).unwrap();
        let with = |status| MangaDetails { source: 1, url: "/a".into(), title: "A".into(), status, ..Default::default() };
        let id = store.upsert_manga(&with(2)).unwrap();
        // Opened again from a search result, which doesn't say (0: unknown).
        store.upsert_manga(&with(0)).unwrap();
        assert_eq!(store.manga(id).unwrap().unwrap().status, 2);
        // A status the Source does give replaces it.
        store.upsert_manga(&with(6)).unwrap();
        assert_eq!(store.manga(id).unwrap().unwrap().status, 6);
    }

    #[test]
    fn history_newest_first_one_per_manga() {
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::new(dir.path().join("data"));
        let p = Profiles::open(data.clone()).unwrap().create("A", None).unwrap();
        let store = ProfileStore::open(&data, p.id).unwrap();
        let manga = |url: &str| {
            store.upsert_manga(&MangaDetails { source: 1, url: url.into(), title: url.into(), ..Default::default() }).unwrap()
        };
        let (a, b) = (manga("/a"), manga("/b"));
        let ch = |url: &str, order| SourceChapter {
            url: url.into(),
            name: url.into(),
            scanlator: None,
            date_upload: 0,
            chapter_number: 0.0,
            source_order: order,
        };
        store.sync_chapters(a, &[ch("a2", 0), ch("a1", 1)]).unwrap();
        store.sync_chapters(b, &[ch("b1", 0)]).unwrap();
        let set = |m: i64, url: &str, t: i64| {
            store
                .db
                .execute(
                    "INSERT OR REPLACE INTO history (manga_id, chapter_url, last_read, read_duration) VALUES (?1, ?2, ?3, 1000)",
                    params![m, url, t],
                )
                .unwrap();
        };
        set(a, "a1", 100);
        set(a, "a2", 300);
        set(b, "b1", 200);
        set(b, "gone", 50);
        let h = store.history(10).unwrap();
        let got: Vec<(i64, &str, i64)> = h.iter().map(|e| (e.manga_id, e.chapter_url.as_str(), e.last_read)).collect();
        assert_eq!(got, [(a, "a2", 300), (b, "b1", 200)]);
        assert_eq!(h[0].chapter.as_ref().map(|c| c.name.as_str()), Some("a2"));
        assert_eq!(store.history(1).unwrap().len(), 1);

        store.remove_from_history(a).unwrap();
        let got: Vec<i64> = store.history(10).unwrap().iter().map(|e| e.manga_id).collect();
        assert_eq!(got, [b]);
        assert!(store.recent(10).unwrap().iter().all(|(e, _)| e.id != a), "gone from Continue reading too");
        // Reading Time survives the removal.
        let time = store.reading_time_by_manga().unwrap();
        assert_eq!(time.iter().find(|t| t.0 == a).map(|t| t.2), Some(2000));
    }

    #[test]
    fn page_bookmarks_and_page_counts() {
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::new(dir.path().join("data"));
        let p = Profiles::open(data.clone()).unwrap().create("A", None).unwrap();
        let store = ProfileStore::open(&data, p.id).unwrap();
        let m = store.upsert_manga(&MangaDetails { source: 1, url: "/m".into(), title: "M".into(), ..Default::default() }).unwrap();
        let ch = |url: &str, order| SourceChapter {
            url: url.into(),
            name: url.into(),
            scanlator: None,
            date_upload: 0,
            chapter_number: 0.0,
            source_order: order,
        };
        store.sync_chapters(m, &[ch("c2", 0), ch("c1", 1)]).unwrap();
        let ids: Vec<i64> = store.chapters(m).unwrap().iter().map(|c| c.id).collect();
        let (c2, c1) = (ids[0], ids[1]);
        store.set_page_bookmark("chapter", c2, 4, true).unwrap();
        store.set_page_bookmark("chapter", c1, 9, true).unwrap();
        store.set_page_bookmark("chapter", c1, 2, true).unwrap();
        store.set_page_bookmark("chapter", c1, 2, true).unwrap();
        assert_eq!(store.page_bookmarks("chapter", c1).unwrap(), [2, 9]);
        // Reading order: chapter 1 before chapter 2.
        let all: Vec<(i64, i64)> = store.manga_page_bookmarks(m).unwrap().into_iter().map(|(c, _, p)| (c, p)).collect();
        assert_eq!(all, [(c1, 2), (c1, 9), (c2, 4)]);
        store.set_page_bookmark("chapter", c1, 9, false).unwrap();
        assert_eq!(store.page_bookmarks("chapter", c1).unwrap(), [2]);

        store.set_chapter_pages(c1, 30).unwrap();
        store.set_chapter_pages(c1, 32).unwrap();
        let counts = store.chapter_page_counts(m).unwrap();
        assert_eq!(counts.get(&c1), Some(&32));
        assert_eq!(counts.get(&c2), None);
    }

    #[test]
    fn library_filter_counts() {
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::new(dir.path().join("data"));
        let p = Profiles::open(data.clone()).unwrap().create("A", None).unwrap();
        let store = ProfileStore::open(&data, p.id).unwrap();
        let m = store.upsert_manga(&MangaDetails { source: 1, url: "/m".into(), title: "M".into(), ..Default::default() }).unwrap();
        store.set_favorite(m, true).unwrap();
        let ch = |url: &str, order| SourceChapter {
            url: url.into(),
            name: url.into(),
            scanlator: None,
            date_upload: 0,
            chapter_number: 0.0,
            source_order: order,
        };
        store.sync_chapters(m, &[ch("c3", 0), ch("c2", 1), ch("c1", 2)]).unwrap();
        let ids: Vec<i64> = store.chapters(m).unwrap().iter().map(|c| c.id).collect();
        let entry = || store.library().unwrap().into_iter().find(|e| e.id == m).unwrap();
        let e = entry();
        assert_eq!((e.downloaded_chapters, e.bookmarked_chapters, e.started), (0, 0, false));

        store.record_progress(ids[2], 3, false, 1000).unwrap();
        assert!(entry().started, "a chapter opened part-way counts as started");
        store.set_bookmark(ids[0], true).unwrap();
        store.set_bookmark(ids[1], true).unwrap();
        store.record_download(ids[0], &dir.path().join("x.cbz"), 10, 100).unwrap();
        let e = entry();
        assert_eq!((e.downloaded_chapters, e.bookmarked_chapters, e.unread_chapters), (1, 2, 3));

        // Hiding a scanlator takes its chapters out of every count.
        store.db.execute("UPDATE chapter SET scanlator = 'B' WHERE id = ?1", [ids[0]]).unwrap();
        store.set_excluded_scanlators(m, &["B".into()]).unwrap();
        let e = entry();
        assert_eq!((e.total_chapters, e.unread_chapters, e.downloaded_chapters, e.bookmarked_chapters), (2, 2, 0, 1));
        assert_eq!(store.chapters_shown(m).unwrap().len(), 2);
        assert_eq!(store.chapters(m).unwrap().len(), 3);
    }

    #[test]
    fn rename_and_reorder_categories() {
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::new(dir.path().join("data"));
        let p = Profiles::open(data.clone()).unwrap().create("A", None).unwrap();
        let store = ProfileStore::open(&data, p.id).unwrap();
        let a = store.create_category("A").unwrap();
        store.create_category("B").unwrap();
        let c = store.create_category("C").unwrap();
        let names = || store.categories().unwrap().into_iter().map(|c| c.name).collect::<Vec<_>>();

        assert!(!store.rename_category(a, "B").unwrap());
        assert!(store.rename_category(a, "a").unwrap());
        assert!(store.rename_category(a, "Reading").unwrap());
        assert_eq!(names(), ["Reading", "B", "C"]);

        store.move_category(c, -1).unwrap();
        assert_eq!(names(), ["Reading", "C", "B"]);
        store.move_category(a, -1).unwrap(); // already first
        assert_eq!(names(), ["Reading", "C", "B"]);
        store.move_category(a, 5).unwrap();
        assert_eq!(names(), ["C", "B", "Reading"]);
        let sorts: Vec<i64> = store.categories().unwrap().iter().map(|c| c.sort).collect();
        assert_eq!(sorts, [0, 1, 2]);
    }

    #[test]
    fn a_category_can_be_hidden_and_an_older_profile_gains_the_column() {
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::new(dir.path().join("data"));
        // A profile.db as 1.3 made it.
        let id = 7;
        std::fs::create_dir_all(data.profile_dir(id)).unwrap();
        Connection::open(data.profile_dir(id).join("profile.db"))
            .unwrap()
            .execute_batch(
                "CREATE TABLE category (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, sort INTEGER NOT NULL, flags INTEGER NOT NULL DEFAULT 0);
                 INSERT INTO category (name, sort) VALUES ('Old', 0);",
            )
            .unwrap();
        // Several connections may open it at once (Library Update, Downloads).
        std::thread::scope(|t| {
            let opened: Vec<_> = (0..4).map(|_| t.spawn(|| ProfileStore::open(&data, id).map(|_| ()))).collect();
            opened.into_iter().for_each(|o| o.join().unwrap().unwrap());
        });
        let store = ProfileStore::open(&data, id).unwrap();
        let old = store.categories().unwrap().remove(0);
        assert_eq!((old.name.as_str(), old.hidden), ("Old", false));
        store.set_category_hidden(old.id, true).unwrap();
        store.move_category(old.id, 1).unwrap();
        assert!(ProfileStore::open(&data, id).unwrap().categories().unwrap()[0].hidden);
        store.set_category_hidden(old.id, false).unwrap();
        assert!(!store.categories().unwrap()[0].hidden);
    }

    /// Opening one Profile (and the app's list of Profiles) from several places at once, as two
    /// windows, a Library Update and Downloads may, never fails. Both are from before 1.4 (the
    /// Profile not yet WAL, neither with its `hidden` column), where SQLite refuses at once
    /// instead of waiting, and openers race to add the column: without `while_busy` and the
    /// second look for the column, this failed in 5 of 5 runs.
    #[test]
    fn several_open_the_same_profile_at_once() {
        let has = |db: &std::path::Path, table: &str| -> bool {
            Connection::open(db)
                .unwrap()
                .query_row(&format!("SELECT EXISTS(SELECT 1 FROM pragma_table_info('{table}') WHERE name = 'hidden')"), [], |r| r.get(0))
                .unwrap()
        };
        for _ in 0..200 {
            let dir = tempfile::tempdir().unwrap();
            let data = DataDir::new(dir.path());
            std::fs::create_dir_all(data.profile_dir(1)).unwrap();
            let (app_db, profile_db) = (dir.path().join("app.db"), data.profile_dir(1).join("profile.db"));
            Connection::open(&profile_db).unwrap().execute_batch("CREATE TABLE category (id INTEGER PRIMARY KEY, name TEXT);").unwrap();
            Connection::open(&app_db)
                .unwrap()
                .execute_batch(
                    "CREATE TABLE profile (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE, \
                     pin_hash TEXT, color INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL);",
                )
                .unwrap();
            let results: Vec<Result<()>> = std::thread::scope(|t| {
                let opens: Vec<_> = (0..4)
                    .map(|_| t.spawn(|| Profiles::open(data.clone()).map(|_| ()).and(ProfileStore::open(&data, 1).map(|_| ()))))
                    .collect();
                opens.into_iter().map(|h| h.join().unwrap()).collect()
            });
            for r in results {
                r.unwrap();
            }
            assert!(has(&app_db, "profile") && has(&profile_db, "category"));
        }
    }

    /// A Library Update (its own connection) and the reader write to one Profile at once. A
    /// transaction that reads before it writes (merging a chapter list) is refused at once,
    /// whatever the busy timeout, if the other connection wrote after its read, unless it takes
    /// the write lock from the start.
    #[test]
    fn a_library_update_and_the_reader_write_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::new(dir.path());
        let p = Profiles::open(data.clone()).unwrap().create("A", None).unwrap();
        let update = ProfileStore::open(&data, p.id).unwrap();
        let m = update.upsert_manga(&MangaDetails { source: 1, url: "/m".into(), title: "M".into(), ..Default::default() }).unwrap();
        let ch = |i: usize| SourceChapter {
            url: format!("/c{i}"),
            name: format!("Chapter {i}"),
            scanlator: None,
            date_upload: 0,
            chapter_number: i as f64,
            source_order: i as i64,
        };
        update.sync_chapters(m, &(0..20).map(ch).collect::<Vec<_>>()).unwrap();
        let first = update.chapters(m).unwrap()[0].id;
        let (updates, reads): (Vec<Result<usize>>, Vec<Result<()>>) = std::thread::scope(|t| {
            let u = t.spawn(|| {
                let update = ProfileStore::open(&data, p.id).unwrap();
                // A real Library Update waits on the network between manga; without a gap this
                // loop would hold the write lock back to back for longer than the busy timeout
                // on a slow machine.
                (0..300)
                    .map(|n| {
                        let r = update.sync_chapters(m, &(0..20 + n).map(ch).collect::<Vec<_>>());
                        std::thread::sleep(std::time::Duration::from_millis(2));
                        r
                    })
                    .collect()
            });
            let r = t.spawn(|| {
                let reader = ProfileStore::open(&data, p.id).unwrap();
                (0..3000).map(|n| reader.record_progress(first, n % 30, false, 10)).collect()
            });
            (u.join().unwrap(), r.join().unwrap())
        });
        let failed: Vec<String> = updates.iter().filter_map(|r| r.as_ref().err()).chain(reads.iter().filter_map(|r| r.as_ref().err())).map(|e| e.to_string()).collect();
        assert!(failed.is_empty(), "{} of {} writes failed, first: {}", failed.len(), updates.len() + reads.len(), failed[0]);
    }

    /// A measurement, not a check: how often does SQLite refuse at once (despite a 5 second busy
    /// timeout) when 4 connections open the same pre-WAL database together, the way
    /// `ProfileStore::open` did before `while_busy`? Prints the count.
    /// `cargo test -p inkreel-core -- --ignored --nocapture busy_without_waiting`
    #[test]
    #[ignore = "measurement"]
    fn busy_without_waiting() {
        let rounds = 100;
        let mut refused = 0;
        for round in 0..rounds {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("p.db");
            Connection::open(&path).unwrap().execute_batch("CREATE TABLE category (id INTEGER PRIMARY KEY, name TEXT);").unwrap();
            let open = || -> rusqlite::Result<()> {
                let db = Connection::open(&path)?;
                db.busy_timeout(std::time::Duration::from_secs(5))?;
                db.pragma_update(None, "journal_mode", "WAL")?;
                db.execute_batch(schema::PROFILE)?;
                db.execute_batch("ALTER TABLE category ADD COLUMN hidden INTEGER NOT NULL DEFAULT 0").or_else(|_| {
                    db.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('category') WHERE name = 'hidden')", [], |r| r.get::<_, bool>(0)).map(|_| ())
                })
            };
            let results: Vec<_> = std::thread::scope(|t| (0..4).map(|_| t.spawn(open)).collect::<Vec<_>>().into_iter().map(|h| h.join().unwrap()).collect());
            let busy = results.iter().filter(|r| matches!(r, Err(rusqlite::Error::SqliteFailure(e, _)) if e.code == rusqlite::ErrorCode::DatabaseBusy)).count();
            if busy > 0 {
                refused += 1;
                if refused == 1 {
                    println!("round {round}: {busy} of 4 openers refused: {:?}", results.iter().find(|r| r.is_err()));
                }
            }
        }
        println!("refused at once in {refused} of {rounds} rounds");
    }
}
