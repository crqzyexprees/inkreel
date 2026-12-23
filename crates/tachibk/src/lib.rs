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

    /// The same backup with those chapters' five sync fields replaced. Everything else, known
    /// or not, is copied byte for byte and stays in place; with no patches the result is the
    /// input. `raw` is the protobuf itself (not gzip). `None` if it can't be read.
    pub fn patch_chapters(raw: &[u8], patches: &[ChapterPatch]) -> Option<Vec<u8>> {
        if patches.is_empty() {
            return Some(raw.to_vec());
        }
        let mut out = Vec::with_capacity(raw.len() + patches.len() * 16);
        let mut mi = 0;
        for f in fields(raw)? {
            if !(f.number == 1 && f.wire == 2) {
                out.extend_from_slice(f.whole);
                continue;
            }
            if !patches.iter().any(|p| p.manga == mi) {
                out.extend_from_slice(f.whole);
                mi += 1;
                continue;
            }
            let mut manga = Vec::with_capacity(f.payload.len() + 32);
            let mut ci = 0;
            for g in fields(f.payload)? {
                if !(g.number == 16 && g.wire == 2) {
                    manga.extend_from_slice(g.whole);
                    continue;
                }
                match patches.iter().find(|p| p.manga == mi && p.chapter == ci) {
                    None => manga.extend_from_slice(g.whole),
                    Some(p) => {
                        let mut ch = Vec::with_capacity(g.payload.len() + 16);
                        for h in fields(g.payload)? {
                            if !matches!(h.number, 4 | 5 | 6 | 11 | 12) {
                                ch.extend_from_slice(h.whole);
                            }
                        }
                        for (number, v) in [(4, p.read as i64), (5, p.bookmark as i64), (6, p.last_page_read), (11, p.last_modified_at), (12, p.version)] {
                            if v != 0 {
                                put_varint(&mut ch, (number as u64) << 3);
                                put_varint(&mut ch, v as u64);
                            }
                        }
                        put_message(&mut manga, 16, &ch);
                    }
                }
                ci += 1;
            }
            put_message(&mut out, 1, &manga);
            mi += 1;
        }
        Some(out)
    }

    /// [`patch_chapters`] on a file as stored: gzip is undone and redone if the file had it.
    pub fn patch_file(file: &[u8], patches: &[ChapterPatch]) -> Option<Vec<u8>> {
        use std::io::{Read, Write};
        if patches.is_empty() {
            return Some(file.to_vec());
        }
        if file.starts_with(&[0x1f, 0x8b]) {
            let mut inner = Vec::new();
            flate2::read::GzDecoder::new(file).read_to_end(&mut inner).ok()?;
            let patched = patch_chapters(&inner, patches)?;
            let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
            enc.write_all(&patched).ok()?;
            enc.finish().ok()
        } else {
            patch_chapters(file, patches)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A backup with fields this crate doesn't know at every level (top, manga, chapter):
    /// patching one chapter leaves all of them, and everything else, byte for byte.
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
