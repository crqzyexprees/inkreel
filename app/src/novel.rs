//! EPUB novels (ADR 0005, 0007): opened in the `inkreel-novel` helper, which shows foliate-js in
//! the system web engine. The helper is a separate program so Inkreel starts (and everything but
//! novels works) when WebKitGTK isn't installed.
//!
//! - Pop-out (default): the helper's own window; Inkreel stays usable meanwhile.
//! - Embedded (Linux, opt-in, needs X11/XWayland): the helper's view sits inside Inkreel's window
//!   on the [`Screen::Novel`] screen.
//!
//! Positions (EPUB CFIs) and Reading Time are saved as the helper reports page turns.

use std::{
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

use iced::{
    Alignment, Element, Length, Task,
    futures::SinkExt,
    widget::{button, column, container},
    window,
};
use inkreel_core::{
    local::Kind,
    novel::{FromReader, NovelPosition, ToReader},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    sync::mpsc,
};

use crate::{
    app::{App, Message, Screen},
    ui,
};

/// App setting (this computer): show novels inside the main window (Linux: via XWayland).
pub const EMBED_KEY: &str = "novel_embed";
/// Set at startup: the main window runs on X11 because novels are embedded.
static EMBED: AtomicBool = AtomicBool::new(false);
/// The saved setting (takes effect at the next start).
static EMBED_WANTED: AtomicBool = AtomicBool::new(false);
/// Most Reading Time counted between two page turns.
const MAX_SPENT_MS: u128 = 10 * 60 * 1000;

/// Call first thing in `main`, before any thread starts: with the setting on, Linux runs the
/// main window through XWayland (wry child web views are X11-only); Windows needs nothing extra.
pub fn startup(profiles: &inkreel_core::Profiles) {
    let wanted = profiles.app_setting(EMBED_KEY).ok().flatten().as_deref() == Some("1");
    EMBED_WANTED.store(wanted, Ordering::Relaxed);
    if !wanted {
        return;
    }
    if cfg!(target_os = "linux") {
        if std::env::var_os("DISPLAY").is_none() {
            return;
        }
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            // SAFETY: called at the very start of main, before any other thread exists.
            unsafe { std::env::remove_var("WAYLAND_DISPLAY") };
        }
    } else if !cfg!(windows) {
        // macOS: a view can't sit inside another program's window, so novels open in their own.
        return;
    }
    EMBED.store(true, Ordering::Relaxed);
}

pub fn embedded() -> bool {
    EMBED.load(Ordering::Relaxed)
}

/// Settings: whether novels should open inside the main window from the next start.
pub fn embed_wanted() -> bool {
    EMBED_WANTED.load(Ordering::Relaxed)
}

pub fn set_embed_wanted(profiles: &inkreel_core::Profiles, on: bool) {
    EMBED_WANTED.store(on, Ordering::Relaxed);
    let _ = profiles.set_app_setting(EMBED_KEY, if on { "1" } else { "0" });
}

/// An open novel (one at a time per Profile).
pub struct Open {
    generation: u64,
    pub item_id: i64,
    pub title: String,
    pub embedded: bool,
    pub shown: bool,
    tx: mpsc::UnboundedSender<ToReader>,
    since_save: Instant,
    last: Option<NovelPosition>,
    /// Developer autopilot: an action or snapshot is in flight.
    pub dev_pending: bool,
}

impl Open {
    pub fn send(&self, msg: ToReader) {
        let _ = self.tx.send(msg);
    }
}

/// The embedded reader's screen (also where a novel that can't open explains why).
pub struct State {
    pub back: Box<Screen>,
    pub title: String,
    pub error: Option<Failure>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    /// The web engine isn't installed.
    NoWebEngine(String),
    /// `inkreel-novel` isn't next to Inkreel.
    NoHelper(PathBuf),
    Other(String),
}

#[derive(Clone, Debug)]
pub enum Msg {
    Launch { item_id: i64, xid: Option<u64> },
    Reader(u64, FromReader),
    Exited(u64, Option<Failure>),
    Back,
    Close,
}

fn helper_path() -> PathBuf {
    if let Some(p) = std::env::var_os("INKREEL_NOVEL_READER") {
        return p.into();
    }
    let name = if cfg!(windows) { "inkreel-novel.exe" } else { "inkreel-novel" };
    std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join(name))).unwrap_or_else(|| name.into())
}

/// What to tell the person when the helper stopped before its web engine came up.
fn classify(stderr: &str, code: Option<i32>) -> Failure {
    let missing_lib = stderr.contains("error while loading shared libraries");
    let web = ["webkit2gtk", "javascriptcoregtk", "libsoup-3", "libgtk-3", "WebView2"].iter().any(|l| stderr.contains(l));
    if (missing_lib && web) || stderr.contains("WebView2") {
        return Failure::NoWebEngine(stderr.lines().find(|l| l.contains("error")).unwrap_or(stderr).trim().to_owned());
    }
    let last = stderr.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
    Failure::Other(match (last.is_empty(), code) {
        (false, _) => last.to_owned(),
        (true, Some(c)) => format!("the novel reader stopped (exit code {c})"),
        (true, None) => "the novel reader stopped".to_owned(),
    })
}

fn install_hint() -> &'static str {
    if cfg!(windows) {
        "Install the Microsoft Edge WebView2 Runtime (it comes with Windows 10 and 11), then try again."
    } else if cfg!(target_os = "macos") {
        "Novels are shown with the web engine that comes with macOS (WebKit). Update macOS, then try again."
    } else {
        "Novels are shown with your system's web engine, WebKitGTK 4.1. Install it, then open the book again:\n\
         Fedora: sudo dnf install webkit2gtk4.1\n\
         Ubuntu / Debian: sudo apt install libwebkit2gtk-4.1-0\n\
         Arch: sudo pacman -S webkit2gtk-4.1\n\
         openSUSE: sudo zypper install libwebkit2gtk-4_1-0\n\
         Everything else in Inkreel works without it."
    }
}

/// Run the helper until it exits, forwarding its messages to the app.
fn run(generation: u64, args: Vec<String>, dev: bool, mut rx: mpsc::UnboundedReceiver<ToReader>) -> impl iced::futures::Stream<Item = Message> {
    iced::stream::channel(64, async move |mut out: iced::futures::channel::mpsc::Sender<Message>| {
        let path = helper_path();
        let mut cmd = tokio::process::Command::new(&path);
        cmd.args(&args)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        // Windows: no console window flashes up behind the reader.
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        if dev {
            cmd.env("INKREEL_NOVEL_DEV", "1");
        }
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let f = if e.kind() == std::io::ErrorKind::NotFound { Failure::NoHelper(path) } else { Failure::Other(e.to_string()) };
                let _ = out.send(Message::Novel(Msg::Exited(generation, Some(f)))).await;
                return;
            }
        };
        let (Some(mut stdin), Some(stdout), Some(mut stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take()) else {
            return;
        };
        // Keep only the start of stderr (enough to recognise a missing library).
        let err_text = tokio::spawn(async move {
            let mut buf = Vec::new();
            let _ = (&mut stderr).take(16 * 1024).read_to_end(&mut buf).await;
            let _ = tokio::io::copy(&mut stderr, &mut tokio::io::sink()).await;
            String::from_utf8_lossy(&buf).into_owned()
        });
        let mut lines = BufReader::new(stdout).lines();
        let mut ready = false;
        // What the helper itself said went wrong before its web engine came up (on Windows it
        // has no stderr to say it on).
        let mut said: Option<String> = None;
        loop {
            tokio::select! {
                line = lines.next_line() => match line {
                    Ok(Some(l)) => match serde_json::from_str::<FromReader>(&l) {
                        Ok(m) => {
                            ready |= m == FromReader::Ready;
                            if !ready && let FromReader::Error { message } = &m {
                                said = Some(message.clone());
                            }
                            if out.send(Message::Novel(Msg::Reader(generation, m))).await.is_err() {
                                return;
                            }
                        }
                        Err(e) => tracing::warn!("novel reader said something odd: {e}"),
                    },
                    _ => break,
                },
                msg = rx.recv() => match msg {
                    Some(m) => {
                        let Ok(mut line) = serde_json::to_string(&m) else { continue };
                        line.push('\n');
                        if stdin.write_all(line.as_bytes()).await.is_err() || stdin.flush().await.is_err() {
                            break;
                        }
                    }
                    // The app let go of this novel: stop the helper (kill_on_drop).
                    None => return,
                },
            }
        }
        let status = child.wait().await.ok();
        let stderr = err_text.await.unwrap_or_default();
        let failure = (!ready).then(|| {
            let text = match &said {
                Some(said) => format!("{stderr}\n{said}"),
                None => stderr.clone(),
            };
            classify(&text, status.and_then(|s| s.code()))
        });
        if !stderr.trim().is_empty() {
            tracing::debug!("novel reader stderr: {stderr}");
        }
        let _ = out.send(Message::Novel(Msg::Exited(generation, failure))).await;
    })
}

impl App {
    /// Open a Local Library EPUB novel.
    pub fn open_novel(&mut self, item_id: i64) -> Task<Message> {
        if let Some(s) = &mut self.session
            && let Some(old) = s.novel.take()
        {
            // One novel at a time: the old one saves its place and closes.
            old.send(ToReader::Close);
        }
        if embedded() {
            let Some(id) = self.window_id else { return Task::none() };
            return window::run(id, |w| x11_id(w)).map(move |xid| Message::Novel(Msg::Launch { item_id, xid }));
        }
        Task::done(Message::Novel(Msg::Launch { item_id, xid: None }))
    }

    pub fn update_novel(&mut self, msg: Msg) -> Task<Message> {
        match msg {
            Msg::Launch { item_id, xid } => self.launch_novel(item_id, xid),
            Msg::Reader(generation, m) => {
                let window = self.window;
                let Some(s) = &mut self.session else { return Task::none() };
                let Some(open) = s.novel.as_mut().filter(|o| o.generation == generation) else { return Task::none() };
                let mut toast = None;
                match m {
                    FromReader::Ready => {
                        if open.embedded {
                            return self.send_bounds(window);
                        }
                    }
                    FromReader::Opened { title } => {
                        open.shown = true;
                        open.since_save = Instant::now();
                        if !open.embedded {
                            toast = Some(Ok(format!("“{title}” opened in its own window")));
                        }
                        open.title = title;
                    }
                    FromReader::Position { cfi, fraction, at_end, .. } => {
                        let spent = open.since_save.elapsed().as_millis().min(MAX_SPENT_MS) as i64;
                        open.since_save = Instant::now();
                        let pos = NovelPosition { cfi, fraction };
                        let _ = s.store.record_novel_progress(open.item_id, &pos, at_end, spent);
                        open.last = Some(pos);
                        self.refresh_local_views();
                    }
                    FromReader::Settings { settings } => {
                        let _ = s.store.set_novel_settings(&settings);
                    }
                    FromReader::Error { message } => toast = Some(Err(message)),
                    FromReader::Closed => {}
                    FromReader::DevDone { info } => {
                        tracing::info!("novel reader: {info}");
                        open.dev_pending = false;
                    }
                }
                match toast {
                    Some(Ok(t)) => self.toast(t),
                    Some(Err(e)) => self.error(e),
                    None => {}
                }
                Task::none()
            }
            Msg::Exited(generation, failure) => {
                let Some(s) = &mut self.session else { return Task::none() };
                let Some(open) = s.novel.take_if(|o| o.generation == generation) else {
                    // An older reader that was replaced; only its errors matter now.
                    return Task::none();
                };
                // Time since the last page turn counts too.
                if let Some(pos) = &open.last {
                    let spent = open.since_save.elapsed().as_millis().min(MAX_SPENT_MS) as i64;
                    let _ = s.store.record_novel_progress(open.item_id, pos, false, spent);
                }
                match failure {
                    Some(f) => {
                        tracing::warn!("novel reader failed: {f:?}");
                        let back = match std::mem::replace(&mut self.screen, Screen::Library(Default::default())) {
                            Screen::Novel(n) => n.back,
                            other => Box::new(other),
                        };
                        self.screen = Screen::Novel(State { back, title: open.title, error: Some(f) });
                    }
                    None => {
                        if matches!(self.screen, Screen::Novel(_)) {
                            return self.update_novel(Msg::Back);
                        }
                    }
                }
                self.refresh_local_views();
                Task::none()
            }
            Msg::Close => {
                if let Some(open) = self.session.as_ref().and_then(|s| s.novel.as_ref()) {
                    open.send(ToReader::Close);
                }
                Task::none()
            }
            Msg::Back => {
                if let Some(open) = self.session.as_ref().and_then(|s| s.novel.as_ref()).filter(|o| o.embedded) {
                    open.send(ToReader::Close);
                }
                if let Screen::Novel(_) = self.screen {
                    let Screen::Novel(n) = std::mem::replace(&mut self.screen, Screen::Library(Default::default())) else { unreachable!() };
                    self.screen = *n.back;
                    self.refresh_local_views();
                }
                Task::none()
            }
        }
    }

    fn launch_novel(&mut self, item_id: i64, xid: Option<u64>) -> Task<Message> {
        let dev = self.autopilot.is_some();
        let Some(s) = &mut self.session else { return Task::none() };
        let Ok(Some(item)) = s.store.local_item(item_id) else { return Task::none() };
        if item.kind != Kind::Epub {
            return Task::none();
        }
        let embedded = embedded() && xid.is_some();
        let cfi = s.store.novel_position(&item.fingerprint).ok().flatten().map(|p| p.cfi);
        let (tx, rx) = mpsc::unbounded_channel();
        let _ = tx.send(ToReader::Open {
            path: item.path.to_string_lossy().into_owned(),
            title: item.title.clone(),
            cfi,
            settings: s.store.novel_settings(),
        });
        let generation = rand_generation();
        s.novel = Some(Open {
            generation,
            item_id,
            title: item.title.clone(),
            embedded,
            shown: false,
            tx,
            since_save: Instant::now(),
            last: None,
            dev_pending: false,
        });
        if embedded {
            let back = Box::new(std::mem::replace(&mut self.screen, Screen::Library(Default::default())));
            self.screen = Screen::Novel(State { back, title: item.title.clone(), error: None });
        }
        let args = match xid.filter(|_| embedded) {
            Some(x) => vec!["--embed".to_owned(), x.to_string()],
            None => Vec::new(),
        };
        Task::run(run(generation, args, dev, rx), |m| m)
    }

    /// Embedded: cover the whole window (in physical pixels).
    pub fn send_bounds(&self, size: iced::Size) -> Task<Message> {
        let Some(open) = self.session.as_ref().and_then(|s| s.novel.as_ref()).filter(|o| o.embedded) else { return Task::none() };
        let Some(id) = self.window_id else { return Task::none() };
        let tx = open.tx.clone();
        window::scale_factor(id).then(move |scale| {
            let _ = tx.send(ToReader::Bounds {
                x: 0,
                y: 0,
                width: (size.width * scale).round() as u32,
                height: (size.height * scale).round() as u32,
            });
            Task::none()
        })
    }

    /// Keys reach Inkreel's window (not the web view) in embedded mode when the pointer is
    /// outside it; pass the reading keys on.
    pub fn novel_key(&mut self, key: &iced::keyboard::Key) -> Task<Message> {
        use iced::keyboard::{Key, key::Named};
        let name = match key {
            Key::Named(Named::ArrowLeft) => "ArrowLeft",
            Key::Named(Named::ArrowRight) => "ArrowRight",
            Key::Named(Named::ArrowUp) => "ArrowUp",
            Key::Named(Named::ArrowDown) => "ArrowDown",
            Key::Named(Named::PageUp) => "PageUp",
            Key::Named(Named::PageDown) => "PageDown",
            Key::Named(Named::Space) => " ",
            Key::Named(Named::Escape) => "Escape",
            _ => return Task::none(),
        };
        match self.session.as_ref().and_then(|s| s.novel.as_ref()) {
            Some(open) => open.send(ToReader::Key { key: name.into() }),
            None if name == "Escape" => return self.update_novel(Msg::Back),
            None => {}
        }
        Task::none()
    }

    /// Progress changed: keep the Local tab / Home showing it.
    fn refresh_local_views(&mut self) {
        let Some(s) = &self.session else { return };
        match &mut self.screen {
            Screen::Local(st) => st.reload(&s.store),
            Screen::Home(_) => {
                let library = s.library.clone();
                self.screen = Screen::Home(crate::screens::home::State::load(&s.store, &library));
            }
            _ => {}
        }
    }
}

fn rand_generation() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    h.finish()
}

// `c_ulong` is only 32-bit on some targets, so the conversion isn't useless everywhere.
#[allow(clippy::useless_conversion)]
fn x11_id(w: &dyn window::Window) -> Option<u64> {
    use raw_window_handle::RawWindowHandle;
    match w.window_handle().ok()?.as_raw() {
        RawWindowHandle::Xlib(h) => Some(u64::from(h.window)),
        RawWindowHandle::Xcb(h) => Some(u64::from(h.window.get())),
        // Windows: the main window's HWND; the helper's web view becomes its child window.
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as u64),
        _ => None,
    }
}

pub fn view<'a>(state: &'a State) -> Element<'a, Message> {
    let body: Element<'a, Message> = match &state.error {
        None => column![
            ui::text(format!("Opening “{}”…", state.title)).size(18),
            button(ui::text("Close").size(14)).on_press(Message::Novel(Msg::Back)).style(ui::secondary),
        ]
        .spacing(14)
        .align_x(Alignment::Center)
        .into(),
        Some(f) => {
            let (headline, detail): (&str, String) = match f {
                Failure::NoWebEngine(e) => ("The novel reader needs a web engine", format!("{}\n\n({e})", install_hint())),
                Failure::NoHelper(p) => (
                    "The novel reader isn't installed",
                    format!(
                        "Inkreel looked for it at {}. Reinstall Inkreel, or when building from source run `cargo build --workspace`.",
                        p.display()
                    ),
                ),
                Failure::Other(e) => ("This novel couldn't be opened", e.clone()),
            };
            ui::card(
                column![
                    ui::text(headline).size(20),
                    ui::muted(format!("“{}”", state.title)),
                    ui::text(detail).size(14),
                    button(ui::text("Back").size(14)).on_press(Message::Novel(Msg::Back)).style(ui::primary),
                ]
                .spacing(12)
                .max_width(640),
            )
            .into()
        }
    };
    container(body).width(Length::Fill).height(Length::Fill).align_x(Alignment::Center).align_y(Alignment::Center).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_webkit_is_recognised() {
        let e = "./inkreel-novel: error while loading shared libraries: libwebkit2gtk-4.1.so.0: cannot open shared object file: No such file or directory";
        assert!(matches!(classify(e, Some(127)), Failure::NoWebEngine(_)));
        assert_eq!(classify("", Some(3)), Failure::Other("the novel reader stopped (exit code 3)".into()));
        // Windows without the WebView2 runtime: the helper's own message (seen under Wine).
        let w = "\nThe web engine didn't start: WebView2 error: WindowsError(Error { code: HRESULT(0x80070002), message: \"File not found.\" })";
        assert!(matches!(classify(w, Some(1)), Failure::NoWebEngine(_)));
        assert!(matches!(classify("Gtk-WARNING: cannot open display", Some(1)), Failure::Other(_)));
    }
}
