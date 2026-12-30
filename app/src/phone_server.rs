//! Komikku's WebDAV sync, answered by Inkreel on the home network: each Profile with "Inkreel
//! is the server" on has its own login, and the phone's file is that Profile's.

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine;
use inkreel_core::{DataDir, ProfileStore};
use sha2::{Digest, Sha256};

/// The port Komikku is given (in the range the firewall here lets in).
pub const PHONE_PORT: u16 = 47821;
/// How long a wrong login waits for its answer.
const WRONG_LOGIN_PAUSE: Duration = Duration::from_millis(400);
/// Bigger uploads are refused.
const MAX_UPLOAD: u64 = 256 << 20;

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

/// How long a phone may keep the server waiting for its next bytes, or for it to take the answer.
const IO_TIMEOUT: Duration = Duration::from_secs(20);
/// How long one exchange may take, whole (a slow upload of a big Library included).
const EXCHANGE_TIMEOUT: Duration = Duration::from_secs(180);
/// Exchanges answered at once; a connection beyond them is closed straight away.
const MAX_CONNECTIONS: usize = 16;
/// A request's line and headers, at most.
const MAX_HEAD: usize = 16 << 10;

#[derive(Clone, Copy, Debug)]
struct Limits {
    io: Duration,
    exchange: Duration,
    connections: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self { io: IO_TIMEOUT, exchange: EXCHANGE_TIMEOUT, connections: MAX_CONNECTIONS }
    }
}

/// The server, while Inkreel runs and some Profile has it on. Each exchange has its own thread
/// and time limits, so a phone that stalls (its Wi-Fi gone mid-upload) holds up no other phone,
/// and stopping the server waits for none of them.
pub struct PhoneServer {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    listening: Option<std::thread::JoinHandle<()>>,
    accounts: Arc<Mutex<Vec<Account>>>,
    events: Arc<Mutex<Vec<PhoneEvent>>>,
}

/// One of [`Limits::connections`], given back when dropped.
struct Slot(Arc<AtomicUsize>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl PhoneServer {
    /// On every network this computer is on, port [`PHONE_PORT`].
    pub fn start(data: DataDir, accounts: Vec<Account>) -> std::io::Result<Self> {
        Self::start_on(data, accounts, ("0.0.0.0", PHONE_PORT))
    }

    pub fn start_on(data: DataDir, accounts: Vec<Account>, addr: impl ToSocketAddrs) -> std::io::Result<Self> {
        Self::start_with(data, accounts, addr, Limits::default())
    }

    fn start_with(data: DataDir, accounts: Vec<Account>, addr: impl ToSocketAddrs, limits: Limits) -> std::io::Result<Self> {
        // Bound here, so a port in use is an `AddrInUse` the caller can name.
        let listener = TcpListener::bind(addr)?;
        let addr = listener.local_addr()?;
        let stop = Arc::new(AtomicBool::new(false));
        let accounts = Arc::new(Mutex::new(accounts));
        let events = Arc::new(Mutex::new(Vec::new()));
        let listening = {
            let (stop, accounts, events) = (stop.clone(), accounts.clone(), events.clone());
            let open = Arc::new(AtomicUsize::new(0));
            std::thread::Builder::new().name("phone-server".into()).spawn(move || {
                for conn in listener.incoming() {
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                    let conn = match conn {
                        Ok(c) => c,
                        Err(e) => {
                            // Out of file handles, say: wait a little rather than spin.
                            tracing::debug!("phone server: {e}");
                            std::thread::sleep(Duration::from_millis(50));
                            continue;
                        }
                    };
                    if open.fetch_add(1, Ordering::SeqCst) >= limits.connections {
                        open.fetch_sub(1, Ordering::SeqCst);
                        continue;
                    }
                    let slot = Slot(open.clone());
                    let (data, accounts, events) = (data.clone(), accounts.clone(), events.clone());
                    let _ = std::thread::Builder::new().name("phone-sync".into()).spawn(move || {
                        let _slot = slot;
                        serve(conn, &data, &accounts, &events, limits);
                    });
                }
            })?
        };
        Ok(Self { addr, stop, listening: Some(listening), accounts, events })
    }

    #[cfg(test)]
    pub fn address(&self) -> SocketAddr {
        self.addr
    }

    /// The Profiles that have it on, and their logins.
    pub fn set_accounts(&self, accounts: Vec<Account>) {
        *self.accounts.lock().unwrap_or_else(|e| e.into_inner()) = accounts;
    }

    pub fn take_events(&self) -> Vec<PhoneEvent> {
        std::mem::take(&mut *self.events.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// Stops listening: the port is free when this returns. An exchange under way finishes on
    /// its own thread, within its time limits.
    pub fn stop(self) {}
}

impl Drop for PhoneServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wake the listening thread, which then sees `stop` and closes the port.
        let wake = match self.addr.ip() {
            IpAddr::V4(ip) if ip.is_unspecified() => SocketAddr::new(Ipv4Addr::LOCALHOST.into(), self.addr.port()),
            IpAddr::V6(ip) if ip.is_unspecified() => SocketAddr::new(Ipv6Addr::LOCALHOST.into(), self.addr.port()),
            _ => self.addr,
        };
        if TcpStream::connect_timeout(&wake, Duration::from_millis(500)).is_ok()
            && let Some(t) = self.listening.take()
        {
            let _ = t.join();
        }
    }
}

/// A request's line and the headers Komikku sends that matter here.
#[derive(Debug, Default)]
struct Head {
    method: String,
    path: String,
    auth: Option<String>,
    if_none_match: Option<String>,
    length: Option<u64>,
    chunked: bool,
    expect_continue: bool,
}

fn parse_head(head: &[u8]) -> Option<Head> {
    let text = std::str::from_utf8(head).ok()?;
    let mut lines = text.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let (method, path, version) = (first.next()?, first.next()?, first.next()?);
    if !version.starts_with("HTTP/1.") || method.is_empty() || path.is_empty() {
        return None;
    }
    let mut h = Head { method: method.to_owned(), path: path.to_owned(), ..Head::default() };
    for line in lines.filter(|l| !l.is_empty()) {
        let (name, value) = line.split_once(':')?;
        let value = value.trim();
        match name.trim().to_ascii_lowercase().as_str() {
            "authorization" => h.auth = Some(value.to_owned()),
            "if-none-match" => h.if_none_match = Some(value.to_owned()),
            "content-length" => h.length = Some(value.parse().ok()?),
            "transfer-encoding" => h.chunked = !value.eq_ignore_ascii_case("identity"),
            "expect" => h.expect_continue = value.eq_ignore_ascii_case("100-continue"),
            _ => {}
        }
    }
    Some(h)
}

/// Some bytes from the phone, waiting no longer than its limits allow.
fn read_some(conn: &mut TcpStream, buf: &mut [u8], deadline: Instant, io: Duration) -> std::io::Result<usize> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Err(std::io::ErrorKind::TimedOut.into());
    }
    conn.set_read_timeout(Some(left.min(io)))?;
    conn.read(buf)
}

/// The request's head, and whatever of its body came with it.
fn read_head(conn: &mut TcpStream, deadline: Instant, io: Duration) -> Option<(Vec<u8>, Vec<u8>)> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let rest = buf.split_off(i + 4);
            buf.truncate(i);
            return Some((buf, rest));
        }
        if buf.len() > MAX_HEAD {
            return None;
        }
        let n = read_some(conn, &mut chunk, deadline, io).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
}

/// Reads on until `body` has `len` bytes: an error when the phone stops short or stalls.
fn read_body(conn: &mut TcpStream, body: &mut Vec<u8>, len: usize, deadline: Instant, io: Duration) -> std::io::Result<()> {
    let mut chunk = vec![0u8; 64 << 10];
    while body.len() < len {
        let want = (len - body.len()).min(chunk.len());
        let n = read_some(conn, &mut chunk[..want], deadline, io)?;
        if n == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(len);
    Ok(())
}

fn reason(status: u16) -> &'static str {
    match status {
        100 => "Continue",
        200 => "OK",
        201 => "Created",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        405 => "Method Not Allowed",
        411 => "Length Required",
        413 => "Payload Too Large",
        _ => "Internal Server Error",
    }
}

fn respond(conn: &mut TcpStream, r: &PhoneResponse) {
    let mut head = format!("HTTP/1.1 {} {}\r\nContent-Length: {}\r\nConnection: close\r\n", r.status, reason(r.status), r.body.len());
    if !r.body.is_empty() {
        head.push_str("Content-Type: application/octet-stream\r\n");
    }
    if let Some(etag) = &r.etag {
        head.push_str(&format!("ETag: \"{etag}\"\r\n"));
    }
    if r.status == 401 {
        head.push_str("WWW-Authenticate: Basic realm=\"Inkreel\"\r\n");
    }
    head.push_str("\r\n");
    let _ = conn.write_all(head.as_bytes()).and_then(|()| conn.write_all(&r.body)).and_then(|()| conn.flush());
}

fn serve(mut conn: TcpStream, data: &DataDir, accounts: &Mutex<Vec<Account>>, events: &Mutex<Vec<PhoneEvent>>, limits: Limits) {
    let deadline = Instant::now() + limits.exchange;
    let _ = conn.set_write_timeout(Some(limits.io));
    let Some((head, mut body)) = read_head(&mut conn, deadline, limits.io) else { return };
    let Some(rq) = parse_head(&head) else {
        respond(&mut conn, &plain(400));
        return;
    };
    let accounts = accounts.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let sent = rq.length.unwrap_or(0);
    // Read an upload only for a login that matches; Komikku always says how long it is.
    let mut unread = sent.saturating_sub(body.len() as u64);
    if rq.method == "PUT" && who(rq.auth.as_deref(), &accounts).is_some() {
        let refuse = match rq.length {
            _ if rq.chunked => Some(411),
            None => Some(411),
            Some(n) if n > MAX_UPLOAD => Some(413),
            Some(_) => None,
        };
        if let Some(status) = refuse {
            respond(&mut conn, &plain(status));
            return;
        }
        if rq.expect_continue {
            let _ = conn.write_all(b"HTTP/1.1 100 Continue\r\n\r\n");
        }
        if read_body(&mut conn, &mut body, sent as usize, deadline, limits.io).is_err() {
            tracing::info!("phone sync: an upload stopped short");
            respond(&mut conn, &plain(400));
            return;
        }
        unread = 0;
    } else {
        body.clear();
    }
    let req = PhoneRequest { method: &rq.method, path: &rq.path, auth: rq.auth.as_deref(), if_none_match: rq.if_none_match.as_deref(), body: &body };
    let (resp, event) = handle(&req, &accounts, data, inkreel_core::now_millis() as u64);
    tracing::info!("phone sync: {} → {}", rq.method, resp.status);
    if let Some(e) = event {
        events.lock().unwrap_or_else(|e| e.into_inner()).push(e);
    }
    respond(&mut conn, &resp);
    let _ = conn.shutdown(Shutdown::Write);
    // An upload not read (a wrong login's) is let through, so the phone, which sends it all
    // before reading the answer, gets the answer rather than a broken connection.
    if unread <= MAX_UPLOAD {
        let mut chunk = vec![0u8; 64 << 10];
        while unread > 0 {
            match read_some(&mut conn, &mut chunk, deadline, limits.io) {
                Ok(0) | Err(_) => break,
                Ok(n) => unread = unread.saturating_sub(n as u64),
            }
        }
    }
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

    fn put_head(login: &str, len: usize) -> String {
        format!("PUT /komikku/backup.proto HTTP/1.1\r\nHost: x\r\nAuthorization: {login}\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n")
    }

    /// What the server answers on `c`, waiting 3 s at most.
    fn answer(c: &mut std::net::TcpStream) -> String {
        use std::io::Read;
        c.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let mut out = vec![];
        let _ = c.read_to_end(&mut out);
        String::from_utf8_lossy(&out).into_owned()
    }

    /// Phones that stall mid-upload (their Wi-Fi gone) hold up no other phone, nor the app
    /// when it stops the server.
    #[test]
    fn stalled_uploads_hold_up_nobody() {
        use std::io::Write;
        let s = setup();
        let server = PhoneServer::start_on(s.data.clone(), s.accounts.clone(), ("127.0.0.1", 0)).unwrap();
        let addr = server.address();
        let _stalled: Vec<std::net::TcpStream> = (0..6)
            .map(|_| {
                let mut c = std::net::TcpStream::connect(addr).unwrap();
                c.write_all(put_head(&s.login(s.me), 100_000).as_bytes()).unwrap();
                c
            })
            .collect();
        std::thread::sleep(Duration::from_millis(200));
        let mut c = std::net::TcpStream::connect(addr).unwrap();
        write!(c, "MKCOL /komikku/ HTTP/1.1\r\nHost: x\r\nAuthorization: {}\r\nConnection: close\r\n\r\n", s.login(s.me)).unwrap();
        let r = answer(&mut c);
        assert!(r.starts_with("HTTP/1.1 201"), "{r:?}");
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            drop(server);
            let _ = tx.send(());
        });
        assert!(rx.recv_timeout(Duration::from_secs(2)).is_ok(), "stopping waits for no phone");
        assert!(std::net::TcpListener::bind(addr).is_ok(), "the port is free again");
    }

    /// A phone stalled past the time limit is let go, and nothing it sent is taken.
    #[test]
    fn a_stalled_upload_is_let_go() {
        use std::io::Write;
        let s = setup();
        let limits = Limits { io: Duration::from_millis(300), ..Limits::default() };
        let server = PhoneServer::start_with(s.data.clone(), s.accounts.clone(), ("127.0.0.1", 0), limits).unwrap();
        let mut c = std::net::TcpStream::connect(server.address()).unwrap();
        c.write_all(put_head(&s.login(s.me), 100_000).as_bytes()).unwrap();
        c.write_all(&[0; 10]).unwrap();
        let t = Instant::now();
        let r = answer(&mut c);
        assert!(r.starts_with("HTTP/1.1 400"), "{r:?}");
        assert!(t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());
        assert!(server.take_events().is_empty());
    }

    /// More phones at once than it answers: the rest are closed, not queued.
    #[test]
    fn too_many_at_once_are_turned_away() {
        use std::io::Write;
        let s = setup();
        let limits = Limits { connections: 2, ..Limits::default() };
        let server = PhoneServer::start_with(s.data.clone(), s.accounts.clone(), ("127.0.0.1", 0), limits).unwrap();
        let addr = server.address();
        let _held: Vec<_> = (0..2).map(|_| std::net::TcpStream::connect(addr).unwrap()).collect();
        std::thread::sleep(Duration::from_millis(100));
        let mut c = std::net::TcpStream::connect(addr).unwrap();
        let _ = write!(c, "MKCOL /komikku/ HTTP/1.1\r\nAuthorization: {}\r\n\r\n", s.login(s.me));
        assert_eq!(answer(&mut c), "");
        drop(_held);
        std::thread::sleep(Duration::from_millis(100));
        let mut c = std::net::TcpStream::connect(addr).unwrap();
        write!(c, "MKCOL /komikku/ HTTP/1.1\r\nAuthorization: {}\r\n\r\n", s.login(s.me)).unwrap();
        assert!(answer(&mut c).starts_with("HTTP/1.1 201"));
    }

    /// An upload shorter than it said is refused, and nothing in it is taken.
    #[test]
    fn an_upload_cut_short_is_refused() {
        use std::io::Write;
        let s = setup();
        let server = PhoneServer::start_on(s.data.clone(), s.accounts.clone(), ("127.0.0.1", 0)).unwrap();
        let body = upload(4, 2);
        let mut c = std::net::TcpStream::connect(server.address()).unwrap();
        c.write_all(put_head(&s.login(s.me), body.len() + 10).as_bytes()).unwrap();
        c.write_all(&body).unwrap();
        c.shutdown(std::net::Shutdown::Write).unwrap();
        let r = answer(&mut c);
        assert!(r.starts_with("HTTP/1.1 400"), "{r:?}");
        assert!(server.take_events().is_empty());
        assert_eq!(s.page(s.me), None);
    }

    /// A wrong login's upload isn't kept, but the phone still gets its answer rather than a
    /// broken connection.
    #[test]
    fn a_wrong_logins_upload_gets_its_answer() {
        use std::io::Write;
        let s = setup();
        let server = PhoneServer::start_on(s.data.clone(), s.accounts.clone(), ("127.0.0.1", 0)).unwrap();
        let body = vec![7u8; 4 << 20];
        let mut c = std::net::TcpStream::connect(server.address()).unwrap();
        c.write_all(put_head(&auth("nobody", "wrong"), body.len()).as_bytes()).unwrap();
        c.write_all(&body).unwrap();
        let r = answer(&mut c);
        assert!(r.starts_with("HTTP/1.1 401"), "{r:?}");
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
