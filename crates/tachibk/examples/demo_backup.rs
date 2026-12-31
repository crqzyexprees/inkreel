//! Writes a demo Mihon backup with made-up manga, so screenshots and end-to-end runs never need
//! anyone's real reading history. Covers point at `<cover-base>/<n>.jpg` (e.g. a local
//! `python3 -m http.server`); `dev/demo-covers.py` draws matching placeholder covers.
//!
//!     cargo run -p tachibk --example demo_backup -- demo.tachibk http://127.0.0.1:8765

use tachibk::{
    Backup, BackupCategory, BackupChapter, BackupHistory, BackupManga, BackupSavedSearch, BackupSource, PrefValue,
    Preference,
    SourcePreferences,
};

/// MangaDex (English), the Source every demo manga claims to come from.
const MANGADEX_EN: i64 = 2_499_283_573_021_220_255;

const TITLES: [&str; 18] = [
    "Moonlit Cartographer", "The Last Ink Witch", "Paper Lantern Detectives", "Salt & Static",
    "Garden of Quiet Machines", "Ninth Floor Ghosts", "Comet Bakery", "A Sword Made of Spring",
    "Harbor City Couriers", "The Orchard at World's End", "Nightshift Familiar", "Glass Fox Academy",
    "Rust and Roses", "Tidewatch", "Small Gods of the Subway", "Kite Runners of Ember Bay",
    "The Clockwork Librarian", "Silent Thunder Dojo",
];

fn main() {
    let mut args = std::env::args().skip(1);
    let out = args.next().unwrap_or_else(|| "demo.tachibk".into());
    let base = args.next().unwrap_or_else(|| "http://127.0.0.1:8765".into());
    let now = 1_764_500_000_000i64;
    let day = 86_400_000i64;
    let manga = TITLES
        .iter()
        .enumerate()
        .map(|(i, title)| {
            let total = 12 + (i * 7) % 40;
            // A mix: some finished, some partway, some untouched with new chapters.
            let read_upto = match i % 4 {
                0 => total / 2,
                1 => total - 3,
                2 => 0,
                _ => total,
            };
            let url = format!("/demo/{i}");
            let chapters: Vec<BackupChapter> = (0..total)
                .map(|c| BackupChapter {
                    url: Some(format!("{url}/{}", c + 1)),
                    name: Some(format!("Chapter {}", c + 1)),
                    read: c < read_upto,
                    chapter_number: (c + 1) as f32,
                    source_order: (total - 1 - c) as i64,
                    date_upload: now - (total - c) as i64 * 7 * day,
                    date_fetch: now,
                    ..Default::default()
                })
                .collect();
            let history = if read_upto > 0 {
                vec![BackupHistory {
                    url: Some(format!("{url}/{read_upto}")),
                    last_read: Some(now - i as i64 * day / 3),
                    read_duration: 600_000 * read_upto as i64,
                }]
            } else {
                Vec::new()
            };
            BackupManga {
                source: Some(MANGADEX_EN),
                url: Some(url),
                title: (*title).to_owned(),
                author: Some("Demo Author".into()),
                description: Some("A made-up series for Inkreel's demo backup.".into()),
                genre: vec!["Fantasy".into(), "Adventure".into()],
                status: 1,
                thumbnail_url: Some(format!("{base}/{i}.jpg")),
                date_added: now - (40 - i as i64) * day,
                chapters,
                categories: vec![(i % 2) as i64],
                favorite: Some(true),
                history,
                initialized: true,
                ..Default::default()
            }
        })
        .collect();
    let backup = Backup {
        manga,
        categories: vec![
            BackupCategory { name: Some("Reading".into()), order: 0, ..Default::default() },
            BackupCategory { name: Some("Favourites".into()), order: 1, ..Default::default() },
        ],
        sources: vec![BackupSource { name: "MangaDex".into(), source_id: Some(MANGADEX_EN) }],
        source_preferences: phone_source_settings(),
        // A saved search as Komikku writes it, whose one filter no Source has: running it shows
        // the "no longer exists" note.
        saved_searches: vec![BackupSavedSearch {
            name: "Demo moon".into(),
            query: "moon".into(),
            filter_list: r#"[{"_type":"CHECKBOX","name":"Gone filter","state":"true","_cmaps":{"name":"java.lang.String","state":"java.lang.Boolean"}}]"#.into(),
            source: MANGADEX_EN,
        }],
        feeds: vec![tachibk::BackupFeed { source: MANGADEX_EN, global: Some(true), saved_search: None }],
        ..Default::default()
    };
    std::fs::write(&out, backup.encode_gzip().expect("encode")).expect("write");
    println!("wrote {out}");
}

/// Source settings as a phone would have them: MangaDex (English) set to Korean originals only,
/// low-quality covers and data saver on (its own keys and value kinds), plus a Source that isn't
/// installed anywhere with one value of each remaining kind.
fn phone_source_settings() -> Vec<Vec<u8>> {
    let pref = |key: &str, value: PrefValue| Preference { key: key.into(), value };
    [
        SourcePreferences {
            source_key: format!("source_{MANGADEX_EN}"),
            prefs: vec![
                pref("originalLanguage_en", PrefValue::StringSet(vec!["ko".into()])),
                pref("thumbnailQuality_en", PrefValue::String(".256.jpg".into())),
                pref("dataSaverV5_en", PrefValue::Bool(true)),
            ],
        },
        SourcePreferences {
            source_key: "source_1234567890123456789".into(),
            prefs: vec![
                pref("pageSize", PrefValue::Int(40)),
                pref("lastChecked", PrefValue::Long(1_764_500_000_000)),
                pref("imageScale", PrefValue::Float(1.5)),
            ],
        },
    ]
    .iter()
    .map(SourcePreferences::encode_raw)
    .collect()
}
