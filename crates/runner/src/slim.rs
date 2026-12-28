//! Inkreel's own small extension engine: a trimmed Java process that loads the same unmodified
//! Mihon extension jars and talks to us over stdin/stdout, one JSON object per line
//! (`engine/src/Engine.java`). It keeps nothing: manga and chapter ids live here, in memory, and
//! are rebuilt from (source, url) on demand, so Rust still owns all the data (ADR 0002).
//! Source settings use the same `settings/source_<id>.xml` files as the old engine.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, Command},
    sync::oneshot,
};

use crate::{
    Error, FilterList, Listing, MangaPage, PrefChange, Result, RunnerChapter, RunnerManga, SourceInfo, SourcePreference,
    api::clean_error,
    source_config::{RawFilter, RawPref, parse_filter, parse_prefs},
};

#[derive(Clone, Debug)]
pub struct SlimConfig {
    pub java: PathBuf,
    /// `inkreel-engine.jar` (built by `engine/build.sh`).
    pub jar: PathBuf,
    /// The open Profile's runner directory: `extensions-slim/*.jar` and `settings/source_<id>.xml`.
    pub root_dir: PathBuf,
    pub heap_mb: u32,
    /// Extra JVM arguments (tests use `-Dinkreel.replay=<file>`).
    pub jvm_args: Vec<String>,
}

impl SlimConfig {
    pub fn new(java: PathBuf, jar: PathBuf, root_dir: PathBuf) -> Self {
        Self { java, jar, root_dir, heap_mb: 192, jvm_args: Vec::new() }
    }
}

#[derive(Default)]
struct Tables {
    manga: Vec<RunnerManga>,
    manga_by_key: HashMap<(i64, String), i64>,
    /// (manga id, url, name)
    chapters: Vec<(i64, String, String)>,
    chapter_by_key: HashMap<(i64, String), i64>,
}

struct Inner {
    stdin: tokio::sync::Mutex<ChildStdin>,
    pending: Mutex<HashMap<u64, oneshot::Sender<std::result::Result<Value, String>>>>,
    next: AtomicU64,
    tables: Mutex<Tables>,
    root_dir: PathBuf,
    repo: Mutex<Vec<crate::repo::RepoExtension>>,
}

#[derive(Clone)]
pub struct SlimClient {
    inner: Arc<Inner>,
}

/// A running small engine. Dropping it kills the process; closing its stdin makes it exit.
pub struct SlimRunner {
    child: Child,
    client: SlimClient,
    /// Milliseconds from spawn until the engine said it was ready.
    pub ready_ms: u64,
}

impl SlimRunner {
    pub async fn start(cfg: &SlimConfig) -> Result<Self> {
        std::fs::create_dir_all(&cfg.root_dir)?;
        let tmp = cfg.root_dir.join("tmp");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp)?;
        let log = std::fs::File::create(cfg.root_dir.join("engine.log"))?;
        let mut cmd = Command::new(&cfg.java);
        cmd.args(["-XX:+UseSerialGC", "-XX:TieredStopAtLevel=1", "-Xss512k"])
            .arg(format!("-Xmx{}m", cfg.heap_mb))
            .arg(format!("-Dsuwayomi.tachidesk.config.server.rootDir={}", cfg.root_dir.display()))
            .arg(format!("-Djava.io.tmpdir={}", tmp.display()))
            .args(&cfg.jvm_args)
            .arg("-cp")
            .arg(&cfg.jar)
            .arg("Engine")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(log)
            .kill_on_drop(true);
        let started = Instant::now();
        let mut child = cmd.spawn().map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound { Error::JavaMissing } else { Error::StartFailed(e.to_string()) }
        })?;
        let stdin = child.stdin.take().expect("piped");
        let mut lines = BufReader::new(child.stdout.take().expect("piped")).lines();
        let first = tokio::time::timeout(Duration::from_secs(60), lines.next_line())
            .await
            .map_err(|_| Error::StartFailed("timed out waiting for it to answer".into()))??;
        if !first.as_deref().is_some_and(|l| l.contains("\"ready\"")) {
            return Err(Error::StartFailed(format!("see {}", cfg.root_dir.join("engine.log").display())));
        }
        let ready_ms = started.elapsed().as_millis() as u64;
        let inner = Arc::new(Inner {
            stdin: tokio::sync::Mutex::new(stdin),
            pending: Mutex::default(),
            next: AtomicU64::new(1),
            tables: Mutex::default(),
            root_dir: cfg.root_dir.clone(),
            repo: Mutex::default(),
        });
        let reader = inner.clone();
        tokio::spawn(async move {
            while let Ok(Some(line)) = lines.next_line().await {
                let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                let Some(id) = v["id"].as_u64() else { continue };
                let Some(tx) = reader.pending.lock().unwrap().remove(&id) else { continue };
                let _ = tx.send(match v.get("err").and_then(Value::as_str) {
                    Some(e) => Err(e.to_owned()),
                    None => Ok(v["ok"].clone()),
                });
            }
            // The engine is gone: fail whatever was waiting.
            reader.pending.lock().unwrap().clear();
        });
        let client = SlimClient { inner };
        // Every extension jar this engine installed for the Profile.
        if let Ok(dir) = std::fs::read_dir(ext_dir(&cfg.root_dir)) {
            let mut jars: Vec<PathBuf> =
                dir.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "jar")).collect();
            jars.sort();
            for jar in jars {
                if let Err(e) = client.load_jar(&jar).await {
                    tracing::warn!(jar = %jar.display(), error = %e, "extension did not load");
                }
            }
        }
        Ok(Self { child, client, ready_ms })
    }

    pub fn client(&self) -> &SlimClient {
        &self.client
    }

    pub fn pid(&self) -> Option<u32> {
        self.child.id()
    }

    pub fn is_alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    pub async fn stop(mut self) {
        let _ = self.child.kill().await;
    }
}

impl SlimClient {
    /// One request to the engine.
    pub async fn call(&self, op: &str, mut args: Value) -> Result<Value> {
        let id = self.inner.next.fetch_add(1, Ordering::Relaxed);
        args["id"] = json!(id);
        args["op"] = json!(op);
        let (tx, rx) = oneshot::channel();
        self.inner.pending.lock().unwrap().insert(id, tx);
        let mut line = args.to_string();
        line.push('\n');
        {
            let mut stdin = self.inner.stdin.lock().await;
            stdin.write_all(line.as_bytes()).await?;
            stdin.flush().await?;
        }
        match tokio::time::timeout(Duration::from_secs(120), rx).await {
            Ok(Ok(Ok(v))) => Ok(v),
            Ok(Ok(Err(e))) => Err(Error::Api(clean_error(&e))),
            Ok(Err(_)) => Err(Error::Api("the extension engine stopped".into())),
            Err(_) => {
                self.inner.pending.lock().unwrap().remove(&id);
                Err(Error::Api("the extension engine took too long".into()))
            }
        }
    }

    /// Load an extension jar (as published beside each APK in the repo index); returns its Sources.
    pub async fn load_jar(&self, jar: &Path) -> Result<Vec<SourceInfo>> {
        let v = self.call("load", json!({ "jar": jar })).await?;
        Ok(v.as_array().into_iter().flatten().map(source_info).collect())
    }

    pub async fn sources(&self) -> Result<Vec<SourceInfo>> {
        let v = self.call("sources", json!({})).await?;
        let mut l: Vec<SourceInfo> = v.as_array().into_iter().flatten().map(source_info).collect();
        l.sort_by(|a, b| (&a.name, &a.lang).cmp(&(&b.name, &b.lang)));
        Ok(l)
    }

    fn page(&self, v: Value) -> MangaPage {
        let mangas = v["mangas"].as_array().into_iter().flatten().map(|m| self.remember(m)).collect();
        MangaPage { mangas, has_next_page: v["hasNextPage"].as_bool().unwrap_or(false) }
    }

    /// Give a manga from the engine its in-memory id, keeping what was already known about it.
    fn remember(&self, m: &Value) -> RunnerManga {
        let s = |k: &str| m[k].as_str().map(str::to_owned);
        let source_id: i64 = m["sourceId"].as_str().and_then(|x| x.parse().ok()).unwrap_or(0);
        let url = s("url").unwrap_or_default();
        let mut t = self.inner.tables.lock().unwrap();
        let key = (source_id, url.clone());
        let id = match t.manga_by_key.get(&key) {
            Some(id) => *id,
            None => {
                let id = t.manga.len() as i64 + 1;
                t.manga.push(RunnerManga {
                    id,
                    source_id,
                    url,
                    title: String::new(),
                    artist: None,
                    author: None,
                    description: None,
                    genre: Vec::new(),
                    status: 0,
                    thumbnail_url: None,
                    real_url: None,
                });
                t.manga_by_key.insert(key, id);
                id
            }
        };
        let e = &mut t.manga[id as usize - 1];
        if let Some(title) = s("title").filter(|x| !x.is_empty()) {
            e.title = title;
        }
        // Like the old engine: a listing never wipes details already fetched.
        let detailed = m["initialized"].as_bool().unwrap_or(false) || m["realUrl"].is_string();
        macro_rules! keep {
            ($f:ident, $k:literal) => {
                if detailed || s($k).is_some() {
                    e.$f = s($k).or(e.$f.take());
                }
            };
        }
        keep!(artist, "artist");
        keep!(author, "author");
        keep!(description, "description");
        keep!(thumbnail_url, "thumbnailUrl");
        keep!(real_url, "realUrl");
        let genre: Vec<String> =
            m["genre"].as_array().into_iter().flatten().filter_map(|g| g.as_str().map(str::to_owned)).collect();
        if detailed || !genre.is_empty() {
            e.genre = genre;
        }
        if detailed || m["status"].as_i64().unwrap_or(0) != 0 {
            e.status = m["status"].as_i64().unwrap_or(0) as i32;
        }
        e.clone()
    }

    fn manga(&self, id: i64) -> Result<RunnerManga> {
        let t = self.inner.tables.lock().unwrap();
        usize::try_from(id - 1).ok().and_then(|i| t.manga.get(i)).cloned().ok_or_else(|| Error::Api("manga not found".into()))
    }

    pub async fn browse(&self, source: i64, listing: Listing, page: u32, query: Option<&str>) -> Result<MangaPage> {
        let kind = match listing {
            Listing::Popular => "POPULAR",
            Listing::Latest => "LATEST",
            Listing::Search => "SEARCH",
        };
        let v = self
            .call("browse", json!({ "source": source.to_string(), "type": kind, "page": page, "query": query }))
            .await?;
        Ok(self.page(v))
    }

    pub async fn source_filters(&self, source: i64) -> Result<FilterList> {
        let v = self.call("filters", json!({ "source": source.to_string() })).await?;
        let raw: Vec<RawFilter> =
            serde_json::from_value(v).map_err(|e| Error::Api(format!("unexpected engine reply: {e}")))?;
        Ok(FilterList::new(raw.into_iter().map(parse_filter).collect()))
    }

    pub async fn search_filtered(&self, source: i64, page: u32, query: &str, filters: &FilterList) -> Result<MangaPage> {
        let v = self
            .call(
                "browse",
                json!({ "source": source.to_string(), "type": "SEARCH", "page": page, "query": query, "filters": filters.changes() }),
            )
            .await?;
        Ok(self.page(v))
    }

    pub async fn resolve_manga(&self, source: i64, url: &str, title: &str) -> Result<RunnerManga> {
        Ok(self.remember(&json!({ "sourceId": source.to_string(), "url": url, "title": title })))
    }

    pub async fn fetch_manga(&self, id: i64, details: bool, chapters: bool) -> Result<(RunnerManga, Vec<RunnerChapter>)> {
        let mut m = self.manga(id)?;
        let arg = json!({ "url": m.url, "title": m.title, "thumbnailUrl": m.thumbnail_url });
        if details {
            let v = self.call("details", json!({ "source": m.source_id.to_string(), "manga": arg })).await?;
            m = self.remember(&v);
        }
        let mut out = Vec::new();
        if chapters {
            let v = match self.call("chapters", json!({ "source": m.source_id.to_string(), "manga": arg })).await {
                Err(Error::Api(msg)) if msg.contains("No chapters found") => json!([]),
                other => other?,
            };
            let mut t = self.inner.tables.lock().unwrap();
            for (i, c) in v.as_array().into_iter().flatten().enumerate() {
                let url = c["url"].as_str().unwrap_or_default().to_owned();
                let name = c["name"].as_str().unwrap_or_default().to_owned();
                let key = (id, url.clone());
                let cid = match t.chapter_by_key.get(&key) {
                    Some(cid) => *cid,
                    None => {
                        let cid = t.chapters.len() as i64 + 1;
                        t.chapters.push((id, url.clone(), name.clone()));
                        t.chapter_by_key.insert(key, cid);
                        cid
                    }
                };
                out.push(RunnerChapter {
                    id: cid,
                    url,
                    name,
                    scanlator: c["scanlator"].as_str().map(str::to_owned),
                    upload_date: c["uploadDate"].as_i64().unwrap_or(0),
                    chapter_number: c["chapterNumber"].as_f64().unwrap_or(-1.0),
                    // Sources list newest first, which is Mihon's order: 0 = newest.
                    source_order: i as i64,
                });
            }
        }
        Ok((m, out))
    }

    pub async fn manga_web_url(&self, id: i64) -> Result<Option<String>> {
        let url = match self.manga(id)?.real_url {
            Some(u) => Some(u),
            None => self.fetch_manga(id, true, false).await?.0.real_url,
        };
        Ok(url.filter(|u| u.starts_with("https://") || u.starts_with("http://")))
    }

    /// Page "paths" are small JSON notes for [`SlimClient::get_bytes`]; nothing is fetched yet.
    pub async fn chapter_pages(&self, chapter_id: i64) -> Result<Vec<String>> {
        let (source, url, name) = {
            let t = self.inner.tables.lock().unwrap();
            let c = usize::try_from(chapter_id - 1)
                .ok()
                .and_then(|i| t.chapters.get(i))
                .ok_or_else(|| Error::Api("chapter not found".into()))?;
            (t.manga[c.0 as usize - 1].source_id, c.1.clone(), c.2.clone())
        };
        let v = self.call("pages", json!({ "source": source.to_string(), "chapter": { "url": url, "name": name } })).await?;
        Ok(v.as_array()
            .into_iter()
            .flatten()
            .map(|p| format!("slim:{}", json!({ "op": "image", "source": source.to_string(), "page": p })))
            .collect())
    }

    pub async fn get_bytes(&self, path: &str) -> Result<Vec<u8>> {
        let Some(note) = path.strip_prefix("slim:") else {
            return Err(Error::Api("not a page of this engine".into()));
        };
        let args: Value = serde_json::from_str(note).map_err(|e| Error::Api(e.to_string()))?;
        let op = args["op"].as_str().unwrap_or("image").to_owned();
        let v = self.call(&op, args).await?;
        let file = v["file"].as_str().ok_or_else(|| Error::Api("unexpected engine reply".into()))?;
        let bytes = tokio::fs::read(file).await?;
        let _ = tokio::fs::remove_file(file).await;
        Ok(bytes)
    }

    pub async fn thumbnail(&self, manga_id: i64) -> Result<Vec<u8>> {
        let m = self.manga(manga_id)?;
        let url = m.thumbnail_url.ok_or_else(|| Error::Api("this manga has no cover".into()))?;
        self.get_bytes(&format!("slim:{}", json!({ "op": "fetch", "source": m.source_id.to_string(), "url": url }))).await
    }

    pub async fn source_preferences(&self, source: i64) -> Result<Vec<SourcePreference>> {
        let v = self.call("prefs", json!({ "source": source.to_string() })).await?;
        prefs(v)
    }

    pub async fn set_source_preference(&self, source: i64, position: usize, change: &PrefChange) -> Result<Vec<SourcePreference>> {
        let value = match change {
            PrefChange::Switch(b) | PrefChange::CheckBox(b) => json!(b),
            PrefChange::Text(s) | PrefChange::List(s) => json!(s),
            PrefChange::MultiSelect(v) => json!(v),
        };
        let v = self.call("setPref", json!({ "source": source.to_string(), "position": position, "value": value })).await?;
        prefs(v)
    }
}

fn prefs(v: Value) -> Result<Vec<SourcePreference>> {
    let raw: Vec<RawPref> = serde_json::from_value(v).map_err(|e| Error::Api(format!("unexpected engine reply: {e}")))?;
    Ok(parse_prefs(raw))
}

fn source_info(v: &Value) -> SourceInfo {
    let name = v["name"].as_str().unwrap_or_default().to_owned();
    let lang = v["lang"].as_str().unwrap_or_default().to_owned();
    let pkg = v["jar"].as_str().and_then(|j| Path::new(j).file_stem()).map(|s| s.to_string_lossy().into_owned());
    SourceInfo {
        id: v["id"].as_str().and_then(|x| x.parse().ok()).unwrap_or(0),
        display_name: format!("{name} ({})", lang.to_uppercase()),
        name,
        lang,
        icon_url: String::new(),
        supports_latest: v["supportsLatest"].as_bool().unwrap_or(false),
        // The jar does not say; the repo index does (`RepoExtension`).
        content_warning: String::new(),
        is_configurable: v["isConfigurable"].as_bool().unwrap_or(false),
        pkg_name: pkg.unwrap_or_default(),
    }
}


// ---- Extensions: straight from the Repo index's ready-made jars, no conversion ------------------

/// This engine's own Extensions folder. Suwayomi's `extensions/` holds jars it converted and
/// records in its database; sharing it would let an Uninstall here break the default engine.
fn ext_dir(root: &Path) -> PathBuf {
    root.join("extensions-slim")
}

/// A package name from a Repo index, safe to use as a file name (no folders, no `..`).
fn check_pkg(pkg: &str) -> Result<()> {
    let ok = !pkg.is_empty()
        && !pkg.contains("..")
        && pkg.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_');
    if ok { Ok(()) } else { Err(Error::Api(format!("not a valid Extension name: {pkg}"))) }
}

impl SlimClient {
    fn ext_dir(&self) -> PathBuf {
        ext_dir(&self.inner.root_dir)
    }

    fn repos(&self) -> Vec<String> {
        std::fs::read_to_string(self.inner.root_dir.join("repos.txt"))
            .map(|s| s.lines().map(str::to_owned).filter(|l| !l.is_empty()).collect())
            .unwrap_or_default()
    }

    pub async fn add_repo(&self, index_url: &str) -> Result<()> {
        let mut repos = self.repos();
        if !repos.iter().any(|r| r == index_url) {
            repos.push(index_url.to_owned());
            std::fs::write(self.inner.root_dir.join("repos.txt"), repos.join("\n"))?;
        }
        Ok(())
    }

    /// Read every Repo's index again and return every known Extension.
    pub async fn refresh_extensions(&self) -> Result<Vec<crate::Extension>> {
        let (mut all, mut failed) = (Vec::new(), None);
        for url in self.repos() {
            // The jars are only listed in the protobuf index.
            let url = url.replace("index.min.json", "index.pb");
            // One Repo that can't be read doesn't hide the others.
            match crate::repo::repo_extensions(&url).await {
                Ok(list) => all.extend(list),
                Err(e) => {
                    tracing::warn!(%url, error = %e, "couldn't read a Repo index");
                    failed.get_or_insert(e);
                }
            }
        }
        if let (true, Some(e)) = (all.is_empty(), failed) {
            return Err(e);
        }
        *self.inner.repo.lock().unwrap() = all;
        self.extensions().await
    }

    fn installed_version(&self, pkg: &str) -> Option<String> {
        if check_pkg(pkg).is_err() || !self.ext_dir().join(format!("{pkg}.jar")).is_file() {
            return None;
        }
        Some(std::fs::read_to_string(self.ext_dir().join(format!("{pkg}.version"))).unwrap_or_default().trim().to_owned())
    }

    pub async fn extensions(&self) -> Result<Vec<crate::Extension>> {
        let repo = self.inner.repo.lock().unwrap().clone();
        let mut out: Vec<crate::Extension> = repo
            .iter()
            .map(|e| {
                let installed = self.installed_version(&e.pkg);
                crate::Extension {
                    pkg_name: e.pkg.clone(),
                    name: e.name.clone(),
                    lang: e.lang.clone(),
                    version_name: installed.clone().filter(|v| !v.is_empty()).unwrap_or_else(|| e.version.clone()),
                    icon_url: e.icon_url.clone(),
                    is_installed: installed.is_some(),
                    has_update: installed.as_ref().is_some_and(|v| !v.is_empty() && *v != e.version),
                    is_obsolete: false,
                    is_nsfw: e.nsfw,
                }
            })
            .collect();
        // Installed ones no Repo lists any more (or jars put there by hand).
        if let Ok(dir) = std::fs::read_dir(self.ext_dir()) {
            for p in dir.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "jar")) {
                let pkg = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                if !out.iter().any(|e| e.pkg_name == pkg) {
                    out.push(crate::Extension {
                        name: pkg.rsplit('.').next().unwrap_or(&pkg).to_owned(),
                        version_name: self.installed_version(&pkg).unwrap_or_default(),
                        pkg_name: pkg,
                        lang: String::new(),
                        icon_url: String::new(),
                        is_installed: true,
                        has_update: false,
                        is_obsolete: !repo.is_empty(),
                        is_nsfw: false,
                    });
                }
            }
        }
        Ok(out)
    }

    pub async fn install_extension(&self, pkg: &str) -> Result<()> {
        check_pkg(pkg)?;
        let find = || self.inner.repo.lock().unwrap().iter().find(|e| e.pkg == pkg).cloned();
        // The Repo list lives in memory: after a restart it is read again on first need.
        let e = match find() {
            Some(e) => Some(e),
            None => {
                self.refresh_extensions().await?;
                find()
            }
        };
        let e = e.ok_or_else(|| Error::Api("this Extension is not in any Repo".into()))?;
        if e.jar_url.is_empty() {
            return Err(Error::Api("this Repo does not publish a ready-made jar for this Extension".into()));
        }
        if !e.jar_url.starts_with("https://") {
            return Err(Error::Api("this Repo offers the Extension over an insecure connection".into()));
        }
        let http = reqwest::Client::builder().user_agent("Inkreel").timeout(Duration::from_secs(120)).build()?;
        let resp = http.get(&e.jar_url).send().await?;
        if !resp.status().is_success() {
            return Err(Error::Api(format!("the Repo returned an error ({})", resp.status())));
        }
        let bytes = resp.bytes().await?;
        if !bytes.starts_with(b"PK") {
            return Err(Error::Api("the download is not an Extension".into()));
        }
        std::fs::create_dir_all(self.ext_dir())?;
        let jar = self.ext_dir().join(format!("{pkg}.jar"));
        let _ = self.call("unload", json!({ "jar": jar })).await;
        let part = self.ext_dir().join(format!("{pkg}.part"));
        std::fs::write(&part, &bytes)?;
        std::fs::rename(&part, &jar)?;
        std::fs::write(self.ext_dir().join(format!("{pkg}.version")), &e.version)?;
        self.load_jar(&jar).await?;
        Ok(())
    }

    pub async fn uninstall_extension(&self, pkg: &str) -> Result<()> {
        check_pkg(pkg)?;
        let jar = self.ext_dir().join(format!("{pkg}.jar"));
        self.call("unload", json!({ "jar": jar })).await?;
        let _ = std::fs::remove_file(&jar);
        let _ = std::fs::remove_file(self.ext_dir().join(format!("{pkg}.version")));
        Ok(())
    }

    pub async fn update_extensions(&self, pkgs: &[String]) -> Result<()> {
        for pkg in pkgs {
            self.install_extension(pkg).await?;
        }
        Ok(())
    }

    /// The old engine needs manga "introduced" before it knows them; here every manga is known by
    /// (source, url) alone.
    pub async fn find_manga(&self, source: i64, url: &str) -> Result<Option<RunnerManga>> {
        let t = self.inner.tables.lock().unwrap();
        Ok(t.manga_by_key.get(&(source, url.to_owned())).map(|id| t.manga[*id as usize - 1].clone()))
    }

    pub async fn introduce(&self, manga: &[(i64, String, String)]) -> Result<()> {
        for (source, url, title) in manga {
            self.remember(&json!({ "sourceId": source.to_string(), "url": url, "title": title }));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Repo index names the files written and deleted: nothing outside this engine's folder.
    #[test]
    fn only_plain_package_names_become_file_names() {
        assert!(check_pkg("eu.kanade.tachiyomi.extension.all.mangadex").is_ok());
        for bad in ["", "../x", "a/b", "/etc/x", "a\\b", "..", "a..b", "x y"] {
            assert!(check_pkg(bad).is_err(), "{bad:?} should be refused");
        }
        assert_eq!(ext_dir(Path::new("/r")), Path::new("/r/extensions-slim"));
    }
}
