//! Typed client for the runner's GraphQL + REST API (Suwayomi-Server stable).

use std::time::Duration;

use serde::{Deserialize, Deserializer, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::{Error, Result};

#[derive(Clone, Debug)]
pub struct Client {
    http: reqwest::Client,
    base: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunnerManga {
    pub id: i64,
    #[serde(deserialize_with = "long_string")]
    pub source_id: i64,
    pub url: String,
    pub title: String,
    pub artist: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    #[serde(default)]
    pub genre: Vec<String>,
    #[serde(deserialize_with = "manga_status", default)]
    pub status: i32,
    pub thumbnail_url: Option<String>,
    /// The manga's page on the Source's website. The runner only knows it once it has
    /// fetched the details from the Source.
    #[serde(default)]
    pub real_url: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunnerChapter {
    pub id: i64,
    pub url: String,
    pub name: String,
    pub scanlator: Option<String>,
    #[serde(deserialize_with = "long_string")]
    pub upload_date: i64,
    pub chapter_number: f64,
    pub source_order: i64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceInfo {
    #[serde(deserialize_with = "long_string")]
    pub id: i64,
    pub name: String,
    pub lang: String,
    pub display_name: String,
    pub icon_url: String,
    pub supports_latest: bool,
    pub content_warning: String,
    /// Whether the Source has settings (see [`Client::source_preferences`]).
    #[serde(default)]
    pub is_configurable: bool,
    /// The Extension that provides this Source.
    #[serde(default, rename = "extension", deserialize_with = "extension_pkg")]
    pub pkg_name: String,
}

impl SourceInfo {
    pub fn is_nsfw(&self) -> bool {
        self.content_warning == "NSFW"
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Extension {
    pub pkg_name: String,
    pub name: String,
    pub lang: String,
    pub version_name: String,
    pub icon_url: String,
    pub is_installed: bool,
    pub has_update: bool,
    pub is_obsolete: bool,
    #[serde(default)]
    pub is_nsfw: bool,
}

#[derive(Clone, Debug)]
pub struct MangaPage {
    pub mangas: Vec<RunnerManga>,
    pub has_next_page: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listing {
    Popular,
    Latest,
    Search,
}

pub(crate) const MANGA_FIELDS: &str = "id sourceId url title artist author description genre status thumbnailUrl realUrl";
const CHAPTER_FIELDS: &str = "id url name scanlator uploadDate chapterNumber sourceOrder";
const EXTENSION_FIELDS: &str =
    "pkgName name lang versionName iconUrl isInstalled hasUpdate isObsolete isNsfw";

impl Client {
    pub fn new(base: String) -> Result<Self> {
        let http = reqwest::Client::builder()
            .user_agent("inkreel")
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(120))
            .build()?;
        Ok(Self { http, base })
    }

    pub async fn ping(&self) -> bool {
        self.http
            .post(format!("{}/api/graphql", self.base))
            .json(&json!({"query": "{ aboutServer { version } }"}))
            .timeout(Duration::from_secs(2))
            .send()
            .await
            .is_ok_and(|r| r.status().is_success())
    }

    pub(crate) async fn gql<T: DeserializeOwned>(&self, query: &str, variables: Value, path: &[&str]) -> Result<T> {
        let resp: Value = self
            .http
            .post(format!("{}/api/graphql", self.base))
            .json(&json!({ "query": query, "variables": variables }))
            .send()
            .await?
            .json()
            .await?;
        if let Some(errors) = resp.get("errors").and_then(Value::as_array).filter(|e| !e.is_empty()) {
            let msg = errors
                .iter()
                .filter_map(|e| e.get("message").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("; ");
            return Err(Error::Api(clean_error(&msg)));
        }
        let mut v = &resp["data"];
        for p in path {
            v = &v[*p];
        }
        serde_json::from_value(v.clone()).map_err(|e| Error::Api(format!("unexpected runner reply: {e}")))
    }

    // ---- sources --------------------------------------------------------------------------

    pub async fn sources(&self) -> Result<Vec<SourceInfo>> {
        self.gql(
            "{ sources { nodes { id name lang displayName iconUrl supportsLatest contentWarning isConfigurable extension { pkgName } } } }",
            json!({}),
            &["sources", "nodes"],
        )
        .await
    }

    pub async fn browse(&self, source: i64, listing: Listing, page: u32, query: Option<&str>) -> Result<MangaPage> {
        let kind = match listing {
            Listing::Popular => "POPULAR",
            Listing::Latest => "LATEST",
            Listing::Search => "SEARCH",
        };
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct P {
            mangas: Vec<RunnerManga>,
            has_next_page: bool,
        }
        let p: P = self
            .gql(
                &format!(
                    "mutation($s: LongString!, $t: FetchSourceMangaType!, $p: Int!, $q: String) {{
                       fetchSourceManga(input: {{ source: $s, type: $t, page: $p, query: $q }}) {{
                         hasNextPage mangas {{ {MANGA_FIELDS} }} }} }}"
                ),
                json!({ "s": source.to_string(), "t": kind, "p": page, "q": query }),
                &["fetchSourceManga"],
            )
            .await?;
        Ok(MangaPage { mangas: p.mangas, has_next_page: p.has_next_page })
    }

    // ---- manga & chapters -----------------------------------------------------------------

    /// The runner's id for a manga, if the runner already knows it.
    pub async fn find_manga(&self, source: i64, url: &str) -> Result<Option<RunnerManga>> {
        let nodes: Vec<RunnerManga> = self
            .gql(
                &format!(
                    "query($s: LongString!, $u: String!) {{ mangas(condition: {{ sourceId: $s, url: $u }}) {{
                       nodes {{ {MANGA_FIELDS} }} }} }}"
                ),
                json!({ "s": source.to_string(), "u": url }),
                &["mangas", "nodes"],
            )
            .await?;
        Ok(nodes.into_iter().next())
    }

    /// Make the runner aware of manga it hasn't seen (e.g. a Library restored from a phone Backup)
    /// by restoring a minimal Backup into it: just source, url and title — no user data.
    pub async fn introduce(&self, manga: &[(i64, String, String)]) -> Result<()> {
        if manga.is_empty() {
            return Ok(());
        }
        let backup = tachibk::Backup {
            manga: manga
                .iter()
                .map(|(source, url, title)| tachibk::BackupManga {
                    source: Some(*source),
                    url: Some(url.clone()),
                    title: title.clone(),
                    favorite: Some(true),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let bytes = backup.encode_gzip()?;
        let form = reqwest::multipart::Form::new()
            .text(
                "operations",
                json!({
                    "query": "mutation($f: Upload!) { restoreBackup(input: { backup: $f }) { id } }",
                    "variables": { "f": null }
                })
                .to_string(),
            )
            .text("map", r#"{"0":["variables.f"]}"#)
            .part("0", reqwest::multipart::Part::bytes(bytes).file_name("introduce.tachibk"));
        let resp: Value =
            self.http.post(format!("{}/api/graphql", self.base)).multipart(form).send().await?.json().await?;
        let id = resp["data"]["restoreBackup"]["id"]
            .as_str()
            .ok_or_else(|| Error::Api(format!("restore failed: {}", resp["errors"])))?
            .to_owned();
        let poll = async {
            loop {
                tokio::time::sleep(Duration::from_millis(250)).await;
                let state: Value = self
                    .gql("query($id: String!) { restoreStatus(id: $id) { state } }", json!({ "id": id }), &[
                        "restoreStatus",
                    ])
                    .await?;
                match state["state"].as_str() {
                    Some("SUCCESS") | None => return Ok(()),
                    Some("FAILURE") => return Err(Error::Api("the runner could not load these manga".into())),
                    _ => {}
                }
            }
        };
        // A stalled restore inside the runner must not hang the caller forever.
        tokio::time::timeout(INTRODUCE_DEADLINE, poll)
            .await
            .unwrap_or_else(|_| Err(Error::Api("the runner took too long to load these manga".into())))
    }

    /// The runner's manga for (source, url), introducing it first if needed.
    pub async fn resolve_manga(&self, source: i64, url: &str, title: &str) -> Result<RunnerManga> {
        if let Some(m) = self.find_manga(source, url).await? {
            return Ok(m);
        }
        self.introduce(&[(source, url.to_owned(), title.to_owned())]).await?;
        self.find_manga(source, url).await?.ok_or_else(|| Error::Api("manga not found after loading it".into()))
    }

    /// Ask the Source for fresh details and/or the chapter list. With both `false`, returns what
    /// the runner already knows without contacting the Source.
    pub async fn fetch_manga(
        &self,
        id: i64,
        details: bool,
        chapters: bool,
    ) -> Result<(RunnerManga, Vec<RunnerChapter>)> {
        #[derive(Deserialize)]
        struct P {
            manga: RunnerManga,
            chapters: Vec<RunnerChapter>,
        }
        if !details && !chapters {
            return self.stored_manga(id).await;
        }
        let query = format!(
            "mutation($id: Int!, $m: Boolean!, $c: Boolean!) {{
               fetchMangaAndChapters(input: {{ id: $id, fetchManga: $m, fetchChapters: $c }}) {{
                 manga {{ {MANGA_FIELDS} }} chapters {{ {CHAPTER_FIELDS} }} }} }}"
        );
        let result: Result<P> =
            self.gql(&query, json!({ "id": id, "m": details, "c": chapters }), &["fetchMangaAndChapters"]).await;
        let mut p = match result {
            // A Source with nothing (left) to read isn't an error for us: it's an empty list.
            Err(Error::Api(msg)) if chapters && msg.contains("No chapters found") => {
                let manga = if details {
                    let p: P = self
                        .gql(&query, json!({ "id": id, "m": true, "c": false }), &["fetchMangaAndChapters"])
                        .await?;
                    p.manga
                } else {
                    self.stored_manga(id).await?.0
                };
                P { manga, chapters: Vec::new() }
            }
            other => other?,
        };
        let chapters = normalize_order(std::mem::take(&mut p.chapters));
        Ok((p.manga, chapters))
    }

    /// The manga's page on the Source's website (Mihon's "Open in WebView"), fetching the
    /// details from the Source if the runner hasn't yet. `None` when the Source has no web page.
    pub async fn manga_web_url(&self, id: i64) -> Result<Option<String>> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct W {
            real_url: Option<String>,
        }
        let w: W = self.gql("query($id: Int!) { manga(id: $id) { realUrl } }", json!({ "id": id }), &["manga"]).await?;
        let url = match w.real_url {
            Some(u) => Some(u),
            None => self.fetch_manga(id, true, false).await?.0.real_url,
        };
        Ok(url.filter(|u| u.starts_with("https://") || u.starts_with("http://")))
    }

    /// What the runner already knows about a manga, without contacting the Source.
    async fn stored_manga(&self, id: i64) -> Result<(RunnerManga, Vec<RunnerChapter>)> {
        #[derive(Deserialize)]
        struct Nodes {
            nodes: Vec<RunnerChapter>,
        }
        #[derive(Deserialize)]
        struct Stored {
            #[serde(flatten)]
            manga: RunnerManga,
            chapters: Nodes,
        }
        let query = format!("query($id: Int!) {{ manga(id: $id) {{ {MANGA_FIELDS} chapters {{ nodes {{ {CHAPTER_FIELDS} }} }} }} }}");
        let st: Stored = self.gql(&query, json!({ "id": id }), &["manga"]).await?;
        Ok((st.manga, normalize_order(st.chapters.nodes)))
    }

    /// Page image paths for a chapter (relative to the runner; fetch with [`Client::get_bytes`]).
    pub async fn chapter_pages(&self, chapter_id: i64) -> Result<Vec<String>> {
        self.gql(
            "mutation($id: Int!) { fetchChapterPages(input: { chapterId: $id }) { pages } }",
            json!({ "id": chapter_id }),
            &["fetchChapterPages", "pages"],
        )
        .await
    }

    pub async fn thumbnail(&self, manga_id: i64) -> Result<Vec<u8>> {
        self.get_bytes(&format!("/api/v1/manga/{manga_id}/thumbnail")).await
    }

    /// Bytes from the runner (or an absolute URL), retried with backoff when the failure looks
    /// transient (connection trouble, 429/502/503/504), so one hiccup doesn't fail a page.
    pub async fn get_bytes(&self, path: &str) -> Result<Vec<u8>> {
        let url = if path.starts_with("http") { path.to_owned() } else { format!("{}{path}", self.base) };
        let mut attempt = 0;
        loop {
            match self.get_bytes_once(&url).await {
                Ok(bytes) => return Ok(bytes),
                Err((e, transient)) if transient && attempt < GET_RETRIES => {
                    let wait = retry_backoff(attempt);
                    tracing::debug!(%url, attempt, ?wait, error = %e, "retrying");
                    tokio::time::sleep(wait).await;
                    attempt += 1;
                }
                Err((e, _)) => return Err(e),
            }
        }
    }

    /// One try; the flag says whether trying again could help.
    async fn get_bytes_once(&self, url: &str) -> std::result::Result<Vec<u8>, (Error, bool)> {
        let resp = self.http.get(url).send().await.map_err(|e| {
            let transient = e.is_connect() || e.is_request() && !e.is_timeout();
            (Error::from(e), transient)
        })?;
        let status = resp.status();
        if !status.is_success() {
            return Err((
                Error::Api(format!("the Source returned an error ({status})")),
                is_transient_status(status.as_u16()),
            ));
        }
        match resp.bytes().await {
            Ok(b) => Ok(b.to_vec()),
            Err(e) => {
                let transient = e.is_body() && !e.is_timeout();
                Err((Error::from(e), transient))
            }
        }
    }

    // ---- extensions -----------------------------------------------------------------------

    pub async fn add_repo(&self, index_url: &str) -> Result<()> {
        let _: Value = self
            .gql(
                "mutation($u: String!) { addExtensionStore(input: { indexUrl: $u }) { clientMutationId } }",
                json!({ "u": index_url }),
                &["addExtensionStore"],
            )
            .await
            .or_else(|e| match e {
                // Already added is fine.
                Error::Api(m) if m.to_lowercase().contains("already") => Ok(Value::Null),
                e => Err(e),
            })?;
        Ok(())
    }

    /// Refresh the extension lists from all repos and return every known extension.
    pub async fn refresh_extensions(&self) -> Result<Vec<Extension>> {
        self.gql(
            &format!("mutation {{ fetchExtensions(input: {{}}) {{ extensions {{ {EXTENSION_FIELDS} }} }} }}"),
            json!({}),
            &["fetchExtensions", "extensions"],
        )
        .await
    }

    pub async fn extensions(&self) -> Result<Vec<Extension>> {
        self.gql(&format!("{{ extensions {{ nodes {{ {EXTENSION_FIELDS} }} }} }}"), json!({}), &[
            "extensions",
            "nodes",
        ])
        .await
    }

    pub async fn install_extension(&self, pkg: &str) -> Result<()> {
        self.patch_extensions(&[pkg.to_owned()], json!({ "install": true })).await
    }

    pub async fn uninstall_extension(&self, pkg: &str) -> Result<()> {
        self.patch_extensions(&[pkg.to_owned()], json!({ "uninstall": true })).await
    }

    pub async fn update_extensions(&self, pkgs: &[String]) -> Result<()> {
        self.patch_extensions(pkgs, json!({ "update": true })).await
    }

    async fn patch_extensions(&self, ids: &[String], patch: Value) -> Result<()> {
        let _: Value = self
            .gql(
                "mutation($ids: [String!]!, $p: UpdateExtensionPatchInput!) {
                   updateExtensions(input: { ids: $ids, patch: $p }) { clientMutationId } }",
                json!({ "ids": ids, "p": patch }),
                &["updateExtensions"],
            )
            .await?;
        Ok(())
    }
}

/// How long [`Client::introduce`] waits for the runner to finish loading the manga.
const INTRODUCE_DEADLINE: Duration = Duration::from_secs(60);

/// Extra tries for [`Client::get_bytes`] after a transient failure.
const GET_RETRIES: u32 = 2;

/// HTTP statuses worth another try: rate limited, or a gateway / overloaded server.
fn is_transient_status(status: u16) -> bool {
    matches!(status, 429 | 502 | 503 | 504)
}

/// Wait before retry number `attempt` (0-based): 500 ms, 1500 ms, 4500 ms…
fn retry_backoff(attempt: u32) -> Duration {
    Duration::from_millis(500 * 3u64.pow(attempt.min(6)))
}

/// Mihon status codes (SManga): UNKNOWN 0, ONGOING 1, COMPLETED 2, LICENSED 3,
/// PUBLISHING_FINISHED 4, CANCELLED 5, ON_HIATUS 6.
fn manga_status<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<i32, D::Error> {
    let s = Option::<String>::deserialize(d)?.unwrap_or_default();
    Ok(match s.as_str() {
        "ONGOING" => 1,
        "COMPLETED" => 2,
        "LICENSED" => 3,
        "PUBLISHING_FINISHED" => 4,
        "CANCELLED" => 5,
        "ON_HIATUS" => 6,
        _ => 0,
    })
}

fn extension_pkg<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<String, D::Error> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Ext {
        pkg_name: String,
    }
    Ok(Option::<Ext>::deserialize(d)?.map(|e| e.pkg_name).unwrap_or_default())
}

fn long_string<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<i64, D::Error> {
    match Value::deserialize(d)? {
        Value::String(s) => s.parse().map_err(serde::de::Error::custom),
        Value::Number(n) => n.as_i64().ok_or_else(|| serde::de::Error::custom("not an i64")),
        Value::Null => Ok(0),
        other => Err(serde::de::Error::custom(format!("expected a number, got {other}"))),
    }
}

/// Runner errors are often Java exception text; keep the human part.
pub(crate) fn clean_error(msg: &str) -> String {
    let msg = msg.trim();
    let msg = msg.rsplit_once("Exception: ").map(|(_, m)| m).unwrap_or(msg);
    msg.lines().next().unwrap_or_default().chars().take(300).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_runner_manga() {
        let v = json!({"id": 3, "sourceId": "2499283573021220255", "url": "/title/x", "title": "X",
                       "artist": null, "author": "A", "description": null, "genre": ["Action"],
                       "status": "ON_HIATUS", "thumbnailUrl": "https://x/y.jpg"});
        let m: RunnerManga = serde_json::from_value(v).unwrap();
        assert_eq!(m.source_id, 2499283573021220255);
        assert_eq!(m.status, 6);
    }

    #[test]
    fn transient_statuses_and_backoff() {
        assert!(is_transient_status(503) && is_transient_status(429) && is_transient_status(504));
        assert!(!is_transient_status(404) && !is_transient_status(500) && !is_transient_status(200));
        assert_eq!(retry_backoff(0), Duration::from_millis(500));
        assert_eq!(retry_backoff(1), Duration::from_millis(1500));
    }

    /// A tiny HTTP server answering each connection with the next canned status.
    async fn serve(statuses: Vec<u16>) -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = hits.clone();
        tokio::spawn(async move {
            for status in statuses {
                let Ok((mut sock, _)) = listener.accept().await else { return };
                let mut buf = [0u8; 2048];
                let _ = sock.read(&mut buf).await;
                counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let body = if status == 200 { "page" } else { "" };
                let resp = format!(
                    "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });
        (base, hits)
    }

    #[tokio::test]
    async fn get_bytes_retries_transient_errors() {
        let (base, hits) = serve(vec![503, 502, 200]).await;
        let client = Client::new(base).unwrap();
        assert_eq!(client.get_bytes("/p").await.unwrap(), b"page");
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn get_bytes_gives_up_on_permanent_errors() {
        let (base, hits) = serve(vec![404, 200]).await;
        let client = Client::new(base).unwrap();
        assert!(client.get_bytes("/p").await.is_err());
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1, "a 404 is not retried");
    }

    #[test]
    fn cleans_java_errors() {
        assert_eq!(clean_error("java.lang.Exception: HTTP error 404"), "HTTP error 404");
        let trace = "java.io.IOException: Failed\n\tat a.b(C.java:1)\nCaused by: java.net.UnknownHostException: no such host\n\tat d.e(F.java:2)";
        assert_eq!(clean_error(trace), "no such host", "the cause, without the stack trace");
    }
}

/// Suwayomi numbers chapters 1 = oldest … N = newest; Mihon (and our Backups) use 0 = newest.
fn normalize_order(mut chapters: Vec<RunnerChapter>) -> Vec<RunnerChapter> {
    let newest = chapters.iter().map(|c| c.source_order).max().unwrap_or(0);
    for c in &mut chapters {
        c.source_order = newest - c.source_order;
    }
    chapters.sort_by_key(|c| c.source_order);
    chapters
}
