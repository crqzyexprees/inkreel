//! Writing a phone Backup's Source settings into a Profile's runner directory.
//!
//! Suwayomi's `JavaSharedPreferences` (AndroidCompat) keeps each SharedPreferences name in
//! `<rootDir>/settings/<name>.xml`, a `java.util.Properties` file written with `storeToXML` and
//! read with `loadFromXML`; Sources use the name `source_<id>`, the same `sourceKey` Mihon puts in
//! its Backup. Values go through multiplatform-settings' `PropertiesSettings`, so every value is
//! text: ints and longs as decimal, floats as Java's `Float.toString`, booleans as `true`/`false`
//! (read back with `parseInt` / `parseLong` / `parseFloat` / `parseBoolean`). A string set is
//! written by kotlinx-serialization's settings encoder as `<key>.size` plus `<key>.0`, `<key>.1`, ….
//!
//! The runner reads a file once, when a Source first asks for its preferences, and rewrites the
//! whole file on every change, so this must only run while the Profile's runner is stopped.

use std::{
    collections::HashSet,
    io::Write,
    path::{Path, PathBuf},
};

use tachibk::{PrefValue, Preference, SourcePreferences};

/// Write the phone's settings for every Source in `prefs` (installed or not), merged over any
/// settings file already there. Returns how many Sources got settings.
pub fn write_phone_source_settings(runner_dir: &Path, prefs: &[SourcePreferences]) -> std::io::Result<usize> {
    let dir = runner_dir.join("settings");
    std::fs::create_dir_all(&dir)?;
    let mut written = 0;
    for sp in prefs {
        let Some(id) = sp.source_id() else { continue };
        if sp.prefs.is_empty() {
            continue;
        }
        let path = source_settings_file(runner_dir, id);
        let mut entries = match std::fs::read_to_string(&path) {
            Ok(xml) => parse_properties_xml(&xml).map_err(|e| {
                std::io::Error::new(std::io::ErrorKind::InvalidData, format!("{}: {e}", path.display()))
            })?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        for p in &sp.prefs {
            set_pref(&mut entries, &p.key, &p.value);
        }
        write_atomically(&path, properties_xml(&entries).as_bytes())?;
        written += 1;
    }
    Ok(written)
}

/// Settings in `known` that have another value in the runner's files now, with that value.
///
/// The files hold only text, so a setting's type comes from `known`. One that isn't in the file
/// was never set here; one whose text doesn't fit its type is left alone. The runner may be
/// running: a file caught half-written doesn't parse, and is skipped.
pub fn changed_source_settings(runner_dir: &Path, known: &[SourcePreferences]) -> Vec<SourcePreferences> {
    known
        .iter()
        .filter_map(|sp| {
            let entries = read_entries(runner_dir, sp.source_id()?);
            let prefs: Vec<Preference> = sp
                .prefs
                .iter()
                .filter_map(|p| {
                    let value = get_pref(&entries, &p.key, &p.value)?;
                    (value != p.value).then(|| Preference { key: p.key.clone(), value })
                })
                .collect();
            (!prefs.is_empty()).then(|| SourcePreferences { source_key: sp.source_key.clone(), prefs })
        })
        .collect()
}

/// The settings that were set for a Source here, by key (its defaults aren't in the file).
pub fn saved_setting_keys(runner_dir: &Path, source_id: i64) -> HashSet<String> {
    let mut keys = HashSet::new();
    for (k, _) in read_entries(runner_dir, source_id) {
        // A string set is saved as `<key>.size`, `<key>.0`, ….
        if let Some(set) = k.strip_suffix(".size") {
            keys.insert(set.to_owned());
        }
        keys.insert(k);
    }
    keys
}

/// A Source's saved settings; none if there's no file, or it can't be read.
fn read_entries(runner_dir: &Path, source_id: i64) -> Vec<(String, String)> {
    let path = source_settings_file(runner_dir, source_id);
    let Ok(xml) = std::fs::read_to_string(&path) else { return Vec::new() };
    parse_properties_xml(&xml).unwrap_or_else(|e| {
        tracing::warn!("couldn't read {}: {e}", path.display());
        Vec::new()
    })
}

/// A setting's value as the same type as `like`, if it's there and fits.
fn get_pref(entries: &[(String, String)], key: &str, like: &PrefValue) -> Option<PrefValue> {
    let get = |k: &str| entries.iter().find(|(x, _)| x == k).map(|(_, v)| v.as_str());
    Some(match like {
        PrefValue::Int(_) => PrefValue::Int(get(key)?.parse().ok()?),
        PrefValue::Long(_) => PrefValue::Long(get(key)?.parse().ok()?),
        PrefValue::Float(_) => PrefValue::Float(get(key)?.parse().ok()?),
        PrefValue::Bool(_) => PrefValue::Bool(get(key)?.parse().ok()?),
        PrefValue::String(_) => PrefValue::String(get(key)?.to_owned()),
        PrefValue::StringSet(_) => {
            let n: usize = get(&format!("{key}.size"))?.parse().ok()?;
            PrefValue::StringSet((0..n).map(|i| get(&format!("{key}.{i}")).map(str::to_owned)).collect::<Option<_>>()?)
        }
    })
}

/// Where the runner keeps a Source's settings.
pub fn source_settings_file(runner_dir: &Path, source_id: i64) -> PathBuf {
    runner_dir.join("settings").join(format!("source_{source_id}.xml"))
}

/// Set one preference the way the runner would store it, replacing any older form of it.
fn set_pref(entries: &mut Vec<(String, String)>, key: &str, value: &PrefValue) {
    let element = |k: &str| {
        k.strip_prefix(key)
            .and_then(|rest| rest.strip_prefix('.'))
            .is_some_and(|rest| rest == "size" || (!rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit())))
    };
    entries.retain(|(k, _)| k != key && !element(k));
    let mut put = |k: String, v: String| entries.push((k, v));
    match value {
        PrefValue::Int(v) => put(key.into(), v.to_string()),
        PrefValue::Long(v) => put(key.into(), v.to_string()),
        PrefValue::Float(v) => put(key.into(), java_float(*v)),
        PrefValue::Bool(v) => put(key.into(), v.to_string()),
        PrefValue::String(v) => put(key.into(), v.clone()),
        PrefValue::StringSet(items) => {
            put(format!("{key}.size"), items.len().to_string());
            for (i, item) in items.iter().enumerate() {
                put(format!("{key}.{i}"), item.clone());
            }
        }
    }
}

/// A float as Java's `Float.toString` writes it, for `Float.parseFloat`: Rust's shortest
/// round-trip digits, with Java's `.0`, `NaN` and `Infinity`.
fn java_float(v: f32) -> String {
    if v.is_nan() {
        "NaN".into()
    } else if v.is_infinite() {
        if v > 0.0 { "Infinity".into() } else { "-Infinity".into() }
    } else {
        let s = v.to_string();
        if s.contains('.') { s } else { format!("{s}.0") }
    }
}

/// `java.util.Properties.storeToXML` output (without its optional comment).
fn properties_xml(entries: &[(String, String)]) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE properties SYSTEM \"http://java.sun.com/dtd/properties.dtd\">\n\
         <properties>\n",
    );
    for (k, v) in entries {
        out.push_str(&format!("<entry key=\"{}\">{}</entry>\n", escape(k), escape(v)));
    }
    out.push_str("</properties>\n");
    out
}

/// Escape for XML 1.0 text and attributes. Control characters XML 1.0 can't hold at all are
/// dropped (one would make `loadFromXML` reject the whole file); `\r` is kept as a reference so
/// line-ending normalisation doesn't eat it.
fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\r' => out.push_str("&#13;"),
            '\t' | '\n' => out.push(c),
            c if (c as u32) < 0x20 || c == '\u{FFFE}' || c == '\u{FFFF}' => {}
            c => out.push(c),
        }
    }
    out
}

/// The entries of a `storeToXML` file, in order.
fn parse_properties_xml(xml: &str) -> Result<Vec<(String, String)>, String> {
    let opts = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let doc = roxmltree::Document::parse_with_options(xml, opts).map_err(|e| e.to_string())?;
    Ok(doc
        .root_element()
        .children()
        .filter(|n| n.has_tag_name("entry"))
        .filter_map(|n| Some((n.attribute("key")?.to_owned(), n.text().unwrap_or("").to_owned())))
        .collect())
}

/// Temp file in the same folder, flushed to disk, then renamed over the target.
fn write_atomically(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("settings.xml");
    let tmp = path.with_file_name(format!(".{name}.inkreel-tmp"));
    let result = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sp(key: &str, prefs: Vec<(&str, PrefValue)>) -> SourcePreferences {
        SourcePreferences {
            source_key: key.into(),
            prefs: prefs.into_iter().map(|(k, value)| Preference { key: k.into(), value }).collect(),
        }
    }

    fn tempdir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("inkreel-phone-settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn writes_each_value_type_as_the_runner_does() {
        let dir = tempdir("types");
        let prefs = sp(
            "source_2499283573021220255",
            vec![
                ("int", PrefValue::Int(-7)),
                ("long", PrefValue::Long(1 << 40)),
                ("float", PrefValue::Float(2.0)),
                ("float2", PrefValue::Float(0.25)),
                ("bool", PrefValue::Bool(true)),
                ("str", PrefValue::String(".256.jpg".into())),
                ("empty", PrefValue::String(String::new())),
                ("odd", PrefValue::String("a<b & \"c\"\r\n\u{1}é".into())),
                ("originalLanguage_en", PrefValue::StringSet(vec!["ko".into(), "ja".into()])),
                ("none", PrefValue::StringSet(vec![])),
            ],
        );
        assert_eq!(write_phone_source_settings(&dir, &[prefs]).unwrap(), 1);
        let xml = std::fs::read_to_string(dir.join("settings/source_2499283573021220255.xml")).unwrap();
        assert_eq!(
            xml,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE properties SYSTEM "http://java.sun.com/dtd/properties.dtd">
<properties>
<entry key="int">-7</entry>
<entry key="long">1099511627776</entry>
<entry key="float">2.0</entry>
<entry key="float2">0.25</entry>
<entry key="bool">true</entry>
<entry key="str">.256.jpg</entry>
<entry key="empty"></entry>
<entry key="odd">a&lt;b &amp; &quot;c&quot;&#13;
é</entry>
<entry key="originalLanguage_en.size">2</entry>
<entry key="originalLanguage_en.0">ko</entry>
<entry key="originalLanguage_en.1">ja</entry>
<entry key="none.size">0</entry>
</properties>
"#
        );
        // Reads back as written (escapes undone), and no temp file is left behind.
        let back = parse_properties_xml(&xml).unwrap();
        assert_eq!(back.iter().find(|(k, _)| k == "odd").unwrap().1, "a<b & \"c\"\r\né");
        assert_eq!(std::fs::read_dir(dir.join("settings")).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn java_floats() {
        assert_eq!(java_float(1.0), "1.0");
        assert_eq!(java_float(-0.5), "-0.5");
        assert_eq!(java_float(0.1), "0.1");
        assert_eq!(java_float(f32::NAN), "NaN");
        assert_eq!(java_float(f32::NEG_INFINITY), "-Infinity");
    }

    #[test]
    fn merges_over_a_file_the_runner_wrote() {
        let dir = tempdir("merge");
        std::fs::create_dir_all(dir.join("settings")).unwrap();
        // As the runner left it after "Filter original languages" was set to Japanese, then cleared.
        let runner_file = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE properties SYSTEM "http://java.sun.com/dtd/properties.dtd">
<properties>
<entry key="originalLanguage_en.size">0</entry>
<entry key="blockedUploader_en"></entry>
<entry key="originalLanguage_en.0">ja</entry>
<entry key="hasSanitizedUuids_en">true</entry>
</properties>
"#;
        std::fs::write(dir.join("settings/source_1.xml"), runner_file).unwrap();
        let prefs = vec![
            sp("source_1", vec![("originalLanguage_en", PrefValue::StringSet(vec!["ko".into()]))]),
            sp("source_2", vec![("dataSaverV5_en", PrefValue::Bool(false))]),
            sp("not-a-source", vec![("x", PrefValue::Int(1))]),
            sp("source_3", vec![]),
        ];
        assert_eq!(write_phone_source_settings(&dir, &prefs).unwrap(), 2);
        let back = parse_properties_xml(&std::fs::read_to_string(dir.join("settings/source_1.xml")).unwrap()).unwrap();
        let pairs: Vec<(&str, &str)> = back.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        assert_eq!(
            pairs,
            vec![
                ("blockedUploader_en", ""),
                ("hasSanitizedUuids_en", "true"),
                ("originalLanguage_en.size", "1"),
                ("originalLanguage_en.0", "ko"),
            ]
        );
        assert!(dir.join("settings/source_2.xml").exists());
        assert!(!dir.join("settings/source_3.xml").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_broken_settings_file_is_left_alone() {
        let dir = tempdir("broken");
        std::fs::create_dir_all(dir.join("settings")).unwrap();
        std::fs::write(dir.join("settings/source_1.xml"), "<properties><entry").unwrap();
        let prefs = [sp("source_1", vec![("k", PrefValue::Int(1))])];
        assert!(write_phone_source_settings(&dir, &prefs).is_err());
        assert_eq!(std::fs::read_to_string(dir.join("settings/source_1.xml")).unwrap(), "<properties><entry");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_back_what_changed_in_the_type_it_is_known_by() {
        let dir = tempdir("changed");
        let set = |items: &[&str]| PrefValue::StringSet(items.iter().map(|s| (*s).into()).collect());
        let phone = vec![
            sp(
                "source_1",
                vec![
                    ("lang", set(&["ja"])),
                    ("cleared", set(&["ja"])),
                    ("saver", PrefValue::Bool(false)),
                    ("same", PrefValue::String("x".into())),
                    ("count", PrefValue::Int(1)),
                    ("odd", PrefValue::Int(1)),
                    ("ratio", PrefValue::Float(1.0)),
                    ("not_here", PrefValue::String("phone".into())),
                ],
            ),
            sp("source_2", vec![("k", PrefValue::Bool(true))]),
            sp("source_4", vec![("k", PrefValue::Bool(true))]),
            sp("not-a-source", vec![("k", PrefValue::Bool(true))]),
        ];
        std::fs::create_dir_all(dir.join("settings")).unwrap();
        let entries: Vec<(String, String)> = [
            ("lang.size", "2"), ("lang.0", "ko"), ("lang.1", "zh"), ("cleared.size", "0"), ("cleared.0", "ja"), ("saver", "true"), ("same", "x"),
            ("count", "7"), ("odd", "not a number"), ("ratio", "0.5"), ("unknown", "nobody knows its type"),
        ]
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .to_vec();
        std::fs::write(source_settings_file(&dir, 1), properties_xml(&entries)).unwrap();
        std::fs::write(source_settings_file(&dir, 2), "<properties><entry").unwrap();
        assert_eq!(
            changed_source_settings(&dir, &phone),
            vec![sp(
                "source_1",
                vec![
                    ("lang", set(&["ko", "zh"])),
                    ("cleared", set(&[])),
                    ("saver", PrefValue::Bool(true)),
                    ("count", PrefValue::Int(7)),
                    ("ratio", PrefValue::Float(0.5)),
                ]
            )]
        );
        // The phone's own settings, written and read back, are no change.
        let same = tempdir("changed-same");
        write_phone_source_settings(&same, &phone).unwrap();
        assert!(changed_source_settings(&same, &phone).is_empty());

        let keys = saved_setting_keys(&dir, 1);
        assert!(["lang", "cleared", "saver", "unknown"].iter().all(|k| keys.contains(*k)));
        assert!(!keys.contains("not_here") && saved_setting_keys(&dir, 2).is_empty() && saved_setting_keys(&dir, 9).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&same);
    }
}
