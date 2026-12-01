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
//! Preferences are kept as raw message bytes so they survive a round trip untouched.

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
    #[prost(int64, optional, tag = "107")]
    pub favorite_modified_at: Option<i64>,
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

#[cfg(test)]
mod tests {
    use super::*;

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
