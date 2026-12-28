//! Read an Extension Repo's index directly, to learn which Source ids each Extension provides
//! (the runner only knows that for installed Extensions). Supports the protobuf `index.pb`
//! (current Keiyoushi) and the older `index.min.json`.

use std::io::Read;

use prost::Message;
use serde::Deserialize;

use crate::{Error, Result};

#[derive(Clone, Debug, Default)]
pub struct RepoExtension {
    pub pkg: String,
    pub name: String,
    pub source_ids: Vec<i64>,
    /// Latest version in the Repo.
    pub version: String,
    /// From the file name (`tachiyomi-<lang>.<name>-v…`).
    pub lang: String,
    pub icon_url: String,
    /// The ready-made JVM jar beside the APK (empty in older indexes).
    pub jar_url: String,
    pub nsfw: bool,
}

#[derive(Clone, PartialEq, Message)]
struct PbIndex {
    #[prost(message, optional, tag = "101")]
    list: Option<PbList>,
}

#[derive(Clone, PartialEq, Message)]
struct PbList {
    #[prost(message, repeated, tag = "1")]
    extensions: Vec<PbExtension>,
}

#[derive(Clone, PartialEq, Message)]
struct PbExtension {
    #[prost(string, tag = "1")]
    name: String,
    #[prost(string, tag = "2")]
    pkg: String,
    #[prost(message, optional, tag = "3")]
    files: Option<PbFiles>,
    #[prost(string, tag = "6")]
    version: String,
    #[prost(uint32, tag = "7")]
    content: u32,
    #[prost(message, repeated, tag = "8")]
    sources: Vec<PbSource>,
}

#[derive(Clone, PartialEq, Message)]
struct PbFiles {
    #[prost(string, tag = "1")]
    apk: String,
    #[prost(string, tag = "2")]
    icon: String,
    #[prost(string, tag = "501")]
    jar: String,
}

fn lang_of(apk: &str) -> String {
    apk.rsplit('/').next().and_then(|f| f.strip_prefix("tachiyomi-")).and_then(|f| f.split('.').next()).unwrap_or_default().to_owned()
}

#[derive(Clone, PartialEq, Message)]
struct PbSource {
    #[prost(uint64, tag = "1")]
    id: u64,
}

#[derive(Deserialize)]
struct JsonExtension {
    name: String,
    pkg: String,
    #[serde(default)]
    sources: Vec<JsonSource>,
}

#[derive(Deserialize)]
struct JsonSource {
    id: serde_json::Value,
}

pub async fn repo_extensions(index_url: &str) -> Result<Vec<RepoExtension>> {
    let http = reqwest::Client::builder()
        .user_agent("Inkreel")
        .timeout(std::time::Duration::from_secs(30))
        .connect_timeout(std::time::Duration::from_secs(10))
        .build()?;
    let resp = http.get(index_url).send().await?;
    if !resp.status().is_success() {
        return Err(Error::Api(format!("the Repo returned an error ({})", resp.status())));
    }
    let bytes = resp.bytes().await?;
    parse(&bytes)
}

fn parse(bytes: &[u8]) -> Result<Vec<RepoExtension>> {
    let mut data = bytes.to_vec();
    if data.starts_with(&[0x1f, 0x8b]) {
        let mut out = Vec::new();
        flate2::read::GzDecoder::new(bytes).read_to_end(&mut out)?;
        data = out;
    }
    let trimmed = data.iter().position(|b| !b.is_ascii_whitespace()).map(|i| data[i]);
    if trimmed == Some(b'[') {
        let list: Vec<JsonExtension> = serde_json::from_slice(&data).map_err(|e| Error::Api(e.to_string()))?;
        return Ok(list
            .into_iter()
            .map(|e| RepoExtension {
                pkg: e.pkg,
                name: e.name.trim_start_matches("Tachiyomi: ").to_owned(),
                source_ids: e
                    .sources
                    .iter()
                    .filter_map(|s| match &s.id {
                        serde_json::Value::String(s) => s.parse().ok(),
                        serde_json::Value::Number(n) => n.as_i64(),
                        _ => None,
                    })
                    .collect(),
                version: String::new(),
                lang: String::new(),
                icon_url: String::new(),
                jar_url: String::new(),
                nsfw: false,
            })
            .collect());
    }
    let index = PbIndex::decode(data.as_slice()).map_err(|e| Error::Api(format!("couldn't read the Repo index: {e}")))?;
    Ok(index
        .list
        .map(|l| l.extensions)
        .unwrap_or_default()
        .into_iter()
        .map(|e| {
            let f = e.files.unwrap_or_default();
            RepoExtension {
                pkg: e.pkg,
                name: e.name,
                source_ids: e.sources.iter().map(|s| s.id as i64).collect(),
                version: e.version,
                lang: lang_of(&f.apk),
                icon_url: f.icon,
                jar_url: f.jar,
                nsfw: e.content >= 2,
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_index() {
        let j = br#"[{"name":"Tachiyomi: MangaDex","pkg":"a.b.mangadex","sources":[{"id":"2499283573021220255"}]}]"#;
        let e = parse(j).unwrap();
        assert_eq!(e[0].name, "MangaDex");
        assert_eq!(e[0].source_ids, [2499283573021220255]);
    }

    #[test]
    fn real_pb_index() {
        let Ok(path) = std::env::var("INKREEL_TEST_REPO_PB") else { return };
        let e = parse(&std::fs::read(path).unwrap()).unwrap();
        let dex = e.iter().find(|x| x.name == "MangaDex").unwrap();
        assert!(dex.source_ids.contains(&2499283573021220255));
        assert!(e.len() > 1000);
    }
}
