//! Komikku's WebDAV sync, answered by Inkreel on the home network: each Profile with "Inkreel
//! is the server" on has its own login, and the phone's file is that Profile's.

use std::io::Read;
use std::net::{IpAddr, ToSocketAddrs};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use inkreel_core::{DataDir, ProfileStore};
use sha2::{Digest, Sha256};

/// The port Komikku is given (in the range the firewall here lets in).
pub const PHONE_PORT: u16 = 47821;
/// How long a wrong login waits for its answer.
const WRONG_LOGIN_PAUSE: Duration = Duration::from_millis(400);
/// Bigger uploads are refused.
const MAX_UPLOAD: u64 = 256 << 20;
const WORKERS: usize = 4;

/// One Profile's login for its phone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub profile: i64,
    pub user: String,
    pub pass: String,
}

pub struct PhoneRequest<'a> {
    pub method: &'a str,
    pub path: &'a str,
    pub auth: Option<&'a str>,
    /// Read, and never answered with a 304: after a 304 Komikku uploads its own copy unmerged,
    /// and on its first sync that copy hasn't got this Profile's changes.
    pub if_none_match: Option<&'a str>,
    pub body: &'a [u8],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhoneResponse {
    pub status: u16,
    pub etag: Option<String>,
    pub body: Vec<u8>,
}

/// A phone's upload was taken (or failed): for the Profile it was for, and no other.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhoneEvent {
    pub profile: i64,
    /// Changes taken from the phone, and edits sent back.
    pub outcome: Result<(usize, usize), String>,
}

fn digest(user: &str, pass: &str) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"inkreel phone login\0");
    h.update(user.as_bytes());
    h.update(b"\0");
    h.update(pass.as_bytes());
    h.finalize().into()
}

/// The Profile the login is for. Every account is compared, whichever matches, and in time that
/// doesn't depend on the login.
fn who(auth: Option<&str>, accounts: &[Account]) -> Option<i64> {
    let given = auth
        .and_then(|a| a.strip_prefix("Basic "))
        .and_then(|b| base64::engine::general_purpose::STANDARD.decode(b.trim()).ok())
        .and_then(|b| String::from_utf8(b).ok());
    let (user, pass) = given.as_deref().and_then(|g| g.split_once(':')).unwrap_or(("", ""));
    let d = digest(user, pass);
    let mut found = None;
    for a in accounts {
        let same = d.iter().zip(digest(&a.user, &a.pass)).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0;
        let usable = !a.user.is_empty() && !a.pass.is_empty();
        if same && usable && found.is_none() {
            found = Some(a.profile);
        }
    }
    found
}

fn plain(status: u16) -> PhoneResponse {
    PhoneResponse { status, etag: None, body: vec![] }
}

/// One request from a phone. A login that matches no account waits [`WRONG_LOGIN_PAUSE`] and
/// gets the same 401 whatever it was. Logs never name a Profile.
pub fn handle(req: &PhoneRequest, accounts: &[Account], data: &DataDir, wall_ms: u64) -> (PhoneResponse, Option<PhoneEvent>) {
    let _ = req.if_none_match;
    let Some(profile) = who(req.auth, accounts) else {
        std::thread::sleep(WRONG_LOGIN_PAUSE);
        return (plain(401), None);
    };
    let is_file = req.path.split('?').next().unwrap_or_default().ends_with("/backup.proto");
    let put = match req.method {
        "MKCOL" => return (plain(201), None),
        "GET" | "PUT" if !is_file => return (plain(404), None),
        "GET" => false,
        "PUT" => true,
        _ => return (plain(405), None),
    };
    let taken = ProfileStore::open(data, profile).and_then(|store| {
        let out = store.phone_take(put.then_some(req.body), wall_ms);
        if put || out.is_err() {
            let outcome = out.as_ref().map(|(r, _)| (r.taken, r.told)).map_err(|e| e.to_string());
            if let Err(e) = store.phone_record(&outcome) {
                tracing::warn!("phone sync: couldn't note the outcome: {e}");
            }
        }
        out
    });
    match taken {
        Err(e) => {
            tracing::warn!("phone sync: {e}");
            (plain(500), Some(PhoneEvent { profile, outcome: Err(e.to_string()) }))
        }
        Ok((r, file)) if put => (PhoneResponse { status: 201, etag: Some(file.etag), body: vec![] }, Some(PhoneEvent { profile, outcome: Ok((r.taken, r.told)) })),
        // Nothing here and nothing kept: Komikku then uploads its own.
        Ok((_, file)) if file.bytes.is_empty() => (plain(404), None),
        Ok((_, file)) => (PhoneResponse { status: 200, etag: Some(file.etag), body: file.bytes }, None),
    }
}

/// The server, while Inkreel runs and some Profile has it on.
pub struct PhoneServer {
    server: Arc<tiny_http::Server>,
    workers: Vec<std::thread::JoinHandle<()>>,
    accounts: Arc<Mutex<Vec<Account>>>,
    events: Arc<Mutex<Vec<PhoneEvent>>>,
}

impl PhoneServer {
    /// On every network this computer is on, port [`PHONE_PORT`].
    pub fn start(data: DataDir, accounts: Vec<Account>) -> std::io::Result<Self> {
        Self::start_on(data, accounts, ("0.0.0.0", PHONE_PORT))
    }

    pub fn start_on(data: DataDir, accounts: Vec<Account>, addr: impl ToSocketAddrs) -> std::io::Result<Self> {
        // Bound here, so a port in use is an `AddrInUse` the caller can name.
        let listener = std::net::TcpListener::bind(addr)?;
        let server = Arc::new(tiny_http::Server::from_listener(listener, None).map_err(|e| std::io::Error::other(e.to_string()))?);
        let accounts = Arc::new(Mutex::new(accounts));
        let events = Arc::new(Mutex::new(Vec::new()));
        let workers = (0..WORKERS)
            .map(|_| {
                let (server, data, accounts, events) = (server.clone(), data.clone(), accounts.clone(), events.clone());
                std::thread::spawn(move || {
                    while let Ok(rq) = server.recv() {
                        serve(rq, &data, &accounts, &events);
                    }
                })
            })
            .collect();
        Ok(Self { server, workers, accounts, events })
    }

    #[cfg(test)]
    pub fn address(&self) -> std::net::SocketAddr {
        self.server.server_addr().to_ip().expect("an IP address")
    }

    /// The Profiles that have it on, and their logins.
    pub fn set_accounts(&self, accounts: Vec<Account>) {
        *self.accounts.lock().unwrap_or_else(|e| e.into_inner()) = accounts;
    }

    pub fn take_events(&self) -> Vec<PhoneEvent> {
        std::mem::take(&mut *self.events.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// Stops listening; a request being answered is finished first.
    pub fn stop(self) {}
}

impl Drop for PhoneServer {
    fn drop(&mut self) {
        for _ in &self.workers {
            self.server.unblock();
        }
        for w in self.workers.drain(..) {
            let _ = w.join();
        }
    }
}

fn serve(mut rq: tiny_http::Request, data: &DataDir, accounts: &Mutex<Vec<Account>>, events: &Mutex<Vec<PhoneEvent>>) {
    let header = |rq: &tiny_http::Request, name: &'static str| rq.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.as_str().to_owned());
    let (auth, if_none_match) = (header(&rq, "Authorization"), header(&rq, "If-None-Match"));
    let (method, path) = (rq.method().as_str().to_owned(), rq.url().to_owned());
    let accounts = accounts.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let mut body = Vec::new();
    // Read an upload only for a login that matches.
    if method == "PUT" && who(auth.as_deref(), &accounts).is_some() {
        let read = rq.as_reader().take(MAX_UPLOAD + 1).read_to_end(&mut body);
        if read.is_err() || body.len() as u64 > MAX_UPLOAD {
            let _ = rq.respond(tiny_http::Response::empty(if read.is_err() { 400 } else { 413 }));
            return;
        }
    }
    let req = PhoneRequest { method: &method, path: &path, auth: auth.as_deref(), if_none_match: if_none_match.as_deref(), body: &body };
    let (resp, event) = handle(&req, &accounts, data, inkreel_core::now_millis() as u64);
    tracing::info!("phone sync: {method} → {}", resp.status);
    if let Some(e) = event {
        events.lock().unwrap_or_else(|e| e.into_inner()).push(e);
    }
    let mut out = tiny_http::Response::from_data(resp.body).with_status_code(resp.status);
    if let Some(etag) = resp.etag
        && let Ok(h) = tiny_http::Header::from_bytes("ETag", format!("\"{etag}\""))
    {
        out.add_header(h);
    }
    if resp.status == 401
        && let Ok(h) = tiny_http::Header::from_bytes("WWW-Authenticate", "Basic realm=\"Inkreel\"")
    {
        out.add_header(h);
    }
    let _ = rq.respond(out);
}

/// This computer's address on the home network (the one a phone reaches it at). Nothing is
/// sent: connecting a UDP socket only picks the way out.
pub fn home_address() -> Option<IpAddr> {
    let s = std::net::UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    s.connect(("10.255.255.255", 1)).ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_unspecified() && !ip.is_loopback()).then_some(ip)
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use inkreel_core::Profiles;
    use prost::Message;
    use std::time::{Duration, Instant};
    use tachibk::{Backup, BackupChapter, BackupManga};

    struct Setup {
        _dir: tempfile::TempDir,
        data: DataDir,
        profiles: Profiles,
        accounts: Vec<Account>,
        me: i64,
        secret: i64,
    }

    fn setup() -> Setup {
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::new(dir.path());
        let profiles = Profiles::open(data.clone()).unwrap();
        let me = profiles.create("Me", None).unwrap().id;
        let secret = profiles.create("Secret", Some("1234")).unwrap().id;
        profiles.set_hidden(secret, true).unwrap();
        let accounts = [me, secret]
            .iter()
            .map(|&id| {
                let (user, pass) = profiles.open_store(id).unwrap().phone_login().unwrap();
                Account { profile: id, user, pass }
            })
            .collect();
        Setup { _dir: dir, data, profiles, accounts, me, secret }
    }

    fn auth(user: &str, pass: &str) -> String {
        format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pass}")))
    }

    fn wall() -> u64 {
        inkreel_core::now_millis() as u64
    }

    impl Setup {
        fn login(&self, profile: i64) -> String {
            let a = self.accounts.iter().find(|a| a.profile == profile).unwrap();
            auth(&a.user, &a.pass)
        }

        fn ask(&self, method: &str, path: &str, auth: Option<&str>, if_none_match: Option<&str>, body: &[u8]) -> (PhoneResponse, Option<PhoneEvent>) {
            handle(&PhoneRequest { method, path, auth, if_none_match, body }, &self.accounts, &self.data, wall())
        }

        fn page(&self, profile: i64) -> Option<i64> {
            let store = self.profiles.open_store(profile).unwrap();
            let m = store.find_manga(42, "/manga/1").unwrap()?;
            Some(store.chapters(m).unwrap().into_iter().find(|c| c.url == "/manga/1/ch/0")?.last_page_read)
        }
    }

    /// The phone's upload: manga 1 in the Library, chapter 0 at `page`, at `version`.
    fn upload(page: i64, version: i64) -> Vec<u8> {
        let now = wall() as i64;
        Backup {
            manga: vec![BackupManga {
                source: Some(42),
                url: Some("/manga/1".into()),
                title: "Manga 1".into(),
                favorite: Some(true),
                favorite_modified_at: Some(now / 1000 - 60),
                version,
                chapters: vec![BackupChapter { url: Some("/manga/1/ch/0".into()), name: Some("Chapter 0".into()), last_page_read: page, version, last_modified_at: now / 1000 - 30, ..Default::default() }],
                ..Default::default()
            }],
            ..Default::default()
        }
        .encode_to_vec()
    }

    #[test]
    fn mkcol_get_put_round() {
        let s = setup();
        let me = s.login(s.me);
        assert_eq!(s.ask("MKCOL", "/komikku/", Some(&me), None, &[]).0.status, 201);
        let (r, _) = s.ask("GET", "/komikku/backup.proto", Some(&me), None, &[]);
        assert_eq!(r.status, 404, "nothing yet: Komikku uploads its own");
        let (r, ev) = s.ask("PUT", "/komikku/backup.proto", Some(&me), None, &upload(4, 2));
        assert_eq!(r.status, 201);
        assert!(r.etag.is_some());
        let ev = ev.unwrap();
        assert_eq!(ev.profile, s.me);
        assert!(matches!(ev.outcome, Ok((taken, _)) if taken > 0), "{:?}", ev.outcome);
        assert_eq!(s.page(s.me), Some(4));
        let (r, _) = s.ask("GET", "/komikku/backup.proto", Some(&me), None, &[]);
        assert_eq!(r.status, 200);
        assert_eq!(Backup::decode_bytes(&r.body).unwrap().manga[0].chapters[0].last_page_read, 4);
        let last = s.profiles.open_store(s.me).unwrap().setting("phone_last").unwrap().unwrap();
        assert!(last.starts_with("ok|"), "{last}");
    }

    /// Never a 304: after one Komikku uploads its own copy unmerged, and on its first sync it
    /// hasn't taken this Profile's changes into it.
    #[test]
    fn a_matching_etag_still_gets_the_file() {
        let s = setup();
        let me = s.login(s.me);
        s.ask("PUT", "/komikku/backup.proto", Some(&me), None, &upload(4, 2));
        let (a, _) = s.ask("GET", "/komikku/backup.proto", Some(&me), None, &[]);
        let etag = format!("\"{}\"", a.etag.clone().unwrap());
        let (b, _) = s.ask("GET", "/komikku/backup.proto", Some(&me), Some(&etag), &[]);
        assert_eq!((b.status, &b.etag, &b.body), (200, &a.etag, &a.body));
    }

    #[test]
    fn put_is_merged_not_taken_wholesale() {
        let s = setup();
        let me = s.login(s.me);
        s.ask("PUT", "/komikku/backup.proto", Some(&me), None, &upload(4, 2));
        let store = s.profiles.open_store(s.me).unwrap();
        let m = store.find_manga(42, "/manga/1").unwrap().unwrap();
        let ch = store.chapters(m).unwrap()[0].id;
        store.record_progress(ch, 9, false, 1_000).unwrap();
        let (r, _) = s.ask("PUT", "/komikku/backup.proto", Some(&me), None, &upload(4, 2));
        assert_eq!(r.status, 201, "never 412");
        assert_eq!(s.page(s.me), Some(9), "the page reached here stays");
        let (r, _) = s.ask("GET", "/komikku/backup.proto", Some(&me), None, &[]);
        assert_eq!(Backup::decode_bytes(&r.body).unwrap().manga[0].chapters[0].last_page_read, 9);
    }

    /// Review focus 2: someone else on the network can't tell a login that matches nothing
    /// from one that nearly matches a Profile, hidden or not.
    #[test]
    fn wrong_logins_look_alike_and_are_slowed() {
        let s = setup();
        let mine = s.accounts.iter().find(|a| a.profile == s.me).unwrap();
        let hidden = s.accounts.iter().find(|a| a.profile == s.secret).unwrap();
        let tries = [
            Some(auth("nobody", "nothing")),
            Some(auth(&mine.user, "wrong")),
            Some(auth(&hidden.user, "wrong")),
            Some(auth(&hidden.user, &mine.pass)),
            Some("Basic !!not base64".to_string()),
            None,
        ];
        let mut answers = Vec::new();
        for t in &tries {
            let start = Instant::now();
            let (r, ev) = s.ask("GET", "/komikku/backup.proto", t.as_deref(), None, &[]);
            assert!(start.elapsed() >= Duration::from_millis(400), "{t:?} answered in {:?}", start.elapsed());
            assert!(ev.is_none());
            answers.push(r);
        }
        assert!(answers.iter().all(|r| *r == PhoneResponse { status: 401, etag: None, body: vec![] }), "{answers:?}");
    }

    /// A hidden Profile's login reaches it, and only it.
    #[test]
    fn the_hidden_profiles_login_reaches_only_it() {
        let s = setup();
        let (_, ev) = s.ask("PUT", "/komikku/backup.proto", Some(&s.login(s.secret)), None, &upload(4, 2));
        assert_eq!(ev.unwrap().profile, s.secret);
        assert_eq!((s.page(s.secret), s.page(s.me)), (Some(4), None));
    }

    #[test]
    fn other_paths_and_methods() {
        let s = setup();
        let me = s.login(s.me);
        assert_eq!(s.ask("GET", "/komikku/other.txt", Some(&me), None, &[]).0.status, 404);
        assert_eq!(s.ask("DELETE", "/komikku/backup.proto", Some(&me), None, &[]).0.status, 405);
        assert_eq!(s.ask("PROPFIND", "/komikku/", Some(&me), None, &[]).0.status, 405);
    }

    /// The same over HTTP, with the headers Komikku reads.
    #[test]
    fn the_server_answers_over_http() {
        use std::io::{Read, Write};
        let s = setup();
        let server = PhoneServer::start_on(s.data.clone(), s.accounts.clone(), ("127.0.0.1", 0)).unwrap();
        let addr = server.address();
        let send = |text: String| {
            let mut c = std::net::TcpStream::connect(addr).unwrap();
            c.write_all(text.as_bytes()).unwrap();
            let mut out = String::new();
            c.read_to_string(&mut out).unwrap();
            out
        };
        let r = send(format!("MKCOL /komikku/ HTTP/1.1\r\nHost: x\r\nAuthorization: {}\r\nConnection: close\r\n\r\n", s.login(s.me)));
        assert!(r.starts_with("HTTP/1.1 201"), "{r}");
        let r = send("GET /komikku/backup.proto HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n".into());
        assert!(r.starts_with("HTTP/1.1 401") && r.contains("WWW-Authenticate: Basic realm=\"Inkreel\""), "{r}");
        let body = upload(4, 2);
        let mut c = std::net::TcpStream::connect(addr).unwrap();
        write!(c, "PUT /komikku/backup.proto HTTP/1.1\r\nHost: x\r\nAuthorization: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", s.login(s.me), body.len()).unwrap();
        c.write_all(&body).unwrap();
        let mut r = String::new();
        c.read_to_string(&mut r).unwrap();
        assert!(r.starts_with("HTTP/1.1 201") && r.contains("ETag: \""), "{r}");
        let events = server.take_events();
        assert_eq!(events.iter().map(|e| e.profile).collect::<Vec<_>>(), [s.me]);
        server.set_accounts(vec![]);
        let r = send(format!("MKCOL /komikku/ HTTP/1.1\r\nHost: x\r\nAuthorization: {}\r\nConnection: close\r\n\r\n", s.login(s.me)));
        assert!(r.starts_with("HTTP/1.1 401"), "a login turned off stops working: {r}");
        server.stop();
    }
}
