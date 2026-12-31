pub const APP: &str = r#"
CREATE TABLE IF NOT EXISTS profile (
    id          INTEGER PRIMARY KEY,
    name        TEXT NOT NULL UNIQUE COLLATE NOCASE,
    pin_hash    TEXT,
    color       INTEGER NOT NULL DEFAULT 0,
    created_at  INTEGER NOT NULL,
    hidden      INTEGER NOT NULL DEFAULT 0
);

-- Wrong-PIN counter for the whole app (see Profiles::verify_pin).
CREATE TABLE IF NOT EXISTS pin_guard (
    id           INTEGER PRIMARY KEY CHECK (id = 1),
    failures     INTEGER NOT NULL,
    locked_until INTEGER NOT NULL
);

-- Settings for this computer rather than one Profile (e.g. how novels are shown).
CREATE TABLE IF NOT EXISTS app_setting (
    key    TEXT PRIMARY KEY,
    value  TEXT NOT NULL
);

"#;

pub const PROFILE: &str = r#"
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS manga (
    id                   INTEGER PRIMARY KEY,
    source               INTEGER NOT NULL,
    url                  TEXT NOT NULL,
    title                TEXT NOT NULL,
    artist               TEXT,
    author               TEXT,
    description          TEXT,
    genre                TEXT NOT NULL DEFAULT '[]',
    status               INTEGER NOT NULL DEFAULT 0,
    thumbnail_url        TEXT,
    date_added           INTEGER NOT NULL DEFAULT 0,
    favorite             INTEGER NOT NULL DEFAULT 0,
    favorite_modified_at INTEGER,
    viewer_flags         INTEGER,
    chapter_flags        INTEGER NOT NULL DEFAULT 0,
    update_strategy      INTEGER NOT NULL DEFAULT 0,
    excluded_scanlators  TEXT NOT NULL DEFAULT '[]',
    notes                TEXT NOT NULL DEFAULT '',
    initialized          INTEGER NOT NULL DEFAULT 0,
    memo                 BLOB,
    next_update          INTEGER NOT NULL DEFAULT 0,
    UNIQUE (source, url)
);

-- Edit info: the person's own values, laid over the Source's in `manga` (NULL = not edited).
-- `cover_file` = they picked a picture file; `cover_url` = a picture on the web. Either way the
-- picture is kept in `custom_covers/` (ProfileStore::custom_cover_path).
CREATE TABLE IF NOT EXISTS manga_edit (
    manga_id     INTEGER PRIMARY KEY REFERENCES manga(id) ON DELETE CASCADE,
    title        TEXT,
    author       TEXT,
    artist       TEXT,
    description  TEXT,
    genre        TEXT,
    status       INTEGER,
    cover_file   INTEGER NOT NULL DEFAULT 0,
    cover_url    TEXT
);

CREATE TABLE IF NOT EXISTS chapter (
    id              INTEGER PRIMARY KEY,
    manga_id        INTEGER NOT NULL REFERENCES manga(id) ON DELETE CASCADE,
    url             TEXT NOT NULL,
    name            TEXT NOT NULL,
    scanlator       TEXT,
    read            INTEGER NOT NULL DEFAULT 0,
    bookmark        INTEGER NOT NULL DEFAULT 0,
    last_page_read  INTEGER NOT NULL DEFAULT 0,
    date_fetch      INTEGER NOT NULL DEFAULT 0,
    date_upload     INTEGER NOT NULL DEFAULT 0,
    chapter_number  REAL NOT NULL DEFAULT 0,
    source_order    INTEGER NOT NULL DEFAULT 0,
    memo            BLOB,
    UNIQUE (manga_id, url)
);
CREATE INDEX IF NOT EXISTS chapter_manga ON chapter(manga_id);
CREATE INDEX IF NOT EXISTS chapter_manga_read ON chapter(manga_id, read);

CREATE TABLE IF NOT EXISTS category (
    id      INTEGER PRIMARY KEY,
    name    TEXT NOT NULL UNIQUE,
    sort    INTEGER NOT NULL,
    flags   INTEGER NOT NULL DEFAULT 0,
    hidden  INTEGER NOT NULL DEFAULT 0  -- since 1.4; ProfileStore::open adds it to older profiles
);

CREATE TABLE IF NOT EXISTS manga_category (
    manga_id    INTEGER NOT NULL REFERENCES manga(id) ON DELETE CASCADE,
    category_id INTEGER NOT NULL REFERENCES category(id) ON DELETE CASCADE,
    PRIMARY KEY (manga_id, category_id)
);

-- Reading history per chapter (Mihon keys history by chapter url).
CREATE TABLE IF NOT EXISTS history (
    manga_id       INTEGER NOT NULL REFERENCES manga(id) ON DELETE CASCADE,
    chapter_url    TEXT NOT NULL,
    last_read      INTEGER NOT NULL,
    read_duration  INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (manga_id, chapter_url)
);
CREATE INDEX IF NOT EXISTS history_manga_last_read ON history(manga_id, last_read);
CREATE INDEX IF NOT EXISTS history_last_read ON history(last_read);

CREATE TABLE IF NOT EXISTS tracking (
    manga_id              INTEGER NOT NULL REFERENCES manga(id) ON DELETE CASCADE,
    sync_id               INTEGER NOT NULL,
    library_id            INTEGER NOT NULL DEFAULT 0,
    media_id              INTEGER NOT NULL DEFAULT 0,
    tracking_url          TEXT NOT NULL DEFAULT '',
    title                 TEXT NOT NULL DEFAULT '',
    last_chapter_read     REAL NOT NULL DEFAULT 0,
    total_chapters        INTEGER NOT NULL DEFAULT 0,
    score                 REAL NOT NULL DEFAULT 0,
    status                INTEGER NOT NULL DEFAULT 0,
    started_reading_date  INTEGER NOT NULL DEFAULT 0,
    finished_reading_date INTEGER NOT NULL DEFAULT 0,
    private               INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (manga_id, sync_id)
);

CREATE TABLE IF NOT EXISTS source (
    id    INTEGER PRIMARY KEY,
    name  TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS extension_repo (
    index_url  TEXT PRIMARY KEY,
    name       TEXT NOT NULL,
    raw        BLOB NOT NULL
);

-- Mihon app / source preferences carried through Backups untouched.
CREATE TABLE IF NOT EXISTS mihon_pref (
    kind  TEXT NOT NULL,   -- 'app' or 'source'
    key   TEXT NOT NULL,
    raw   BLOB NOT NULL,
    PRIMARY KEY (kind, key)
);

CREATE TABLE IF NOT EXISTS setting (
    key    TEXT PRIMARY KEY,
    value  TEXT NOT NULL
);

-- Opt-in Downloads: one CBZ per chapter, inside this Profile's folder.
CREATE TABLE IF NOT EXISTS download (
    chapter_id  INTEGER PRIMARY KEY REFERENCES chapter(id) ON DELETE CASCADE,
    path        TEXT NOT NULL,
    pages       INTEGER NOT NULL,
    bytes       INTEGER NOT NULL,
    created_at  INTEGER NOT NULL
);
-- The Download queue: chapters asked for but not saved yet, in order. `error` says why one
-- failed (NULL = still waiting). Whether the queue is paused is the setting `download_queue_paused`.
CREATE TABLE IF NOT EXISTS download_queue (
    chapter_id  INTEGER PRIMARY KEY REFERENCES chapter(id) ON DELETE CASCADE,
    position    INTEGER NOT NULL,
    error       TEXT
);

-- Library manga whose Library Updates keep failing: since when, how many updates in a row,
-- and the latest reason. Cleared when the manga updates again, or stops being checked.
CREATE TABLE IF NOT EXISTS update_failure (
    manga_id  INTEGER PRIMARY KEY REFERENCES manga(id) ON DELETE CASCADE,
    since     INTEGER NOT NULL,
    count     INTEGER NOT NULL,
    reason    TEXT NOT NULL
);

-- Local Library: files/folders added from anywhere, read in place, never in Backups.
CREATE TABLE IF NOT EXISTS local_root (
    path      TEXT PRIMARY KEY,
    added_at  INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS local_item (
    id           INTEGER PRIMARY KEY,
    path         TEXT NOT NULL UNIQUE,
    root         TEXT NOT NULL,
    kind         TEXT NOT NULL,
    fingerprint  TEXT NOT NULL,
    series       TEXT NOT NULL,
    title        TEXT NOT NULL,
    pages        INTEGER NOT NULL DEFAULT 0,
    last_page    INTEGER NOT NULL DEFAULT 0,
    finished     INTEGER NOT NULL DEFAULT 0,
    last_read    INTEGER NOT NULL DEFAULT 0,
    missing      INTEGER NOT NULL DEFAULT 0,
    added_at     INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS local_item_fp ON local_item (fingerprint);

-- Items the person removed from a watched folder: don't bring them back on rescan.
CREATE TABLE IF NOT EXISTS local_hidden (
    path  TEXT PRIMARY KEY
);

-- The file the person picked as a Local series' (folder's) cover, by content so renames and
-- moves keep it. No row = the plain placeholder.
CREATE TABLE IF NOT EXISTS local_series_cover (
    series       TEXT PRIMARY KEY,
    fingerprint  TEXT NOT NULL
);

-- Page bookmarks (Inkreel only; Mihon Backups have no page bookmarks).
-- kind: 'chapter' (target = chapter.id) or 'local' (target = local_item.id).
CREATE TABLE IF NOT EXISTS page_bookmark (
    kind        TEXT NOT NULL,
    target      INTEGER NOT NULL,
    page        INTEGER NOT NULL,
    created_at  INTEGER NOT NULL,
    PRIMARY KEY (kind, target, page)
);

-- How many pages a chapter has, learned when it was opened (for per-chapter progress).
CREATE TABLE IF NOT EXISTS chapter_pages (
    chapter_id  INTEGER PRIMARY KEY REFERENCES chapter(id) ON DELETE CASCADE,
    pages       INTEGER NOT NULL
);

-- Local Reading Time by content, kept after the item is removed (Stats).
CREATE TABLE IF NOT EXISTS local_reading (
    fingerprint    TEXT PRIMARY KEY,
    title          TEXT NOT NULL,
    read_duration  INTEGER NOT NULL DEFAULT 0,
    last_read      INTEGER NOT NULL DEFAULT 0
);

-- Where each EPUB novel was left (an EPUB CFI), by content like local_reading.
CREATE TABLE IF NOT EXISTS local_novel (
    fingerprint  TEXT PRIMARY KEY,
    cfi          TEXT NOT NULL,
    fraction     REAL NOT NULL DEFAULT 0,
    updated_at   INTEGER NOT NULL
);

-- Saved searches: a Source's search text and filters (Komikku's JSON) under a name.
CREATE TABLE IF NOT EXISTS saved_search (
    id           INTEGER PRIMARY KEY,
    source       INTEGER NOT NULL,
    name         TEXT NOT NULL COLLATE NOCASE,
    query        TEXT NOT NULL DEFAULT '',
    filters_json TEXT NOT NULL DEFAULT '[]',
    UNIQUE (source, name)
);

-- Feeds (Komikku's feed_saved_search): a Source's Latest list (saved_search NULL) or one saved
-- search, as a row on Browse's Feed page. global = 0 is Komikku's per-Source feed page: kept, not shown.
CREATE TABLE IF NOT EXISTS feed (
    id           INTEGER PRIMARY KEY,
    source       INTEGER NOT NULL,
    saved_search INTEGER REFERENCES saved_search (id) ON DELETE CASCADE,
    global       INTEGER NOT NULL DEFAULT 1,
    position     INTEGER NOT NULL DEFAULT 0
);
CREATE UNIQUE INDEX IF NOT EXISTS feed_one ON feed (source, IFNULL(saved_search, 0), global);

-- Merged manga (Komikku's `merged`): one row per Source of a merged manga (a manga row with
-- source 6969), and one for the merged manga itself (manga_source 6969), which carries the
-- duplicates mode in chapter_sort_mode. manga_id is NULL while that manga isn't here.
CREATE TABLE IF NOT EXISTS merged (
    id                  INTEGER PRIMARY KEY,
    info_manga          INTEGER NOT NULL DEFAULT 0,
    get_chapter_updates INTEGER NOT NULL DEFAULT 1,
    chapter_sort_mode   INTEGER NOT NULL DEFAULT 0,
    chapter_priority    INTEGER NOT NULL DEFAULT 0,
    download_chapters   INTEGER NOT NULL DEFAULT 1,
    merge_id            INTEGER NOT NULL REFERENCES manga (id) ON DELETE CASCADE,
    merge_url           TEXT NOT NULL,
    manga_id            INTEGER REFERENCES manga (id) ON DELETE SET NULL,
    manga_url           TEXT NOT NULL,
    manga_source        INTEGER NOT NULL,
    UNIQUE (merge_id, manga_source, manga_url)
);
CREATE INDEX IF NOT EXISTS merged_manga ON merged (manga_id);
"#;
