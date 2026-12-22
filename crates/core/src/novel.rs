//! EPUB novels (ADR 0005, 0007): the reader settings a Profile chose, where each novel was left
//! (an EPUB CFI, kept by content fingerprint like other Local items), and the messages between
//! the app and the novel reader helper (`inkreel-novel`), one JSON object per line.

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::{ProfileStore, Result, now_millis};

/// Profile setting holding [`NovelSettings`] as JSON.
pub const SETTINGS_KEY: &str = "novel_settings";

/// Longest CFI accepted from the reader (real ones are well under 1 KiB).
pub const MAX_CFI: usize = 4096;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    Light,
    Sepia,
    Dark,
    /// Paper, a spine between facing pages, page numbers, on a dark desk.
    Book,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Margins {
    Narrow,
    #[default]
    Normal,
    Wide,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Flow {
    #[default]
    Paged,
    Scrolled,
}

/// How a page turn looks in the Pages layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PageTurn {
    #[default]
    Slide,
    Instant,
}

/// Pages per screen in the Pages layout. Auto = two when the reading area is landscape and wider
/// than one column of text (foliate's rule), else one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Spread {
    #[default]
    Auto,
    One,
    Two,
}

/// How novels look. Publisher styling is the default; these only override it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NovelSettings {
    /// Text size in percent of the book's own (60–250).
    pub font_size: u16,
    pub theme: Theme,
    pub margins: Margins,
    /// Use the fonts the book asks for; off = the system's default serif.
    pub publisher_font: bool,
    pub flow: Flow,
    pub page_turn: PageTurn,
    pub spread: Spread,
}

impl Default for NovelSettings {
    fn default() -> Self {
        Self { font_size: 100, theme: Theme::Light, margins: Margins::Normal, publisher_font: true, flow: Flow::Paged, page_turn: PageTurn::Slide, spread: Spread::Auto }
    }
}

impl NovelSettings {
    pub const MIN_FONT: u16 = 60;
    pub const MAX_FONT: u16 = 250;

    /// Clamp values that came from outside (the reader page or an old setting).
    pub fn sanitized(mut self) -> Self {
        self.font_size = self.font_size.clamp(Self::MIN_FONT, Self::MAX_FONT);
        self
    }
}

/// App → reader helper.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToReader {
    /// Show this book. `cfi` = where it was left, if anywhere.
    Open { path: String, title: String, cfi: Option<String>, settings: NovelSettings },
    /// Keys pressed while the app's own window had focus (embedded mode).
    Key { key: String },
    /// Where to sit inside the app's window (embedded mode), in physical pixels.
    Bounds { x: i32, y: i32, width: u32, height: u32 },
    Visible { visible: bool },
    /// Bring the pop-out window forward.
    Focus,
    /// Save and quit.
    Close,
    /// Developer autopilot only (the helper ignores these unless started with `INKREEL_NOVEL_DEV=1`):
    /// run a reader action, or save a picture of the page.
    Dev { action: String },
    Snapshot { path: String },
}

/// Reader helper → app.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FromReader {
    /// The web engine is up; send [`ToReader::Open`].
    Ready,
    /// The book is showing.
    Opened { title: String },
    /// The reader moved. `fraction` is 0–1 through the whole book.
    Position { cfi: String, fraction: f64, at_end: bool, chapter: Option<String> },
    /// The person changed a reader setting.
    Settings { settings: NovelSettings },
    /// Something the person should hear about (a damaged book…).
    Error { message: String },
    /// The window was closed.
    Closed,
    /// Developer autopilot: an action or snapshot finished.
    DevDone { info: String },
}

/// Where a novel was left.
#[derive(Clone, Debug, PartialEq)]
pub struct NovelPosition {
    pub cfi: String,
    pub fraction: f64,
}

impl ProfileStore {
    pub fn novel_settings(&self) -> NovelSettings {
        self.setting(SETTINGS_KEY)
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str::<NovelSettings>(&s).ok())
            .unwrap_or_default()
            .sanitized()
    }

    pub fn set_novel_settings(&self, settings: &NovelSettings) -> Result<()> {
        let json = serde_json::to_string(&settings.sanitized()).unwrap_or_default();
        self.set_setting(SETTINGS_KEY, &json)
    }

    /// Where this content (by fingerprint) was left, if it was ever opened.
    pub fn novel_position(&self, fingerprint: &str) -> Result<Option<NovelPosition>> {
        Ok(self
            .db
            .query_row("SELECT cfi, fraction FROM local_novel WHERE fingerprint = ?1", [fingerprint], |r| {
                Ok(NovelPosition { cfi: r.get(0)?, fraction: r.get(1)? })
            })
            .optional()?)
    }

    /// Save a novel's place and add Reading Time. Progress also goes on the item as a percentage
    /// (`pages` = 100, `last_page` = percent read) so the Local tab and Home can show it.
    pub fn record_novel_progress(&self, id: i64, pos: &NovelPosition, finished: bool, spent_ms: i64) -> Result<()> {
        let Some(item) = self.local_item(id)? else { return Ok(()) };
        if pos.cfi.len() > MAX_CFI || !pos.cfi.starts_with("epubcfi(") {
            return Ok(());
        }
        let fraction = if pos.fraction.is_finite() { pos.fraction.clamp(0.0, 1.0) } else { 0.0 };
        self.db.execute(
            "INSERT INTO local_novel (fingerprint, cfi, fraction, updated_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(fingerprint) DO UPDATE SET cfi = ?2, fraction = ?3, updated_at = ?4",
            params![item.fingerprint, pos.cfi, fraction, now_millis()],
        )?;
        self.set_local_pages(id, 100)?;
        self.record_local_progress(id, (fraction * 100.0).round() as i64, finished, spent_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DataDir, Profiles, local};

    #[test]
    fn position_follows_content_and_settings_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::new(dir.path().join("data"));
        let profiles = Profiles::open(data.clone()).unwrap();
        let p = profiles.create("A", None).unwrap();
        let store = ProfileStore::open(&data, p.id).unwrap();

        assert_eq!(store.novel_settings(), NovelSettings::default());
        let s = NovelSettings { font_size: 999, theme: Theme::Dark, flow: Flow::Scrolled, ..Default::default() };
        store.set_novel_settings(&s).unwrap();
        assert_eq!(store.novel_settings(), NovelSettings { font_size: NovelSettings::MAX_FONT, ..s });

        let books = dir.path().join("Books");
        std::fs::create_dir_all(&books).unwrap();
        std::fs::write(books.join("novel.epub"), b"pretend epub").unwrap();
        store.add_local_root(&books, &local::scan(&books)).unwrap();
        let item = store.local_items().unwrap().remove(0);

        let pos = NovelPosition { cfi: "epubcfi(/6/8!/4/2/1:0)".into(), fraction: 0.4234 };
        store.record_novel_progress(item.id, &pos, false, 90_000).unwrap();
        // Junk from the page is ignored.
        store.record_novel_progress(item.id, &NovelPosition { cfi: "javascript:1".into(), fraction: 0.9 }, false, 1).unwrap();
        assert_eq!(store.novel_position(&item.fingerprint).unwrap(), Some(pos.clone()));
        let after = store.local_item(item.id).unwrap().unwrap();
        assert_eq!((after.last_page, after.pages, after.finished), (42, 100, false));
        assert_eq!(store.local_reading_time().unwrap()[0].1, 90_000);

        // Renamed file: same content, same place.
        std::fs::rename(books.join("novel.epub"), books.join("renamed.epub")).unwrap();
        store.sync_local_root(&books, &local::scan(&books)).unwrap();
        let moved = store.local_item(item.id).unwrap().unwrap();
        assert!(moved.path.ends_with("renamed.epub"));
        assert_eq!(store.novel_position(&moved.fingerprint).unwrap(), Some(pos));

        // The wire format is one tagged JSON object.
        let msg: FromReader = serde_json::from_str(r#"{"type":"position","cfi":"epubcfi(/6/2!)","fraction":0.5,"at_end":false,"chapter":null}"#).unwrap();
        assert!(matches!(msg, FromReader::Position { .. }));
        assert!(serde_json::from_str::<FromReader>(r#"{"type":"eval","js":"x"}"#).is_err());
    }

    #[test]
    fn book_and_page_turn_round_trip() {
        let s = NovelSettings { theme: Theme::Book, page_turn: PageTurn::Instant, ..Default::default() };
        let v = serde_json::to_value(s).unwrap();
        assert_eq!(v["theme"], "book");
        assert_eq!(v["page_turn"], "instant");
        assert_eq!(serde_json::from_value::<NovelSettings>(v).unwrap(), s);
    }

    #[test]
    fn spread_round_trip() {
        for (spread, name) in [(Spread::Auto, "auto"), (Spread::One, "one"), (Spread::Two, "two")] {
            let s = NovelSettings { spread, ..Default::default() };
            let v = serde_json::to_value(s).unwrap();
            assert_eq!(v["spread"], name);
            assert_eq!(serde_json::from_value::<NovelSettings>(v).unwrap(), s);
        }
    }

    #[test]
    fn old_settings_still_load() {
        let old = r#"{"font_size":120,"theme":"sepia","margins":"wide","publisher_font":false,"flow":"paged"}"#;
        let s = serde_json::from_str::<NovelSettings>(old).unwrap();
        assert_eq!(s.page_turn, PageTurn::Slide);
        assert_eq!(s.spread, Spread::Auto);
        assert_eq!(s.theme, Theme::Sepia);
        assert_eq!(s.font_size, 120);
    }

    #[test]
    fn unknown_theme_falls_back_to_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::new(dir.path().join("data"));
        let profiles = Profiles::open(data.clone()).unwrap();
        let p = profiles.create("A", None).unwrap();
        let store = ProfileStore::open(&data, p.id).unwrap();
        store.set_setting(SETTINGS_KEY, r#"{"theme":"neon"}"#).unwrap();
        assert_eq!(store.novel_settings(), NovelSettings::default());
    }
}
