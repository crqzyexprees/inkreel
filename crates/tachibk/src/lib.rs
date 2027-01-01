//! Mihon backup format (`.tachibk`): gzip-compressed protobuf.
//!
//! Field numbers mirror Mihon's `data/backup/models/*.kt`. Mihon serializes with
//! kotlinx.serialization, which differs from proto3 in two ways this crate has to respect:
//!
//! * Fields Mihon declares without a default (e.g. `BackupManga.source`, `BackupTracking.libraryId`)
//!   are *required* when decoding, so they must be written even when zero. They are modelled as
//!   `optional` here and always set by the constructors / encoder.
//! * Some defaults are not protobuf zero values (`BackupManga.favorite` defaults to `true`), so a
//!   `false` must be written explicitly or Mihon reads it back as `true`.
//!
//! Lists of scalars are written unpacked, which is what kotlinx.serialization emits.
//! Preferences are kept as raw message bytes so they survive a round trip untouched; per-Source
//! preferences can also be decoded into typed values ([`SourcePreferences`]).

use std::io::{Read, Write};

use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use prost::Message;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("could not read backup: {0}")]
    Io(#[from] std::io::Error),
    #[error("not a valid Mihon backup: {0}")]
    Decode(#[from] prost::DecodeError),
}

#[derive(Clone, PartialEq, Message)]
pub struct Backup {
    #[prost(message, repeated, tag = "1")]
    pub manga: Vec<BackupManga>,
    #[prost(message, repeated, tag = "2")]
    pub categories: Vec<BackupCategory>,
    #[prost(message, repeated, tag = "101")]
    pub sources: Vec<BackupSource>,
    /// App preferences, kept as raw `BackupPreference` messages.
    #[prost(bytes = "vec", repeated, tag = "104")]
    pub preferences: Vec<Vec<u8>>,
    /// Per-source preferences, kept as raw `BackupSourcePreferences` messages.
    #[prost(bytes = "vec", repeated, tag = "105")]
    pub source_preferences: Vec<Vec<u8>>,
    #[prost(message, repeated, tag = "106")]
    pub extension_repos: Vec<BackupExtensionRepo>,
    /// Saved searches (TachiyomiSY / Komikku; Mihon ignores them).
    #[prost(message, repeated, tag = "600")]
    pub saved_searches: Vec<BackupSavedSearch>,
    /// Feeds (Komikku; Mihon ignores them).
    #[prost(message, repeated, tag = "610")]
    pub feeds: Vec<BackupFeed>,
}

/// One feed: a Source's Latest list, or the saved search carried inside it (a whole copy,
/// not a reference to field 600).
#[derive(Clone, PartialEq, Message)]
pub struct BackupFeed {
    #[prost(int64, tag = "1")]
    pub source: i64,
    /// Komikku's default is **true**, so absent means true and `false` has to be written:
    /// always write it. Read it with [`BackupFeed::is_global`].
    #[prost(bool, optional, tag = "2")]
    pub global: Option<bool>,
    #[prost(message, optional, tag = "9")]
    pub saved_search: Option<BackupSavedSearch>,
}

impl BackupFeed {
    /// On Komikku's Feed page (`false`: on one Source's own feed page).
    pub fn is_global(&self) -> bool {
        self.global.unwrap_or(true)
    }
}

/// One saved search: a Source's search text and filters under a name. `filter_list` is
/// Komikku's filter JSON, kept as text.
#[derive(Clone, PartialEq, Message)]
pub struct BackupSavedSearch {
    #[prost(string, tag = "1")]
    pub name: String,
    #[prost(string, tag = "2")]
    pub query: String,
    #[prost(string, tag = "3")]
    pub filter_list: String,
    #[prost(int64, tag = "4")]
    pub source: i64,
}

#[derive(Clone, PartialEq, Message)]
pub struct BackupManga {
    #[prost(int64, optional, tag = "1")]
    pub source: Option<i64>,
    #[prost(string, optional, tag = "2")]
    pub url: Option<String>,
    #[prost(string, tag = "3")]
    pub title: String,
    #[prost(string, optional, tag = "4")]
    pub artist: Option<String>,
    #[prost(string, optional, tag = "5")]
    pub author: Option<String>,
    #[prost(string, optional, tag = "6")]
    pub description: Option<String>,
    #[prost(string, repeated, tag = "7")]
    pub genre: Vec<String>,
    #[prost(int32, tag = "8")]
    pub status: i32,
    #[prost(string, optional, tag = "9")]
    pub thumbnail_url: Option<String>,
    #[prost(int64, tag = "13")]
    pub date_added: i64,
    #[prost(int32, tag = "14")]
    pub viewer: i32,
    #[prost(message, repeated, tag = "16")]
    pub chapters: Vec<BackupChapter>,
    /// Category `order` values (not ids).
    #[prost(int64, repeated, packed = "false", tag = "17")]
    pub categories: Vec<i64>,
    #[prost(message, repeated, tag = "18")]
    pub tracking: Vec<BackupTracking>,
    /// Mihon default is `true`; always written explicitly.
    #[prost(bool, optional, tag = "100")]
    pub favorite: Option<bool>,
    #[prost(int32, tag = "101")]
    pub chapter_flags: i32,
    #[prost(int32, optional, tag = "103")]
    pub viewer_flags: Option<i32>,
    #[prost(message, repeated, tag = "104")]
    pub history: Vec<BackupHistory>,
    #[prost(int32, tag = "105")]
    pub update_strategy: i32,
    /// Sync: when anything about this manga last changed (epoch seconds), and a counter that
    /// goes up by one on each change. Komikku's merge compares `version`.
    #[prost(int64, tag = "106")]
    pub last_modified_at: i64,
    #[prost(int64, optional, tag = "107")]
    pub favorite_modified_at: Option<i64>,
    #[prost(int64, tag = "109")]
    pub version: i64,
    #[prost(string, repeated, tag = "108")]
    pub excluded_scanlators: Vec<String>,
    #[prost(string, tag = "110")]
    pub notes: String,
    #[prost(bool, tag = "111")]
    pub initialized: bool,
    #[prost(bytes = "vec", optional, tag = "112")]
    pub memo: Option<Vec<u8>>,
    #[prost(int64, tag = "113")]
    pub next_update: i64,
    /// Komikku / TachiyomiSY: on a merged manga (Source 6969), its Sources and itself.
    #[prost(message, repeated, tag = "600")]
    pub merged_manga_references: Vec<BackupMergedMangaReference>,
    // Komikku / TachiyomiSY: the person's own edits. Fields 1–9 keep the Source's values.
    /// 0 = not edited.
    #[prost(int32, tag = "602")]
    pub custom_status: i32,
    #[prost(string, optional, tag = "603")]
    pub custom_thumbnail_url: Option<String>,
    #[prost(string, optional, tag = "800")]
    pub custom_title: Option<String>,
    #[prost(string, optional, tag = "801")]
    pub custom_artist: Option<String>,
    #[prost(string, optional, tag = "802")]
    pub custom_author: Option<String>,
    #[prost(string, optional, tag = "804")]
    pub custom_description: Option<String>,
    /// Empty = not edited.
    #[prost(string, repeated, tag = "805")]
    pub custom_genre: Vec<String>,
}

/// One Source of a merged manga, or the merged manga's reference to itself (Source 6969,
/// priority −1, where the duplicates mode lives). Komikku requires every field, so each is
/// written even when false, 0 or empty.
#[derive(Clone, PartialEq, Message)]
pub struct BackupMergedMangaReference {
    #[prost(bool, required, tag = "1")]
    pub is_info_manga: bool,
    #[prost(bool, required, tag = "2")]
    pub get_chapter_updates: bool,
    #[prost(int32, required, tag = "3")]
    pub chapter_sort_mode: i32,
    #[prost(int32, required, tag = "4")]
    pub chapter_priority: i32,
    #[prost(bool, required, tag = "5")]
    pub download_chapters: bool,
    /// The merged manga's address.
    #[prost(string, required, tag = "6")]
    pub merge_url: String,
    /// The Source's manga: its address and Source id.
    #[prost(string, required, tag = "7")]
    pub manga_url: String,
    #[prost(int64, required, tag = "8")]
    pub manga_source_id: i64,
}

impl BackupManga {
    pub fn source_id(&self) -> i64 {
        self.source.unwrap_or_default()
    }
    /// Mihon's default for a missing `favorite` is `true` (prost's generated getter would say `false`).
    pub fn is_favorite(&self) -> bool {
        self.favorite.unwrap_or(true)
    }
}

#[derive(Clone, PartialEq, Message)]
pub struct BackupChapter {
    #[prost(string, optional, tag = "1")]
    pub url: Option<String>,
    #[prost(string, optional, tag = "2")]
    pub name: Option<String>,
    #[prost(string, optional, tag = "3")]
    pub scanlator: Option<String>,
    #[prost(bool, tag = "4")]
    pub read: bool,
    #[prost(bool, tag = "5")]
    pub bookmark: bool,
    #[prost(int64, tag = "6")]
    pub last_page_read: i64,
    #[prost(int64, tag = "7")]
    pub date_fetch: i64,
    #[prost(int64, tag = "8")]
    pub date_upload: i64,
    #[prost(float, tag = "9")]
    pub chapter_number: f32,
    #[prost(int64, tag = "10")]
    pub source_order: i64,
    /// Sync: as on `BackupManga`.
    #[prost(int64, tag = "11")]
    pub last_modified_at: i64,
    #[prost(int64, tag = "12")]
    pub version: i64,
    #[prost(bytes = "vec", optional, tag = "13")]
    pub memo: Option<Vec<u8>>,
}

#[derive(Clone, PartialEq, Message)]
pub struct BackupCategory {
    #[prost(string, optional, tag = "1")]
    pub name: Option<String>,
    #[prost(int64, tag = "2")]
    pub order: i64,
    #[prost(int64, tag = "3")]
    pub id: i64,
    #[prost(int64, tag = "100")]
    pub flags: i64,
    /// Komikku: not shown as a Library tab.
    #[prost(bool, tag = "900")]
    pub hidden: bool,
    /// Sync (SyncYomi's numbers): counter, an id that survives renames, last change.
    #[prost(int64, tag = "601")]
    pub version: i64,
    #[prost(string, optional, tag = "602")]
    pub uid: Option<String>,
    #[prost(int64, tag = "603")]
    pub last_modified_at: i64,
}

#[derive(Clone, PartialEq, Message)]
pub struct BackupSource {
    #[prost(string, tag = "1")]
    pub name: String,
    #[prost(int64, optional, tag = "2")]
    pub source_id: Option<i64>,
}

#[derive(Clone, PartialEq, Message)]
pub struct BackupHistory {
    #[prost(string, optional, tag = "1")]
    pub url: Option<String>,
    #[prost(int64, optional, tag = "2")]
    pub last_read: Option<i64>,
    #[prost(int64, tag = "3")]
    pub read_duration: i64,
}

#[derive(Clone, PartialEq, Message)]
pub struct BackupTracking {
    #[prost(int32, optional, tag = "1")]
    pub sync_id: Option<i32>,
    #[prost(int64, optional, tag = "2")]
    pub library_id: Option<i64>,
    /// Deprecated int media id; superseded by `media_id`.
    #[prost(int32, tag = "3")]
    pub media_id_int: i32,
    #[prost(string, tag = "4")]
    pub tracking_url: String,
    #[prost(string, tag = "5")]
    pub title: String,
    #[prost(float, tag = "6")]
    pub last_chapter_read: f32,
    #[prost(int32, tag = "7")]
    pub total_chapters: i32,
    #[prost(float, tag = "8")]
    pub score: f32,
    #[prost(int32, tag = "9")]
    pub status: i32,
    #[prost(int64, tag = "10")]
    pub started_reading_date: i64,
    #[prost(int64, tag = "11")]
    pub finished_reading_date: i64,
    #[prost(bool, tag = "12")]
    pub private: bool,
    #[prost(int64, tag = "100")]
    pub media_id: i64,
}

#[derive(Clone, PartialEq, Message)]
pub struct BackupExtensionRepo {
    #[prost(string, optional, tag = "1")]
    pub index_url: Option<String>,
    #[prost(string, optional, tag = "2")]
    pub name: Option<String>,
    #[prost(string, optional, tag = "3")]
    pub badge_label: Option<String>,
    #[prost(string, optional, tag = "4")]
    pub contact_website: Option<String>,
    #[prost(string, optional, tag = "5")]
    pub signing_key: Option<String>,
    #[prost(string, optional, tag = "6")]
    pub contact_discord: Option<String>,
    #[prost(bool, optional, tag = "7")]
    pub is_legacy: Option<bool>,
    #[prost(string, optional, tag = "8")]
    pub extension_list_url: Option<String>,
    #[prost(string, optional, tag = "9")]
    pub icon_url: Option<String>,
}

// ---- source preferences ---------------------------------------------------------------------

/// One Source's settings from the phone, decoded from a raw `BackupSourcePreferences`.
///
/// Mihon writes `BackupSourcePreferences { sourceKey = 1, prefs = 2 }`, each pref a
/// `BackupPreference { key = 1, value = 2 }` whose value is a kotlinx-serialization polymorphic
/// `PreferenceValue`: a message holding the class name (1) and that class's own message (2), whose
/// only field (1) is the value. `sourceKey` is the Source's SharedPreferences name, `source_<id>`.
#[derive(Clone, Debug, PartialEq)]
pub struct SourcePreferences {
    pub source_key: String,
    pub prefs: Vec<Preference>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Preference {
    pub key: String,
    pub value: PrefValue,
}

/// The six kinds of value Android SharedPreferences (and so Mihon's Backup) can hold.
#[derive(Clone, Debug, PartialEq)]
pub enum PrefValue {
    Int(i32),
    Long(i64),
    Float(f32),
    String(String),
    Bool(bool),
    StringSet(Vec<String>),
}

impl SourcePreferences {
    /// The Source id from `source_<id>`, or `None` for any other key.
    pub fn source_id(&self) -> Option<i64> {
        self.source_key.strip_prefix("source_")?.parse().ok()
    }

    /// Decode one raw `BackupSourcePreferences`. Prefs of an unknown kind are skipped.
    pub fn decode_raw(raw: &[u8]) -> Result<Self, Error> {
        let msg = RawSourcePrefs::decode(raw)?;
        let prefs = msg
            .prefs
            .into_iter()
            .filter_map(|p| {
                let value = p.value?;
                Some(Preference { key: p.key, value: PrefValue::decode(&value.type_name, &value.value)? })
            })
            .collect();
        Ok(Self { source_key: msg.source_key, prefs })
    }

    /// Encode as a raw `BackupSourcePreferences`, as Mihon writes it.
    pub fn encode_raw(&self) -> Vec<u8> {
        RawSourcePrefs {
            source_key: self.source_key.clone(),
            prefs: self
                .prefs
                .iter()
                .map(|p| {
                    let (name, value) = p.value.encode();
                    RawPreference {
                        key: p.key.clone(),
                        value: Some(RawPrefValue { type_name: format!("{MIHON_PREF_PACKAGE}.{name}"), value }),
                    }
                })
                .collect(),
        }
        .encode_to_vec()
    }
}

impl Backup {
    /// The phone's per-Source settings, decoded. Entries that don't decode are skipped; the raw
    /// bytes in `source_preferences` stay untouched for the next Backup.
    pub fn decoded_source_preferences(&self) -> Vec<SourcePreferences> {
        self.source_preferences.iter().filter_map(|raw| SourcePreferences::decode_raw(raw).ok()).collect()
    }
}

/// Where Mihon's `PreferenceValue` classes live (their serial names are fully qualified).
const MIHON_PREF_PACKAGE: &str = "eu.kanade.tachiyomi.data.backup.models";

impl PrefValue {
    /// `type_name` is the class's serial name; only its last part is matched, so a package move
    /// in Mihon doesn't break decoding.
    fn decode(type_name: &str, raw: &[u8]) -> Option<Self> {
        let class = type_name.rsplit('.').next().unwrap_or(type_name);
        Some(match class {
            "IntPreferenceValue" => Self::Int(IntValue::decode(raw).ok()?.value),
            "LongPreferenceValue" => Self::Long(LongValue::decode(raw).ok()?.value),
            "FloatPreferenceValue" => Self::Float(FloatValue::decode(raw).ok()?.value),
            "StringPreferenceValue" => Self::String(StringValue::decode(raw).ok()?.value),
            "BooleanPreferenceValue" => Self::Bool(BoolValue::decode(raw).ok()?.value),
            "StringSetPreferenceValue" => Self::StringSet(StringSetValue::decode(raw).ok()?.value),
            _ => return None,
        })
    }

    fn encode(&self) -> (&'static str, Vec<u8>) {
        match self {
            Self::Int(v) => ("IntPreferenceValue", IntValue { value: *v }.encode_to_vec()),
            Self::Long(v) => ("LongPreferenceValue", LongValue { value: *v }.encode_to_vec()),
            Self::Float(v) => ("FloatPreferenceValue", FloatValue { value: *v }.encode_to_vec()),
            Self::String(v) => ("StringPreferenceValue", StringValue { value: v.clone() }.encode_to_vec()),
            Self::Bool(v) => ("BooleanPreferenceValue", BoolValue { value: *v }.encode_to_vec()),
            Self::StringSet(v) => ("StringSetPreferenceValue", StringSetValue { value: v.clone() }.encode_to_vec()),
        }
    }
}

#[derive(Clone, PartialEq, Message)]
struct RawSourcePrefs {
    #[prost(string, required, tag = "1")]
    source_key: String,
    #[prost(message, repeated, tag = "2")]
    prefs: Vec<RawPreference>,
}

#[derive(Clone, PartialEq, Message)]
struct RawPreference {
    #[prost(string, required, tag = "1")]
    key: String,
    #[prost(message, optional, tag = "2")]
    value: Option<RawPrefValue>,
}

/// kotlinx-serialization's polymorphic wrapper.
///
/// Every value field here is `required`, so it is written even when it holds its default
/// (`false`, `0`, `""`, an empty message): Mihon's classes have no defaults, and kotlinx turns
/// a missing one into an error that fails the phone's whole Restore. (A plain proto3 field is
/// left out at its default.) A set's elements stay `repeated`: Mihon writes none for an empty set.
#[derive(Clone, PartialEq, Message)]
struct RawPrefValue {
    #[prost(string, required, tag = "1")]
    type_name: String,
    #[prost(bytes = "vec", required, tag = "2")]
    value: Vec<u8>,
}

#[derive(Clone, PartialEq, Message)]
struct IntValue {
    #[prost(int32, required, tag = "1")]
    value: i32,
}
#[derive(Clone, PartialEq, Message)]
struct LongValue {
    #[prost(int64, required, tag = "1")]
    value: i64,
}
#[derive(Clone, PartialEq, Message)]
struct FloatValue {
    #[prost(float, required, tag = "1")]
    value: f32,
}
#[derive(Clone, PartialEq, Message)]
struct StringValue {
    #[prost(string, required, tag = "1")]
    value: String,
}
#[derive(Clone, PartialEq, Message)]
struct BoolValue {
    #[prost(bool, required, tag = "1")]
    value: bool,
}
#[derive(Clone, PartialEq, Message)]
struct StringSetValue {
    #[prost(string, repeated, tag = "1")]
    value: Vec<String>,
}

impl Backup {
    /// Decode a backup from raw bytes; gzip is detected automatically.
    pub fn decode_bytes(raw: &[u8]) -> Result<Self, Error> {
        if raw.starts_with(&[0x1f, 0x8b]) {
            let mut data = Vec::with_capacity(raw.len() * 4);
            GzDecoder::new(raw).read_to_end(&mut data)?;
            Ok(Backup::decode(data.as_slice())?)
        } else {
            Ok(Backup::decode(raw)?)
        }
    }

    pub fn read_file(path: impl AsRef<std::path::Path>) -> Result<Self, Error> {
        Self::decode_bytes(&std::fs::read(path)?)
    }

    /// Encode as a gzip-compressed `.tachibk`, filling every field Mihon requires.
    pub fn encode_gzip(&self) -> Result<Vec<u8>, Error> {
        let mut backup = self.clone();
        backup.fill_required();
        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        enc.write_all(&backup.encode_to_vec())?;
        Ok(enc.finish()?)
    }

    fn fill_required(&mut self) {
        for m in &mut self.manga {
            m.source.get_or_insert(0);
            m.url.get_or_insert_with(String::new);
            m.favorite.get_or_insert(true);
            for c in &mut m.chapters {
                c.url.get_or_insert_with(String::new);
                c.name.get_or_insert_with(String::new);
            }
            for h in &mut m.history {
                h.url.get_or_insert_with(String::new);
                h.last_read.get_or_insert(0);
            }
            for t in &mut m.tracking {
                t.sync_id.get_or_insert(0);
                t.library_id.get_or_insert(0);
            }
        }
        for c in &mut self.categories {
            c.name.get_or_insert_with(String::new);
        }
        for s in &mut self.sources {
            s.source_id.get_or_insert(0);
        }
        for r in &mut self.extension_repos {
            r.index_url.get_or_insert_with(String::new);
            r.name.get_or_insert_with(String::new);
            r.signing_key.get_or_insert_with(String::new);
            r.contact_website.get_or_insert_with(String::new);
        }
    }
}

/// Changing a few chapter fields in a backup's bytes without decoding it, so every field this
/// crate doesn't know (Komikku's, SyncYomi's, a future Mihon's) stays exactly as it was.
pub mod raw {
    /// New values for the fields Komikku's sync merge reads on one chapter:
    /// `manga`-th manga in the file, its `chapter`-th chapter (as `Backup::manga[..].chapters[..]`).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct ChapterPatch {
        pub manga: usize,
        pub chapter: usize,
        pub read: bool,
        pub bookmark: bool,
        pub last_page_read: i64,
        pub last_modified_at: i64,
        pub version: i64,
    }

    /// One field as it sits in the bytes: number, wire type, the whole field, its payload.
    pub struct Field<'a> {
        pub number: u32,
        pub wire: u8,
        pub whole: &'a [u8],
        pub payload: &'a [u8],
    }

    fn varint(buf: &[u8], at: &mut usize) -> Option<u64> {
        let mut v = 0u64;
        for shift in (0..64).step_by(7) {
            let b = *buf.get(*at)?;
            *at += 1;
            v |= ((b & 0x7f) as u64) << shift;
            if b < 0x80 {
                return Some(v);
            }
        }
        None
    }

    fn put_varint(out: &mut Vec<u8>, mut v: u64) {
        while v >= 0x80 {
            out.push(v as u8 | 0x80);
            v >>= 7;
        }
        out.push(v as u8);
    }

    /// The fields of one message, in order. `None` if the bytes aren't a protobuf message.
    pub fn fields(buf: &[u8]) -> Option<Vec<Field<'_>>> {
        let mut out = Vec::new();
        let mut at = 0;
        while at < buf.len() {
            let start = at;
            let key = varint(buf, &mut at)?;
            let wire = (key & 7) as u8;
            let from = at;
            match wire {
                0 => {
                    varint(buf, &mut at)?;
                }
                1 => at += 8,
                5 => at += 4,
                2 => {
                    let len = varint(buf, &mut at)? as usize;
                    let end = at.checked_add(len)?;
                    out.push(Field { number: (key >> 3) as u32, wire, whole: buf.get(start..end)?, payload: &buf[at..end] });
                    at = end;
                    continue;
                }
                _ => return None,
            }
            out.push(Field { number: (key >> 3) as u32, wire, whole: buf.get(start..at)?, payload: &buf[from..at] });
        }
        Some(out)
    }

    fn put_message(out: &mut Vec<u8>, number: u32, body: &[u8]) {
        put_varint(out, ((number as u64) << 3) | 2);
        put_varint(out, body.len() as u64);
        out.extend_from_slice(body);
    }

    fn put_varint_field(out: &mut Vec<u8>, number: u32, v: i64) {
        put_varint(out, (number as u64) << 3);
        put_varint(out, v as u64);
    }

    /// Komikku / TachiyomiSY custom edits for one manga (fields 602, 603, 800–805).
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct CustomEditPatch {
        pub status: i32,
        pub thumbnail_url: Option<String>,
        pub title: Option<String>,
        pub artist: Option<String>,
        pub author: Option<String>,
        pub description: Option<String>,
        pub genre: Vec<String>,
    }

    /// Library state, history, and custom edits for one manga (`Backup::manga[manga]`): each
    /// `Some` replaces every occurrence of that field.
    #[derive(Clone, Debug, Default, PartialEq)]
    pub struct MangaPatch {
        pub manga: usize,
        pub favorite: Option<bool>,
        pub favorite_modified_at: Option<i64>,
        pub date_added: Option<i64>,
        /// Category `order`s, as Komikku lists them.
        pub categories: Option<Vec<i64>>,
        pub version: Option<i64>,
        pub history: Option<Vec<super::BackupHistory>>,
        pub custom: Option<CustomEditPatch>,
    }

    /// Everything to change in a Komikku sync file. Nothing else in it is touched.
    #[derive(Clone, Debug, Default, PartialEq)]
    pub struct FileEdits {
        pub chapters: Vec<ChapterPatch>,
        pub manga: Vec<MangaPatch>,
        /// A chapter to add to the `.0`-th manga.
        pub add_chapters: Vec<(usize, super::BackupChapter)>,
        pub add_manga: Vec<super::BackupManga>,
        pub add_categories: Vec<super::BackupCategory>,
        pub add_saved_searches: Vec<super::BackupSavedSearch>,
    }

    impl FileEdits {
        pub fn is_empty(&self) -> bool {
            self.chapters.is_empty()
                && self.manga.is_empty()
                && self.add_chapters.is_empty()
                && self.add_manga.is_empty()
                && self.add_categories.is_empty()
                && self.add_saved_searches.is_empty()
        }
    }

    /// One chapter's message with its five sync fields replaced; the rest copied as it was.
    fn patch_chapter(payload: &[u8], p: &ChapterPatch) -> Option<Vec<u8>> {
        let mut ch = Vec::with_capacity(payload.len() + 16);
        for h in fields(payload)? {
            if !matches!(h.number, 4 | 5 | 6 | 11 | 12) {
                ch.extend_from_slice(h.whole);
            }
        }
        for (number, v) in [(4, p.read as i64), (5, p.bookmark as i64), (6, p.last_page_read), (11, p.last_modified_at), (12, p.version)] {
            if v != 0 {
                put_varint_field(&mut ch, number, v);
            }
        }
        Some(ch)
    }

    fn edit_manga(payload: &[u8], mi: usize, e: &FileEdits) -> Option<Vec<u8>> {
        use prost::Message;
        let patch = e.manga.iter().find(|p| p.manga == mi);
        let replaced = |n: u32| {
            patch.is_some_and(|p| match n {
                100 => p.favorite.is_some(),
                107 => p.favorite_modified_at.is_some(),
                13 => p.date_added.is_some(),
                17 => p.categories.is_some(),
                109 => p.version.is_some(),
                104 => p.history.is_some(),
                602 | 603 | 800 | 801 | 802 | 804 | 805 => p.custom.is_some(),
                _ => false,
            })
        };
        let mut out = Vec::with_capacity(payload.len() + 64);
        let mut ci = 0;
        for g in fields(payload)? {
            if g.number == 16 && g.wire == 2 {
                match e.chapters.iter().find(|p| p.manga == mi && p.chapter == ci) {
                    None => out.extend_from_slice(g.whole),
                    Some(p) => put_message(&mut out, 16, &patch_chapter(g.payload, p)?),
                }
                ci += 1;
            } else if !replaced(g.number) {
                out.extend_from_slice(g.whole);
            }
        }
        if let Some(p) = patch {
            if let Some(v) = p.favorite {
                put_varint_field(&mut out, 100, v as i64);
            }
            for (number, v) in [(107, p.favorite_modified_at), (13, p.date_added), (109, p.version)] {
                if let Some(v) = v {
                    put_varint_field(&mut out, number, v);
                }
            }
            for &order in p.categories.iter().flatten() {
                put_varint_field(&mut out, 17, order);
            }
            for h in p.history.iter().flatten() {
                put_message(&mut out, 104, &h.encode_to_vec());
            }
            if let Some(c) = &p.custom {
                if c.status != 0 {
                    put_varint_field(&mut out, 602, c.status as i64);
                }
                for (number, s) in [
                    (603, c.thumbnail_url.as_deref()),
                    (800, c.title.as_deref()),
                    (801, c.artist.as_deref()),
                    (802, c.author.as_deref()),
                    (804, c.description.as_deref()),
                ] {
                    if let Some(s) = s {
                        put_message(&mut out, number, s.as_bytes());
                    }
                }
                for g in &c.genre {
                    put_message(&mut out, 805, g.as_bytes());
                }
            }
        }
        for (_, c) in e.add_chapters.iter().filter(|(m, _)| *m == mi) {
            put_message(&mut out, 16, &c.encode_to_vec());
        }
        Some(out)
    }

    /// The same backup with `e` made. Everything else, known or not, is copied byte for byte
    /// and stays in place; a manga with nothing to change is its own bytes. `raw` is the
    /// protobuf itself (not gzip), and may be empty. `None` if it can't be read.
    pub fn edit(raw: &[u8], e: &FileEdits) -> Option<Vec<u8>> {
        use prost::Message;
        if e.is_empty() {
            return Some(raw.to_vec());
        }
        let mut out = Vec::with_capacity(raw.len() + 256);
        let mut mi = 0;
        for f in fields(raw)? {
            if !(f.number == 1 && f.wire == 2) {
                out.extend_from_slice(f.whole);
                continue;
            }
            let touched = e.chapters.iter().any(|p| p.manga == mi)
                || e.manga.iter().any(|p| p.manga == mi)
                || e.add_chapters.iter().any(|(m, _)| *m == mi);
            if touched {
                put_message(&mut out, 1, &edit_manga(f.payload, mi, e)?);
            } else {
                out.extend_from_slice(f.whole);
            }
            mi += 1;
        }
        for m in &e.add_manga {
            put_message(&mut out, 1, &m.encode_to_vec());
        }
        for c in &e.add_categories {
            put_message(&mut out, 2, &c.encode_to_vec());
        }
        for s in &e.add_saved_searches {
            put_message(&mut out, 600, &s.encode_to_vec());
        }
        Some(out)
    }

    /// [`edit`] on a file as stored: gzip is undone and redone if the file had it.
    pub fn edit_file(file: &[u8], e: &FileEdits) -> Option<Vec<u8>> {
        use std::io::{Read, Write};
        if e.is_empty() {
            return Some(file.to_vec());
        }
        if file.starts_with(&[0x1f, 0x8b]) {
            let mut inner = Vec::new();
            flate2::read::GzDecoder::new(file).read_to_end(&mut inner).ok()?;
            let edited = edit(&inner, e)?;
            let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
            enc.write_all(&edited).ok()?;
            enc.finish().ok()
        } else {
            edit(file, e)
        }
    }

    /// The same backup with those chapters' five sync fields replaced ([`edit`] with only
    /// chapter patches).
    pub fn patch_chapters(raw: &[u8], patches: &[ChapterPatch]) -> Option<Vec<u8>> {
        edit(raw, &FileEdits { chapters: patches.to_vec(), ..Default::default() })
    }

    /// [`patch_chapters`] on a file as stored.
    pub fn patch_file(file: &[u8], patches: &[ChapterPatch]) -> Option<Vec<u8>> {
        edit_file(file, &FileEdits { chapters: patches.to_vec(), ..Default::default() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A backup with fields this crate doesn't know at every level (top, manga, chapter):
    /// patching one chapter leaves all of them, and everything else, byte for byte.
    /// Unknown fields: a string 7000, a varint 7001, a fixed64 7002, a fixed32 7003.
    fn raw_unknown() -> Vec<u8> {
        let mut u = raw_msg(7000, b"komikku-only \xff\x00 bytes");
        prost::encoding::encode_key(7001, prost::encoding::WireType::Varint, &mut u);
        prost::encoding::encode_varint(u64::MAX, &mut u);
        prost::encoding::encode_key(7002, prost::encoding::WireType::SixtyFourBit, &mut u);
        u.extend_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        prost::encoding::encode_key(7003, prost::encoding::WireType::ThirtyTwoBit, &mut u);
        u.extend_from_slice(&[9, 8, 7, 6]);
        u
    }

    fn raw_msg(number: u32, body: &[u8]) -> Vec<u8> {
        let mut v = vec![];
        prost::encoding::encode_key(number, prost::encoding::WireType::LengthDelimited, &mut v);
        prost::encoding::encode_varint(body.len() as u64, &mut v);
        v.extend_from_slice(body);
        v
    }

    /// Two manga of two chapters and one category, with unknown fields at every level.
    fn file_with_unknowns() -> Vec<u8> {
        let mut file = raw_unknown();
        for m in 0..2 {
            let mut b = BackupManga { source: Some(42), url: Some(format!("/m/{m}")), title: format!("Manga {m}"), favorite: Some(true), version: 5, categories: vec![1], ..Default::default() }.encode_to_vec();
            b.extend(raw_unknown());
            for c in 0..2 {
                let mut ch = BackupChapter { url: Some(format!("/m/{m}/c/{c}")), last_page_read: 3, version: 2, ..Default::default() }.encode_to_vec();
                ch.extend(raw_unknown());
                b.extend(raw_msg(16, &ch));
            }
            file.extend(raw_msg(1, &b));
        }
        file.extend(raw_msg(2, &BackupCategory { name: Some("Reading".into()), order: 1, ..Default::default() }.encode_to_vec()));
        file.extend(raw_unknown());
        file
    }

    fn unknowns(buf: &[u8]) -> Vec<Vec<u8>> {
        super::raw::fields(buf).unwrap().into_iter().filter(|f| f.number >= 7000).map(|f| f.whole.to_vec()).collect()
    }

    fn payloads(buf: &[u8], number: u32) -> Vec<Vec<u8>> {
        super::raw::fields(buf).unwrap().into_iter().filter(|f| f.number == number).map(|f| f.payload.to_vec()).collect()
    }

    #[test]
    fn edits_keep_unknown_fields_byte_for_byte() {
        use super::raw::{ChapterPatch, FileEdits, MangaPatch, edit};
        let file = file_with_unknowns();
        let e = FileEdits {
            chapters: vec![ChapterPatch { manga: 0, chapter: 1, read: true, bookmark: true, last_page_read: 9, last_modified_at: 50, version: 4 }],
            manga: vec![MangaPatch {
                manga: 0,
                favorite: Some(false),
                favorite_modified_at: Some(5),
                date_added: None,
                categories: Some(vec![2, 0]),
                version: Some(7),
                history: Some(vec![BackupHistory { url: Some("/m/0/c/1".into()), last_read: Some(1234), read_duration: 60 }]),
                custom: Some(super::raw::CustomEditPatch {
                    status: 2,
                    thumbnail_url: Some("https://example.invalid/c.jpg".into()),
                    title: Some("Custom Title".into()),
                    artist: Some("Artist".into()),
                    author: Some("Author".into()),
                    description: Some("Desc".into()),
                    genre: vec!["Action".into(), "Drama".into()],
                }),
            }],
            add_chapters: vec![(0, BackupChapter { url: Some("/m/0/c/9".into()), ..Default::default() })],
            add_manga: vec![BackupManga { source: Some(7), url: Some("/new".into()), title: "New".into(), favorite: Some(true), ..Default::default() }],
            add_categories: vec![BackupCategory { name: Some("Later".into()), order: 3, ..Default::default() }],
            add_saved_searches: vec![BackupSavedSearch { name: "Romance".into(), query: "love".into(), filter_list: "[]".into(), source: 42 }],
        };
        let out = edit(&file, &e).unwrap();
        let b = Backup::decode_bytes(&out).unwrap();
        let m0 = &b.manga[0];
        assert_eq!((m0.favorite, m0.favorite_modified_at, m0.categories.clone(), m0.version), (Some(false), Some(5), vec![2, 0], 7));
        assert_eq!((m0.custom_status, m0.custom_title.as_deref(), m0.custom_author.as_deref(), m0.custom_artist.as_deref()), (2, Some("Custom Title"), Some("Author"), Some("Artist")));
        assert_eq!((m0.custom_description.as_deref(), m0.custom_thumbnail_url.as_deref(), m0.custom_genre.as_slice()), (Some("Desc"), Some("https://example.invalid/c.jpg"), &["Action".to_owned(), "Drama".to_owned()][..]));
        assert_eq!(b.saved_searches.len(), 1);
        assert_eq!((b.saved_searches[0].source, b.saved_searches[0].name.as_str(), b.saved_searches[0].query.as_str()), (42, "Romance", "love"));
        assert_eq!((m0.history.len(), m0.history[0].last_read, m0.history[0].read_duration), (1, Some(1234), 60));
        let c1 = &m0.chapters[1];
        assert_eq!((c1.read, c1.bookmark, c1.last_page_read, c1.last_modified_at, c1.version), (true, true, 9, 50, 4));
        assert_eq!(m0.chapters.iter().map(|c| c.url.clone().unwrap()).collect::<Vec<_>>(), ["/m/0/c/0", "/m/0/c/1", "/m/0/c/9"]);
        assert_eq!(b.manga.iter().map(|m| m.url.clone().unwrap()).collect::<Vec<_>>(), ["/m/0", "/m/1", "/new"]);
        assert_eq!(b.categories.iter().map(|c| c.name.clone().unwrap()).collect::<Vec<_>>(), ["Reading", "Later"]);
        // Unknown fields at every level, byte for byte; the manga with no edits is the same bytes.
        assert_eq!(unknowns(&out), unknowns(&file));
        let (old_manga, new_manga) = (payloads(&file, 1), payloads(&out, 1));
        assert_eq!(unknowns(&new_manga[0]), unknowns(&old_manga[0]));
        for (old, new) in payloads(&old_manga[0], 16).iter().zip(payloads(&new_manga[0], 16)) {
            assert_eq!(unknowns(&new), unknowns(old));
        }
        assert_eq!(new_manga[1], old_manga[1]);
    }

    #[test]
    fn no_edits_is_the_same_bytes() {
        let file = file_with_unknowns();
        assert_eq!(super::raw::edit(&file, &super::raw::FileEdits::default()), Some(file));
    }

    #[test]
    fn additions_to_nothing_make_a_backup() {
        let e = super::raw::FileEdits {
            add_manga: vec![BackupManga { source: Some(1), url: Some("/a".into()), title: "A".into(), ..Default::default() }],
            add_categories: vec![BackupCategory { name: Some("Later".into()), ..Default::default() }],
            ..Default::default()
        };
        let b = Backup::decode_bytes(&super::raw::edit(&[], &e).unwrap()).unwrap();
        assert_eq!((b.manga.len(), b.manga[0].title.as_str(), b.categories.len()), (1, "A", 1));
    }

    #[test]
    fn gzip_in_gzip_out() {
        use std::io::Write;
        let file = file_with_unknowns();
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gz.write_all(&file).unwrap();
        let gz = gz.finish().unwrap();
        let e = super::raw::FileEdits {
            manga: vec![super::raw::MangaPatch { manga: 1, favorite: Some(false), ..Default::default() }],
            ..Default::default()
        };
        let out = super::raw::edit_file(&gz, &e).unwrap();
        assert!(out.starts_with(&[0x1f, 0x8b]), "still gzip");
        assert_eq!(Backup::decode_bytes(&out).unwrap().manga[1].favorite, Some(false));
    }

    #[test]
    fn patching_a_chapter_keeps_unknown_fields_byte_for_byte() {
        use super::raw::{ChapterPatch, fields, patch_chapters};
        fn msg(number: u32, body: &[u8]) -> Vec<u8> {
            let mut v = vec![];
            prost::encoding::encode_key(number, prost::encoding::WireType::LengthDelimited, &mut v);
            prost::encoding::encode_varint(body.len() as u64, &mut v);
            v.extend_from_slice(body);
            v
        }
        // Unknown: a string field 7000, a varint 7001, a fixed64 7002, a fixed32 7003.
        let unknown = || {
            let mut u = msg(7000, b"komikku-only \xff\x00 bytes");
            prost::encoding::encode_key(7001, prost::encoding::WireType::Varint, &mut u);
            prost::encoding::encode_varint(u64::MAX, &mut u);
            prost::encoding::encode_key(7002, prost::encoding::WireType::SixtyFourBit, &mut u);
            u.extend_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
            prost::encoding::encode_key(7003, prost::encoding::WireType::ThirtyTwoBit, &mut u);
            u.extend_from_slice(&[9, 8, 7, 6]);
            u
        };
        let chapter = |i: i64| {
            let mut c = BackupChapter { url: Some(format!("/c/{i}")), name: Some(format!("Chapter {i}")), read: i == 1, last_page_read: 3, version: 2, last_modified_at: 100, chapter_number: i as f32, ..Default::default() }.encode_to_vec();
            c.splice(0..0, unknown()); // unknown fields before, and after, the known ones
            c.extend(unknown());
            c
        };
        let manga = |m: i64| {
            let mut b = BackupManga { source: Some(42), url: Some(format!("/m/{m}")), title: format!("Manga {m}"), version: 5, ..Default::default() }.encode_to_vec();
            b.extend(unknown());
            for i in 0..3 {
                b.extend(msg(16, &chapter(i)));
                b.extend(unknown()); // and between chapters
            }
            b
        };
        let mut file = unknown();
        for m in 0..3 {
            file.extend(msg(1, &manga(m)));
        }
        file.extend(msg(2, &BackupCategory { name: Some("Reading".into()), ..Default::default() }.encode_to_vec()));
        file.extend(unknown());

        assert_eq!(patch_chapters(&file, &[]).unwrap(), file, "nothing to change: the same bytes");
        let patch = ChapterPatch { manga: 1, chapter: 2, read: true, bookmark: false, last_page_read: 0, last_modified_at: 777, version: 3 };
        let out = patch_chapters(&file, &[patch]).unwrap();

        // Top level: every field identical except manga 1.
        let (a, b) = (fields(&file).unwrap(), fields(&out).unwrap());
        assert_eq!(a.len(), b.len());
        let mangas: Vec<usize> = (0..a.len()).filter(|&i| a[i].number == 1).collect();
        for i in 0..a.len() {
            assert_eq!((a[i].number, a[i].wire), (b[i].number, b[i].wire));
            if i != mangas[1] {
                assert_eq!(a[i].whole, b[i].whole, "top-level field {i} changed");
            }
        }
        // Inside manga 1: every field identical except its chapter 2.
        let (ma, mb) = (fields(a[mangas[1]].payload).unwrap(), fields(b[mangas[1]].payload).unwrap());
        assert_eq!(ma.len(), mb.len());
        let chapters: Vec<usize> = (0..ma.len()).filter(|&i| ma[i].number == 16).collect();
        for i in 0..ma.len() {
            if i != chapters[2] {
                assert_eq!(ma[i].whole, mb[i].whole, "manga field {i} changed");
            }
        }
        // Inside that chapter: every field but 4, 5, 6, 11, 12 identical and in the same order.
        let keep = |f: &&super::raw::Field| !matches!(f.number, 4 | 5 | 6 | 11 | 12);
        let (ca, cb) = (fields(ma[chapters[2]].payload).unwrap(), fields(mb[chapters[2]].payload).unwrap());
        let (ka, kb): (Vec<&[u8]>, Vec<&[u8]>) = (ca.iter().filter(keep).map(|f| f.whole).collect(), cb.iter().filter(keep).map(|f| f.whole).collect());
        assert_eq!(ka, kb);
        assert_eq!(ka.iter().filter(|w| w.windows(12).any(|x| x == b"komikku-only")).count(), 2, "both unknown strings are still there");
        // And the known fields read back as patched; the neighbours as they were.
        let back = Backup::decode(out.as_slice()).unwrap();
        let c = &back.manga[1].chapters[2];
        assert_eq!((c.read, c.last_page_read, c.version, c.last_modified_at, c.name.as_deref()), (true, 0, 3, 777, Some("Chapter 2")));
        assert_eq!(back.manga[1].chapters[1], Backup::decode(file.as_slice()).unwrap().manga[1].chapters[1]);
        // The same through gzip, as a `.tachibk` is stored.
        let gz = {
            use std::io::Write;
            let mut e = GzEncoder::new(Vec::new(), Compression::default());
            e.write_all(&file).unwrap();
            e.finish().unwrap()
        };
        let mut inner = Vec::new();
        std::io::Read::read_to_end(&mut GzDecoder::new(super::raw::patch_file(&gz, &[patch]).unwrap().as_slice()), &mut inner).unwrap();
        assert_eq!(inner, out);
    }

    #[test]
    fn sync_fields_survive_a_round_trip() {
        let backup = Backup {
            manga: vec![BackupManga {
                source: Some(1),
                url: Some("/x".into()),
                last_modified_at: 1_797_000_000,
                version: 7,
                chapters: vec![BackupChapter { url: Some("/x/1".into()), read: true, last_modified_at: 1_797_000_100, version: 3, ..Default::default() }],
                ..Default::default()
            }],
            categories: vec![BackupCategory { name: Some("Reading".into()), version: 2, uid: Some("u-1".into()), last_modified_at: 5, ..Default::default() }],
            ..Default::default()
        };
        let back = Backup::decode_bytes(&backup.encode_gzip().unwrap()).unwrap();
        assert_eq!(back.manga[0].version, 7);
        assert_eq!(back.manga[0].last_modified_at, 1_797_000_000);
        assert_eq!((back.manga[0].chapters[0].version, back.manga[0].chapters[0].last_modified_at), (3, 1_797_000_100));
        assert_eq!((back.categories[0].version, back.categories[0].uid.as_deref(), back.categories[0].last_modified_at), (2, Some("u-1"), 5));
        // The numbers on the wire are the ones Mihon, Komikku and SyncYomi use.
        let raw = prost::Message::encode_to_vec(&BackupChapter { version: 3, last_modified_at: 9, ..Default::default() });
        assert_eq!(raw, [11 << 3, 9, 12 << 3, 3]);
    }

    #[test]
    fn saved_searches_are_field_600() {
        let backup = Backup {
            saved_searches: vec![BackupSavedSearch {
                name: "Romance".into(),
                query: "love".into(),
                filter_list: "[]".into(),
                source: 42,
            }],
            ..Default::default()
        };
        let bytes = backup.encode_to_vec();
        // Field 600, length-delimited: (600 << 3) | 2 = 4802, as a varint.
        assert!(bytes.starts_with(&[0xC2, 0x25]), "{bytes:02x?}");
        assert_eq!(Backup::decode(bytes.as_slice()).unwrap(), backup);
    }

    #[test]
    fn merged_references_are_field_600_with_every_field_written() {
        let manga = BackupManga { merged_manga_references: vec![BackupMergedMangaReference::default()], ..Default::default() };
        let bytes = manga.encode_to_vec();
        // Field 600, length-delimited: (600 << 3) | 2 = 4802 as a varint.
        let at = bytes.windows(2).position(|w| w == [0xc2, 0x25]).expect("field 600");
        let reference = &bytes[at + 3..at + 3 + bytes[at + 2] as usize];
        // Komikku requires all eight: each is written though false, 0 or empty.
        assert_eq!(reference, [0x08, 0, 0x10, 0, 0x18, 0, 0x20, 0, 0x28, 0, 0x32, 0, 0x3a, 0, 0x40, 0]);
        let own = BackupMergedMangaReference {
            is_info_manga: false,
            get_chapter_updates: false,
            chapter_sort_mode: 1,
            chapter_priority: -1,
            download_chapters: false,
            merge_url: "/a".into(),
            manga_url: "/a".into(),
            manga_source_id: 6969,
        };
        let manga = BackupManga { merged_manga_references: vec![own.clone()], ..Default::default() };
        assert_eq!(BackupManga::decode(manga.encode_to_vec().as_slice()).unwrap().merged_manga_references, [own]);
    }

    #[test]
    fn feeds_are_field_610() {
        let romance = BackupSavedSearch { name: "Romance".into(), query: "love".into(), filter_list: "[]".into(), source: 42 };
        let backup = Backup {
            feeds: vec![BackupFeed { source: 42, global: Some(false), saved_search: Some(romance.clone()) }],
            ..Default::default()
        };
        let bytes = backup.encode_to_vec();
        // Field 610, length-delimited: (610 << 3) | 2 = 4882, as a varint; then the length.
        assert!(bytes.starts_with(&[0x92, 0x26]), "{bytes:02x?}");
        // source = 42, global = false written out, then the saved search as field 9.
        assert_eq!(bytes[3..8], [0x08, 42, 0x10, 0x00, 0x4A], "{bytes:02x?}");
        assert_eq!(bytes[9..], romance.encode_to_vec()[..]);
        assert_eq!(Backup::decode(bytes.as_slice()).unwrap(), backup);
        // Komikku leaves `global` out when it's true.
        let latest = BackupFeed::decode([0x08, 42].as_slice()).unwrap();
        assert!(latest.is_global());
        assert_eq!((latest.source, latest.saved_search), (42, None));
    }

    #[test]
    fn non_favorite_survives_roundtrip() {
        let backup = Backup {
            manga: vec![BackupManga {
                source: Some(1),
                url: Some("/m/1".into()),
                title: "Read but not in library".into(),
                favorite: Some(false),
                tracking: vec![BackupTracking { sync_id: Some(2), library_id: Some(0), ..Default::default() }],
                ..Default::default()
            }],
            ..Default::default()
        };
        let decoded = Backup::decode_bytes(&backup.encode_gzip().unwrap()).unwrap();
        assert!(!decoded.manga[0].is_favorite());
        // library_id = 0 must still be present on the wire (Mihon requires it).
        assert_eq!(decoded.manga[0].tracking[0].library_id, Some(0));
    }

    #[test]
    fn missing_favorite_means_true() {
        let manga = BackupManga { source: Some(1), url: Some("/x".into()), ..Default::default() };
        let raw = Backup { manga: vec![manga], ..Default::default() }.encode_to_vec();
        let mut decoded = Backup::decode(raw.as_slice()).unwrap();
        decoded.manga[0].favorite = None;
        assert!(decoded.manga[0].is_favorite());
    }

    #[test]
    fn categories_are_unpacked() {
        let manga = BackupManga { categories: vec![0, 1], ..Default::default() };
        let raw = manga.encode_to_vec();
        // tag 17, wire type 0 (varint) => key 0x88 0x01, once per element.
        let occurrences = raw.windows(2).filter(|w| w == &[0x88, 0x01]).count();
        assert_eq!(occurrences, 2);
    }

    /// One field in protobuf's wire format (short bodies only).
    fn field(tag: u32, wire: u8, body: &[u8]) -> Vec<u8> {
        let mut out = vec![((tag << 3) as u8) | wire];
        if wire == 2 {
            out.push(body.len() as u8);
        }
        out.extend_from_slice(body);
        out
    }

    /// A BackupSourcePreferences as Mihon writes it, built by hand from the wire format (not
    /// with this crate's encoder): (key, value class, value message) for each pref.
    fn mihon_bytes(source_key: &str, prefs: &[(&str, &str, Vec<u8>)]) -> Vec<u8> {
        let mut out = field(1, 2, source_key.as_bytes());
        for (key, class, inner) in prefs {
            let name = format!("eu.kanade.tachiyomi.data.backup.models.{class}");
            let value = [field(1, 2, name.as_bytes()), field(2, 2, inner)].concat();
            out.extend(field(2, 2, &[field(1, 2, key.as_bytes()), field(2, 2, &value)].concat()));
        }
        out
    }

    /// One pref of each kind Mihon has.
    fn mihon_known_prefs() -> Vec<(&'static str, &'static str, Vec<u8>)> {
        vec![
            ("i", "IntPreferenceValue", field(1, 0, &[0x2a])),
            ("l", "LongPreferenceValue", field(1, 0, &[0x80, 0x80, 0x80, 0x80, 0x10])),
            ("f", "FloatPreferenceValue", field(1, 5, &1.5f32.to_le_bytes())),
            ("s", "StringPreferenceValue", field(1, 2, b".256.jpg")),
            ("e", "StringPreferenceValue", field(1, 2, b"")),
            ("b", "BooleanPreferenceValue", field(1, 0, &[1])),
            ("set", "StringSetPreferenceValue", [field(1, 2, b"ja"), field(1, 2, b"ko")].concat()),
        ]
    }

    /// Mihon's bytes for one pref of each kind, and one of a kind this crate doesn't know.
    fn mihon_source_prefs() -> Vec<u8> {
        let mut prefs = mihon_known_prefs();
        prefs.push(("x", "SomethingNewPreferenceValue", field(1, 0, &[1])));
        mihon_bytes("source_2499283573021220255", &prefs)
    }

    /// Our encoder writes what Mihon writes, byte for byte. Mihon's value classes have no
    /// defaults, so a `false` or `0` left out (as protobuf does by default) makes the phone
    /// refuse the whole Backup.
    #[test]
    fn source_preferences_encode_as_mihon_writes_them() {
        let read = SourcePreferences::decode_raw(&mihon_source_prefs()).unwrap();
        assert_eq!(read.encode_raw(), mihon_bytes("source_2499283573021220255", &mihon_known_prefs()));

        let pref = |key: &str, value| Preference { key: key.into(), value };
        let defaults = SourcePreferences {
            source_key: "source_1".into(),
            prefs: vec![
                pref("i", PrefValue::Int(0)),
                pref("l", PrefValue::Long(0)),
                pref("f", PrefValue::Float(0.0)),
                pref("s", PrefValue::String(String::new())),
                pref("b", PrefValue::Bool(false)),
                pref("set", PrefValue::StringSet(Vec::new())),
            ],
        };
        let mihon = mihon_bytes(
            "source_1",
            &[
                ("i", "IntPreferenceValue", field(1, 0, &[0])),
                ("l", "LongPreferenceValue", field(1, 0, &[0])),
                ("f", "FloatPreferenceValue", field(1, 5, &0f32.to_le_bytes())),
                ("s", "StringPreferenceValue", field(1, 2, b"")),
                ("b", "BooleanPreferenceValue", field(1, 0, &[0])),
                // An empty set has no elements to write, but its (empty) value is still there.
                ("set", "StringSetPreferenceValue", Vec::new()),
            ],
        );
        assert_eq!(defaults.encode_raw(), mihon);
        assert_eq!(SourcePreferences::decode_raw(&mihon).unwrap(), defaults);
    }

    #[test]
    fn decodes_source_preferences() {
        let sp = SourcePreferences::decode_raw(&mihon_source_prefs()).unwrap();
        assert_eq!(sp.source_id(), Some(2_499_283_573_021_220_255));
        let got: Vec<(&str, &PrefValue)> = sp.prefs.iter().map(|p| (p.key.as_str(), &p.value)).collect();
        assert_eq!(
            got,
            vec![
                ("i", &PrefValue::Int(42)),
                ("l", &PrefValue::Long(1 << 32)),
                ("f", &PrefValue::Float(1.5)),
                ("s", &PrefValue::String(".256.jpg".into())),
                ("e", &PrefValue::String(String::new())),
                ("b", &PrefValue::Bool(true)),
                ("set", &PrefValue::StringSet(vec!["ja".into(), "ko".into()])),
            ]
        );
        // And our own encoder writes what we read.
        assert_eq!(SourcePreferences::decode_raw(&sp.encode_raw()).unwrap(), sp);
    }

    #[test]
    fn source_preferences_stay_raw_in_a_roundtrip() {
        let raw = mihon_source_prefs();
        let backup = Backup { source_preferences: vec![raw.clone()], ..Default::default() };
        let again = Backup::decode_bytes(&backup.encode_gzip().unwrap()).unwrap();
        assert_eq!(again.source_preferences, vec![raw]);
        assert_eq!(again.decoded_source_preferences().len(), 1);
    }

    #[test]
    fn source_id_only_from_source_keys() {
        let sp = |k: &str| SourcePreferences { source_key: k.into(), prefs: vec![] };
        assert_eq!(sp("source_-12").source_id(), Some(-12));
        assert_eq!(sp("source_../x").source_id(), None);
        assert_eq!(sp("other_1").source_id(), None);
    }

    /// Every source preference in a real backup decodes, with nothing skipped.
    #[test]
    fn real_backup_source_preferences_decode() {
        let Ok(path) = std::env::var("INKREEL_TEST_BACKUP") else { return };
        let backup = Backup::read_file(&path).unwrap();
        for raw in &backup.source_preferences {
            let sp = SourcePreferences::decode_raw(raw).unwrap();
            assert!(sp.source_id().is_some(), "unexpected source key {}", sp.source_key);
            let all = RawSourcePrefs::decode(raw.as_slice()).unwrap().prefs.len();
            assert_eq!(sp.prefs.len(), all, "a pref of an unknown kind in {}", sp.source_key);
        }
    }

    /// Round-trips a real Mihon backup when `INKREEL_TEST_BACKUP` points at one.
    #[test]
    fn real_backup_roundtrip() {
        let Ok(path) = std::env::var("INKREEL_TEST_BACKUP") else { return };
        let original = Backup::read_file(&path).unwrap();
        let again = Backup::decode_bytes(&original.encode_gzip().unwrap()).unwrap();
        let mut filled = original.clone();
        filled.fill_required();
        assert_eq!(filled, again);
    }
}
