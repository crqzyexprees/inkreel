//! Phone sync through the person's own WebDAV server: Inkreel and Komikku both sync with the
//! same file there (Settings → Sync → Phone → My own server).

use std::time::Duration;

use inkreel_core::ProfileStore;
use inkreel_core::sync::komikku::BridgePreview;
use reqwest::{
    Method, StatusCode,
    blocking::{Client, RequestBuilder, Response},
    header,
};

/// Where the file goes when the folder was never set: Komikku's own default.
pub const DEFAULT_FOLDER: &str = "komikku";

/// Result of syncing with the person's own WebDAV server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PhoneSyncOutcome {
    Done(usize, usize),
    NeedsGo(BridgePreview),
}

/// This Profile has "My own server" on, with an address.
pub fn is_on(store: &ProfileStore) -> bool {
    let set = |k: &str| store.setting(k).ok().flatten().unwrap_or_default();
    set("phone_mode") == "dav" && !set("phone_dav_url").trim().is_empty()
}

/// Syncs with the server when [`is_on`]. Pauses with [`PhoneSyncOutcome::NeedsGo`] on a first
/// sync or when more than 10 items would be removed.
pub fn sync_auto(store: &ProfileStore) -> Option<Result<PhoneSyncOutcome, String>> {
    is_on(store).then(|| sync_with_server_checked(store, inkreel_core::now_millis() as u64, false))
}

/// Syncs with the WebDAV server in this Profile's `phone_dav_*` settings, Komikku's file
/// there being the phone's: changes taken from it, and changes told to it. The outcome is
/// recorded in `phone_last`.
#[cfg(test)]
pub fn sync_with_server(store: &ProfileStore, wall_ms: u64) -> Result<(usize, usize), String> {
    match sync_with_server_checked(store, wall_ms, true)? {
        PhoneSyncOutcome::Done(taken, told) => Ok((taken, told)),
        PhoneSyncOutcome::NeedsGo(_) => unreachable!("confirmed sync never asks for Go"),
    }
}

/// Like [`sync_with_server`], but when `confirmed` is false, previews the sync first and pauses
/// with [`PhoneSyncOutcome::NeedsGo`] on a first sync or more than 10 removals.
pub fn sync_with_server_checked(store: &ProfileStore, wall_ms: u64, confirmed: bool) -> Result<PhoneSyncOutcome, String> {
    let out = Server::of(store).and_then(|server| server.sync(store, wall_ms, confirmed));
    let recorded = match &out {
        Ok(PhoneSyncOutcome::Done(taken, told)) => store.phone_record(&Ok((*taken, *told))),
        Ok(PhoneSyncOutcome::NeedsGo(preview)) => {
            let now = inkreel_core::now_millis();
            let one_line = preview.summary().replace('\n', " · ").replace('|', "/");
            store.set_setting("phone_last", &format!("wait|{now}|{one_line}"))
        }
        Err(e) => store.phone_record(&Err(e.clone())),
    };
    if let Err(e) = recorded {
        tracing::warn!("couldn't record the phone's sync: {e}");
    }
    out
}

fn setting(store: &ProfileStore, key: &str) -> Result<String, String> {
    Ok(store.setting(key).map_err(|e| e.to_string())?.unwrap_or_default())
}

struct Server {
    client: Client,
    base: String,
    folders: Vec<String>,
    user: String,
    pass: String,
}

impl Server {
    fn of(store: &ProfileStore) -> Result<Self, String> {
        let base = setting(store, "phone_dav_url")?.trim().trim_end_matches('/').to_owned();
        if !(base.starts_with("http://") || base.starts_with("https://")) {
            return Err("Enter the server's address, starting with http:// or https://".into());
        }
        let folder = store.setting("phone_dav_folder").map_err(|e| e.to_string())?.unwrap_or_else(|| DEFAULT_FOLDER.into());
        // A redirect isn't followed: reqwest would turn the upload into a download.
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self {
            client,
            base,
            folders: folder.split('/').map(str::trim).filter(|p| !p.is_empty()).map(str::to_owned).collect(),
            user: setting(store, "phone_dav_user")?,
            pass: setting(store, "phone_dav_pass")?,
        })
    }

    /// The file's address, as Komikku makes it.
    fn file(&self) -> String {
        let mut url = self.base.clone();
        for part in &self.folders {
            url = format!("{url}/{part}");
        }
        format!("{url}/backup.proto")
    }

    fn send(&self, method: Method, url: &str, with: impl FnOnce(RequestBuilder) -> RequestBuilder) -> Result<Response, String> {
        let mut rq = self.client.request(method, url);
        if !self.user.is_empty() {
            rq = rq.basic_auth(&self.user, Some(&self.pass));
        }
        let rsp = with(rq).send().map_err(|e| format!("Couldn't reach the server: {}", e.without_url()))?;
        if matches!(rsp.status(), StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
            return Err("The server didn't accept the username or password".into());
        }
        if rsp.status().is_redirection() && rsp.status() != StatusCode::NOT_MODIFIED {
            let to = rsp.headers().get(header::LOCATION).and_then(|v| v.to_str().ok()).unwrap_or("somewhere else").to_owned();
            return Err(format!("The server sends Inkreel to another address ({to}): check the address in Settings (https:// rather than http://?)"));
        }
        Ok(rsp)
    }

    /// Each folder level, as Komikku makes them (one there already is fine).
    fn make_folders(&self) -> Result<(), String> {
        let mut url = self.base.clone();
        for part in &self.folders {
            url = format!("{url}/{part}");
            let st = self.send(Method::from_bytes(b"MKCOL").expect("a method"), &url, |r| r)?.status();
            if !(st.is_success() || st == StatusCode::METHOD_NOT_ALLOWED || st == StatusCode::CONFLICT) {
                return Err(format!("The server answered {st} when making the folder {part}"));
            }
        }
        Ok(())
    }

    fn sync(&self, store: &ProfileStore, wall_ms: u64, confirmed: bool) -> Result<PhoneSyncOutcome, String> {
        let file = self.file();
        let (mut taken, mut told) = (0, 0);
        // Twice at most: once more when the phone uploads between the download and the upload.
        for _ in 0..2 {
            let kept = store.phone_kept().map_err(|e| e.to_string())?;
            // The tag stands for the file kept here: without one, download it whole.
            let etag = if kept.is_some() { setting(store, "phone_dav_etag")? } else { String::new() };
            let rsp = self.send(Method::GET, &file, |r| if etag.is_empty() { r } else { r.header(header::IF_NONE_MATCH, &etag) })?;
            let (report, out, held, tag) = match rsp.status() {
                StatusCode::OK => {
                    let tag = etag_of(&rsp);
                    let bytes = rsp.bytes().map_err(|e| format!("Couldn't download the phone's file: {}", e.without_url()))?.to_vec();
                    if !confirmed {
                        let preview = store.phone_preview(&bytes, wall_ms).map_err(|e| e.to_string())?;
                        if preview.needs_go() {
                            return Ok(PhoneSyncOutcome::NeedsGo(preview));
                        }
                    }
                    // Asked with a tag, a whole file is one written since: the phone's, even when
                    // it's the same as the one kept.
                    let (report, out) = store.phone_take_download(&bytes, !etag.is_empty(), wall_ms).map_err(|e| e.to_string())?;
                    store.set_setting("phone_dav_etag", &tag).map_err(|e| e.to_string())?;
                    (report, out, Some(bytes), tag)
                }
                StatusCode::NOT_MODIFIED => {
                    let (report, out) = store.phone_take(None, wall_ms).map_err(|e| e.to_string())?;
                    (report, out, kept, etag)
                }
                StatusCode::NOT_FOUND => {
                    if !confirmed {
                        let preview = store.phone_preview(&[], wall_ms).map_err(|e| e.to_string())?;
                        if preview.needs_go() {
                            return Ok(PhoneSyncOutcome::NeedsGo(preview));
                        }
                    }
                    let (report, out) = store.phone_take(None, wall_ms).map_err(|e| e.to_string())?;
                    (report, out, None, String::new())
                }
                st => return Err(format!("The server answered {st} to the download")),
            };
            taken += report.taken;
            told += report.told;
            let same = match &held {
                Some(h) => *h == out.bytes,
                None => out.bytes.is_empty(),
            };
            if same {
                return Ok(PhoneSyncOutcome::Done(taken, told));
            }
            if held.is_none() {
                self.make_folders()?;
            }
            // A weak tag never matches If-Match: without one, an upload by the phone meanwhile
            // is replaced, and Komikku sends its changes again at its next sync.
            let rsp = self.send(Method::PUT, &file, |r| {
                let r = r.header(header::CONTENT_TYPE, "application/octet-stream").body(out.bytes.clone());
                if tag.is_empty() || tag.starts_with("W/") { r } else { r.header(header::IF_MATCH, &tag) }
            })?;
            match rsp.status() {
                st if st.is_success() => {
                    store.phone_keep(&out.bytes).map_err(|e| e.to_string())?;
                    // No tag in the answer: the next sync downloads the file whole.
                    store.set_setting("phone_dav_etag", &etag_of(&rsp)).map_err(|e| e.to_string())?;
                    return Ok(PhoneSyncOutcome::Done(taken, told));
                }
                StatusCode::PRECONDITION_FAILED => continue,
                st => return Err(format!("The server answered {st} to the upload")),
            }
        }
        Err("The phone's file kept changing on the server; Inkreel will try again next time".into())
    }
}

fn etag_of(rsp: &Response) -> String {
    rsp.headers().get(header::ETAG).and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use inkreel_core::sync::komikku_phone::StandInPhone;
    use inkreel_core::library::{MangaDetails, SourceChapter};
    use inkreel_core::{DataDir, Profiles};
    use prost::Message;
    use std::sync::{Arc, Mutex};
    use tachibk::{Backup, BackupChapter, BackupManga};

    const USER: &str = "reader";
    const PASS: &str = "secret words";

    /// The server's file and what it answered, in order ("GET 304", "PUT 201", …).
    #[derive(Default)]
    struct Held {
        file: Option<(Vec<u8>, String)>,
        made: u64,
        folders: Vec<String>,
        log: Vec<String>,
        /// Runs at the next PUT, before it's answered: someone else uploads first.
        before_put: Option<Vec<u8>>,
        /// Leave the ETag out of PUT answers.
        no_put_etag: bool,
    }

    impl Held {
        fn store(&mut self, bytes: Vec<u8>) -> String {
            self.made += 1;
            let etag = format!("\"v{}\"", self.made);
            self.file = Some((bytes, etag.clone()));
            etag
        }
    }

    /// A WebDAV server, as much of one as the two apps use.
    struct Dav {
        server: Arc<tiny_http::Server>,
        held: Arc<Mutex<Held>>,
        worker: Option<std::thread::JoinHandle<()>>,
    }

    impl Dav {
        fn start() -> Self {
            let server = Arc::new(tiny_http::Server::http("127.0.0.1:0").unwrap());
            let held = Arc::new(Mutex::new(Held::default()));
            let (s, h) = (server.clone(), held.clone());
            let worker = std::thread::spawn(move || {
                for mut rq in s.incoming_requests() {
                    let headers = rq.headers().to_vec();
                    let header = |name: &'static str| headers.iter().find(|x| x.field.equiv(name)).map(|x| x.value.as_str().to_owned());
                    let login = format!("Basic {}", base64::Engine::encode(&base64::engine::general_purpose::STANDARD, format!("{USER}:{PASS}")));
                    let (method, path) = (rq.method().as_str().to_owned(), rq.url().to_owned());
                    let (none_match, if_match) = (header("If-None-Match"), header("If-Match"));
                    let mut body = Vec::new();
                    let _ = std::io::Read::read_to_end(rq.as_reader(), &mut body);
                    let mut held = h.lock().unwrap();
                    let (status, etag, out): (u16, Option<String>, Vec<u8>) = if header("Authorization").as_deref() != Some(login.as_str()) {
                        (401, None, vec![])
                    } else if method == "MKCOL" {
                        let p = path.trim_end_matches('/').to_owned();
                        if held.folders.contains(&p) {
                            (405, None, vec![])
                        } else {
                            held.folders.push(p);
                            (201, None, vec![])
                        }
                    } else if path != "/dav/phone/komikku/backup.proto" {
                        (404, None, vec![])
                    } else if method == "GET" {
                        match &held.file {
                            None => (404, None, vec![]),
                            Some((_, e)) if none_match.as_deref() == Some(e.as_str()) => (304, Some(e.clone()), vec![]),
                            Some((b, e)) => (200, Some(e.clone()), b.clone()),
                        }
                    } else if method == "PUT" && !held.folders.iter().any(|f| f == "/dav/phone/komikku") {
                        (409, None, vec![])
                    } else if method == "PUT" {
                        if let Some(first) = held.before_put.take() {
                            held.store(first);
                        }
                        let current = held.file.as_ref().map(|(_, e)| e.clone());
                        if if_match.is_some() && if_match != current {
                            (412, None, vec![])
                        } else {
                            let e = held.store(body);
                            (201, (!held.no_put_etag).then_some(e), vec![])
                        }
                    } else {
                        (405, None, vec![])
                    };
                    held.log.push(format!("{method} {status}"));
                    drop(held);
                    let mut resp = tiny_http::Response::from_data(out).with_status_code(status);
                    if let Some(e) = etag {
                        resp.add_header(tiny_http::Header::from_bytes("ETag", e).unwrap());
                    }
                    let _ = rq.respond(resp);
                }
            });
            Self { server, held, worker: Some(worker) }
        }

        fn url(&self) -> String {
            format!("http://{}/dav/phone/", self.server.server_addr().to_ip().unwrap())
        }

        fn file(&self) -> Option<Backup> {
            self.held.lock().unwrap().file.as_ref().map(|(b, _)| Backup::decode(b.as_slice()).unwrap())
        }

        /// What it answered since the last look.
        fn log(&self) -> Vec<String> {
            std::mem::take(&mut self.held.lock().unwrap().log)
        }

        /// Komikku's sync with this server, as WebDavSyncService does it: a 304 or 404 means
        /// it uploads its own copy unmerged.
        fn phone_sync(&self, phone: &mut StandInPhone, etag: &mut String) {
            phone.now_ms = wall() as i64;
            let mut held = self.held.lock().unwrap();
            let served = match &held.file {
                Some((_, e)) if e == etag => None,
                Some((b, e)) => {
                    *etag = e.clone();
                    Some(Backup::decode(b.as_slice()).unwrap())
                }
                None => {
                    etag.clear();
                    None
                }
            };
            let up = phone.sync(served.as_ref());
            if held.file.as_ref().map(|(_, e)| e.as_str()).unwrap_or("") == etag.as_str() {
                *etag = held.store(up.encode_to_vec());
            }
        }
    }

    impl Drop for Dav {
        fn drop(&mut self) {
            self.server.unblock();
            if let Some(w) = self.worker.take() {
                let _ = w.join();
            }
        }
    }

    fn wall() -> u64 {
        std::thread::sleep(std::time::Duration::from_millis(3));
        inkreel_core::now_millis() as u64
    }

    fn profile(dav: &Dav) -> (tempfile::TempDir, ProfileStore) {
        let dir = tempfile::tempdir().unwrap();
        let profiles = Profiles::open(DataDir::new(dir.path())).unwrap();
        let store = profiles.open_store(profiles.create("Reader", None).unwrap().id).unwrap();
        for (k, v) in [("phone_mode", "dav"), ("phone_dav_url", dav.url().as_str()), ("phone_dav_user", USER), ("phone_dav_pass", PASS)] {
            store.set_setting(k, v).unwrap();
        }
        (dir, store)
    }

    fn add_here(store: &ProfileStore, n: i64) -> i64 {
        let id = store.upsert_manga(&MangaDetails { source: 42, url: format!("/manga/{n}"), title: format!("Manga {n}"), ..Default::default() }).unwrap();
        let list: Vec<SourceChapter> = (0..3).map(|c| SourceChapter { url: format!("/manga/{n}/ch/{c}"), name: format!("Chapter {c}"), source_order: c, ..Default::default() }).collect();
        store.sync_chapters(id, &list).unwrap();
        store.set_favorite(id, true).unwrap();
        id
    }

    fn read_here(store: &ProfileStore, n: i64, c: i64, page: i64) {
        let m = store.find_manga(42, &format!("/manga/{n}")).unwrap().unwrap();
        let ch = store.chapters(m).unwrap().into_iter().find(|x| x.url == format!("/manga/{n}/ch/{c}")).unwrap();
        store.record_progress(ch.id, page, false, 1_000).unwrap();
    }

    fn page_here(store: &ProfileStore, n: i64, c: i64) -> Option<i64> {
        let m = store.find_manga(42, &format!("/manga/{n}")).unwrap()?;
        Some(store.chapters(m).unwrap().into_iter().find(|x| x.url == format!("/manga/{n}/ch/{c}"))?.last_page_read)
    }

    fn in_library_here(store: &ProfileStore, n: i64) -> bool {
        store.library().unwrap().iter().any(|e| e.url == format!("/manga/{n}") && e.favorite)
    }

    fn page_in(file: &Backup, n: i64, c: i64) -> Option<i64> {
        let m = file.manga.iter().find(|m| m.url.as_deref() == Some(&format!("/manga/{n}")))?;
        Some(m.chapters.iter().find(|x| x.url.as_deref() == Some(&format!("/manga/{n}/ch/{c}")))?.last_page_read)
    }

    fn phone_manga(n: i64) -> BackupManga {
        BackupManga {
            source: Some(42),
            url: Some(format!("/manga/{n}")),
            title: format!("Manga {n}"),
            version: 1,
            chapters: (0..3)
                .map(|c| BackupChapter { url: Some(format!("/manga/{n}/ch/{c}")), name: Some(format!("Chapter {c}")), source_order: c, version: 1, ..Default::default() })
                .collect(),
            ..Default::default()
        }
    }

    /// A Profile and a phone that have synced through the server: manga 1 from the phone, 5 from
    /// here.
    fn paired() -> (Dav, tempfile::TempDir, ProfileStore, StandInPhone, String) {
        let dav = Dav::start();
        let (dir, store) = profile(&dav);
        add_here(&store, 5);
        read_here(&store, 5, 0, 2);
        let mut phone = StandInPhone { now_ms: wall() as i64, ..Default::default() };
        phone.add(phone_manga(1));
        let mut etag = String::new();
        for _ in 0..3 {
            sync_with_server(&store, wall()).unwrap();
            dav.phone_sync(&mut phone, &mut etag);
        }
        sync_with_server(&store, wall()).unwrap();
        assert!(in_library_here(&store, 1) && phone.is_favorite(42, "/manga/5"), "paired");
        dav.log();
        (dav, dir, store, phone, etag)
    }

    #[test]
    fn first_sync_puts_the_library() {
        let dav = Dav::start();
        let (_d, store) = profile(&dav);
        add_here(&store, 5);
        read_here(&store, 5, 1, 4);
        let (_, told) = sync_with_server(&store, wall()).unwrap();
        assert!(told > 0);
        let log = dav.log();
        assert_eq!(log, ["GET 404", "MKCOL 201", "PUT 201"], "no file: its folder is made, then it's put");
        assert_eq!(page_in(&dav.file().unwrap(), 5, 1), Some(4));
        assert_eq!(store.setting("phone_dav_etag").unwrap().as_deref(), Some("\"v1\""));
        assert!(store.setting("phone_last").unwrap().unwrap().starts_with("ok|"));
        // An empty phone takes it all at its first sync.
        let mut phone = StandInPhone { now_ms: wall() as i64, ..Default::default() };
        dav.phone_sync(&mut phone, &mut String::new());
        assert_eq!(phone.chapter(42, "/manga/5", "/manga/5/ch/1").unwrap().last_page_read, 4);
    }

    #[test]
    fn phone_change_on_the_server_comes_here() {
        let (dav, _d, store, mut phone, mut etag) = paired();
        phone.read(42, "/manga/1", "/manga/1/ch/2", 7, false);
        dav.phone_sync(&mut phone, &mut etag);
        let (taken, _) = sync_with_server(&store, wall()).unwrap();
        assert!(taken > 0);
        assert_eq!(page_here(&store, 1, 2), Some(7));
    }

    #[test]
    fn nothing_new_is_a_304_and_no_put() {
        let (dav, _d, store, _phone, _etag) = paired();
        let out = sync_with_server(&store, wall()).unwrap();
        assert_eq!(out, (0, 0));
        assert_eq!(dav.log(), ["GET 304"]);
        // A change here still goes up after a 304.
        read_here(&store, 5, 2, 6);
        sync_with_server(&store, wall()).unwrap();
        assert_eq!(dav.log().last().map(String::as_str), Some("PUT 201"));
        assert_eq!(page_in(&dav.file().unwrap(), 5, 2), Some(6));
    }

    #[test]
    fn someone_else_put_first_412_then_retry() {
        let (dav, _d, store, mut phone, etag) = paired();
        // The phone reads and uploads while Inkreel is between its download and its upload.
        phone.read(42, "/manga/1", "/manga/1/ch/1", 9, false);
        let first = {
            let mut p = phone.clone();
            let mut e = etag.clone();
            let shadow = Dav::start();
            shadow.held.lock().unwrap().file = dav.held.lock().unwrap().file.clone();
            shadow.phone_sync(&mut p, &mut e);
            shadow.held.lock().unwrap().file.clone().unwrap().0
        };
        dav.held.lock().unwrap().before_put = Some(first);
        read_here(&store, 5, 1, 8);
        sync_with_server(&store, wall()).unwrap();
        let log = dav.log();
        assert!(log.iter().any(|l| l == "PUT 412"), "{log:?}");
        assert_eq!(log.last().map(String::as_str), Some("PUT 201"), "{log:?}");
        assert_eq!(page_here(&store, 1, 1), Some(9), "the phone's upload was taken on the second try");
        let file = dav.file().unwrap();
        assert_eq!((page_in(&file, 1, 1), page_in(&file, 5, 1)), (Some(9), Some(8)), "both in the file");
    }

    /// After a 304 Komikku uploads its own copy, unmerged; a phone that didn't restore at its
    /// first sync lacks what came from here. That takes nothing away here.
    #[test]
    fn a_phones_unmerged_copy_takes_nothing_away() {
        let dav = Dav::start();
        let (_d, store) = profile(&dav);
        add_here(&store, 5);
        read_here(&store, 5, 0, 2);
        sync_with_server(&store, wall()).unwrap();
        let mut phone = StandInPhone { now_ms: wall() as i64, ..Default::default() };
        phone.add(phone_manga(1));
        let mut etag = String::new();
        dav.phone_sync(&mut phone, &mut etag); // first sync, not restored: it lacks manga 5
        assert!(!phone.is_favorite(42, "/manga/5"));
        sync_with_server(&store, wall()).unwrap();
        dav.phone_sync(&mut phone, &mut etag);
        sync_with_server(&store, wall()).unwrap();
        assert!(in_library_here(&store, 5) && in_library_here(&store, 1));
        assert_eq!(page_here(&store, 5, 0), Some(2));
        dav.phone_sync(&mut phone, &mut etag);
        assert!(phone.is_favorite(42, "/manga/5"), "and the phone gets it in the end");
    }

    #[test]
    fn a_put_answer_without_an_etag_downloads_next_time() {
        let dav = Dav::start();
        dav.held.lock().unwrap().no_put_etag = true;
        let (_d, store) = profile(&dav);
        add_here(&store, 5);
        read_here(&store, 5, 0, 2);
        sync_with_server(&store, wall()).unwrap();
        assert_eq!(store.setting("phone_dav_etag").unwrap().unwrap_or_default(), "");
        dav.log();
        assert_eq!(sync_with_server(&store, wall()).unwrap(), (0, 0));
        assert_eq!(dav.log().last().map(String::as_str), Some("GET 200"), "nothing to put");
    }

    /// Sync now with no folder set: the phone's server alone, not "Choose a folder first".
    #[test]
    fn sync_now_with_only_the_phones_server() {
        let dav = Dav::start();
        let (_d, store) = profile(&dav);
        add_here(&store, 5);
        read_here(&store, 5, 0, 2);
        // First sync previews and waits for Go.
        let (_, _, pending) = crate::screens::settings::sync_now_all(&store, false).unwrap();
        let preview = pending.expect("first sync waits for Go");
        assert!(preview.is_first && preview.adds_to_phone_manga == 1, "{preview:?}");
        assert!(dav.file().is_none(), "nothing uploaded before Go");
        // Pressing Go completes the upload.
        let (_, sent, pending) = crate::screens::settings::sync_now_all(&store, true).unwrap();
        assert!(pending.is_none());
        assert!(sent > 0);
        assert_eq!(page_in(&dav.file().unwrap(), 5, 0), Some(2));
    }

    #[test]
    fn first_sync_from_phone_waits_for_go_then_runs_when_confirmed() {
        let dav = Dav::start();
        let (_d, store) = profile(&dav);
        let mut phone = StandInPhone { now_ms: wall() as i64, ..Default::default() };
        phone.add(phone_manga(1));
        dav.phone_sync(&mut phone, &mut String::new());
        let out = sync_with_server_checked(&store, wall(), false).unwrap();
        let PhoneSyncOutcome::NeedsGo(preview) = out else { panic!("expected NeedsGo, got {out:?}") };
        assert!(preview.is_first && preview.adds_to_inkreel_manga == 1, "{preview:?}");
        assert!(!in_library_here(&store, 1), "nothing written before Go");
        assert!(store.setting("phone_last").unwrap().unwrap().starts_with("wait|"));
        let PhoneSyncOutcome::Done(taken, _) = sync_with_server_checked(&store, wall(), true).unwrap() else {
            panic!("confirmed sync should finish");
        };
        assert!(taken > 0);
        assert!(in_library_here(&store, 1));
    }

    #[test]
    fn more_than_ten_removals_waits_for_go() {
        let dav = Dav::start();
        let (_d, store) = profile(&dav);
        let mut phone = StandInPhone { now_ms: wall() as i64, ..Default::default() };
        for n in 1..=12 {
            phone.add(phone_manga(n));
        }
        let mut etag = String::new();
        dav.phone_sync(&mut phone, &mut etag);
        sync_with_server(&store, wall()).unwrap();
        for n in 1..=12 {
            assert!(in_library_here(&store, n));
        }
        // Remove 11 manga on the phone and upload.
        for n in 1..=11 {
            phone.set_favorite(42, &format!("/manga/{n}"), false);
        }
        dav.phone_sync(&mut phone, &mut etag);
        let out = sync_with_server_checked(&store, wall(), false).unwrap();
        let PhoneSyncOutcome::NeedsGo(preview) = out else { panic!("expected NeedsGo, got {out:?}") };
        assert!(!preview.is_first && preview.has_large_removals() && preview.removals_library == 11, "{preview:?}");
        assert!(in_library_here(&store, 1), "nothing removed before Go");
        let PhoneSyncOutcome::Done(_, _) = sync_with_server_checked(&store, wall(), true).unwrap() else {
            panic!("confirmed sync should finish");
        };
        assert!(!in_library_here(&store, 1) && in_library_here(&store, 12));
    }

    /// Opening, leaving and closing sync with the phone's server too.
    #[test]
    fn opening_syncs_with_the_phones_server() {
        let (dav, _d, store, mut phone, mut etag) = paired();
        phone.read(42, "/manga/1", "/manga/1/ch/0", 5, false);
        dav.phone_sync(&mut phone, &mut etag);
        assert!(crate::app::sync_auto_all(&store).unwrap().is_some_and(|t| t > 0));
        assert_eq!(page_here(&store, 1, 0), Some(5));
    }

    /// The folder's changes count when the phone's server fails.
    #[test]
    fn a_failing_server_leaves_the_folder_sync_standing() {
        let dav = Dav::start();
        let (_d, store) = profile(&dav);
        let folder = tempfile::tempdir().unwrap();
        store.set_setting("sync_folder", folder.path().to_str().unwrap()).unwrap();
        store.set_setting("sync_key", &inkreel_core::sync::SyncKey::generate().to_text()).unwrap();
        store.set_setting("phone_dav_pass", "wrong").unwrap();
        assert_eq!(crate::app::sync_auto_all(&store), Ok(Some(0)));
        assert!(store.setting("sync_last").unwrap().unwrap().starts_with("ok|"));
        assert!(store.setting("phone_last").unwrap().unwrap().starts_with("err|"));
        let e = crate::screens::settings::sync_now_all(&store, false).unwrap_err();
        assert!(e.starts_with("phone: ") && e.contains("username or password"), "{e}");
    }

    /// What's done here is noted when the phone's sync starts, before the server is reached, so
    /// it gets about the time it was done: noted only when the server next answers, it would
    /// win over a later change made on the phone meanwhile.
    #[test]
    fn a_failing_server_still_notes_what_was_done_here() {
        let dav = Dav::start();
        let (_d, store) = profile(&dav);
        let m = add_here(&store, 1);
        store.sync_capture(wall()).unwrap();
        let ch = store.chapters(m).unwrap().into_iter().find(|c| c.url == "/manga/1/ch/1").unwrap();
        store.set_bookmark(ch.id, true).unwrap();
        store.set_setting("phone_dav_url", "http://127.0.0.1:9/").unwrap();
        let before = wall();
        assert!(crate::app::sync_auto_all(&store).is_err());
        let after = wall();
        let st = store.sync_state().unwrap();
        let (_, r) = st.regs.iter().find(|(k, _)| k.ends_with("/manga/1/ch/1")).expect("the bookmark noted");
        assert!((before..=after).contains(&r.stamp.time), "{before} {} {after}", r.stamp.time);
    }

    #[test]
    fn a_redirect_isnt_followed() {
        use std::io::{Read, Write};
        let dav = Dav::start();
        let (_d, store) = profile(&dav);
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let seen = Arc::new(Mutex::new(0));
        let count = seen.clone();
        std::thread::spawn(move || {
            for c in l.incoming() {
                let Ok(mut c) = c else { break };
                let _ = c.read(&mut [0; 4096]);
                *count.lock().unwrap() += 1;
                let _ = write!(c, "HTTP/1.1 301 Moved Permanently\r\nLocation: http://{addr}/elsewhere/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            }
        });
        store.set_setting("phone_dav_url", &format!("http://{addr}/dav")).unwrap();
        let e = sync_with_server(&store, wall()).unwrap_err();
        assert!(e.contains("another address"), "{e}");
        assert_eq!(*seen.lock().unwrap(), 1, "not followed");
    }

    #[test]
    fn wrong_password_and_no_address_say_so() {
        let dav = Dav::start();
        let (_d, store) = profile(&dav);
        store.set_setting("phone_dav_pass", "wrong").unwrap();
        let e = sync_with_server(&store, wall()).unwrap_err();
        assert!(e.contains("username or password"), "{e}");
        assert!(store.setting("phone_last").unwrap().unwrap().starts_with("err|"));
        store.set_setting("phone_dav_url", "").unwrap();
        let e = sync_with_server(&store, wall()).unwrap_err();
        assert!(e.contains("address"), "{e}");
    }
}
