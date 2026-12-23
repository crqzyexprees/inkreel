//! `inkreel-novel`: shows one EPUB novel with foliate-js in the system web engine (ADR 0005, 0007).
//!
//! Inkreel starts this program when a novel is opened and talks to it over stdin/stdout, one JSON
//! message per line ([`inkreel_core::novel`]). It is a separate executable so that Inkreel itself
//! never links WebKitGTK: without it installed, only this program fails to start.
//!
//! - Default: its own window (native Wayland on Linux).
//! - `--embed <window id>`: a child window inside Inkreel's own. The id is an X11 window id on
//!   Linux (X11/XWayland only) and an HWND on Windows. macOS has no such thing across programs,
//!   so novels always get their own window there.
//!
//! Book content is untrusted. The page's CSP stops book scripts and any loading from outside
//! `inkreel:`/`blob:`/`data:`, all HTTP goes to a dead proxy, navigation is limited to our own
//! scheme, and the page may only send the few messages in [`PageMsg`], which are checked here.

// A release build on Windows is a window program: no console opens with it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod assets;

use std::{
    borrow::Cow,
    io::{BufRead, Write},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use inkreel_core::novel::{FromReader, MAX_CFI, NovelSettings, ToReader};
use serde::Deserialize;
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::{Window, WindowBuilder},
};
use wry::{
    NewWindowResponse, ProxyConfig, ProxyEndpoint, WebView, WebViewBuilder,
    http::{Request, Response, StatusCode, header},
};

const START_URL: &str = "inkreel://app/reader.html";
/// Biggest message accepted from the page.
const MAX_PAGE_MSG: usize = 64 * 1024;

enum UserEvent {
    Host(ToReader),
    /// stdin closed: Inkreel is gone.
    HostGone,
    /// A message from the reader page (unchecked JSON).
    Page(String),
}

/// What the reader page may say. Anything else is dropped.
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum PageMsg {
    Ready,
    Opened { title: String },
    Position { cfi: String, fraction: f64, at_end: bool, chapter: Option<String> },
    Settings { settings: NovelSettings },
    /// An external link the person clicked.
    Link { url: String },
    Error { message: String },
    Close,
    DevDone { info: String },
    /// Developer autopilot only: resize the reader's own window (to check layouts by width).
    DevResize { width: f64, height: f64 },
}

fn send(msg: &FromReader) {
    let mut out = std::io::stdout().lock();
    if let Ok(line) = serde_json::to_string(msg) {
        let _ = writeln!(out, "{line}");
        let _ = out.flush();
    }
}

fn clip(s: String, max: usize) -> String {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_owned()
}

/// Only plain web and mail links leave the reader, and only to the system's own handler.
fn external_ok(url: &str) -> bool {
    let ok_scheme = ["http://", "https://", "mailto:"].iter().any(|s| url.get(..s.len()).is_some_and(|p| p.eq_ignore_ascii_case(s)));
    ok_scheme && url.len() <= 2048 && !url.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn open_external(url: &str) {
    if external_ok(url) {
        let _ = open::that_detached(url);
    }
}

/// Where the web view may go: our own pages and the sections foliate-js makes from the book.
fn allowed_navigation(url: &str) -> bool {
    url.starts_with("inkreel://app/") || url.starts_with("blob:inkreel://app/") || url == "about:blank" || url == "about:srcdoc"
}

fn serve(req: &Request<Vec<u8>>, book: &Mutex<Option<PathBuf>>) -> Response<Cow<'static, [u8]>> {
    let not_found = || Response::builder().status(StatusCode::NOT_FOUND).body(Cow::Borrowed(&b""[..])).unwrap();
    let uri = req.uri();
    if uri.host() != Some("app") {
        return not_found();
    }
    let path = uri.path().trim_start_matches('/');
    let (mime, body): (&str, Cow<'static, [u8]>) = if path == "book" {
        let Some(p) = book.lock().unwrap().clone() else { return not_found() };
        match std::fs::read(&p) {
            Ok(bytes) => ("application/epub+zip", Cow::Owned(bytes)),
            Err(_) => return not_found(),
        }
    } else {
        match assets::get(path) {
            Some((mime, bytes)) => (mime, Cow::Borrowed(bytes)),
            None => return not_found(),
        }
    };
    Response::builder()
        .header(header::CONTENT_TYPE, mime)
        .header(header::CACHE_CONTROL, "no-store")
        .header("Content-Security-Policy", assets::CSP)
        .header("X-Content-Type-Options", "nosniff")
        .body(body)
        .unwrap()
}

/// Inkreel's X11 window, which the embedded reader sits inside.
#[cfg(target_os = "linux")]
struct ForeignX11(u64);

#[cfg(target_os = "linux")]
impl wry::raw_window_handle::HasWindowHandle for ForeignX11 {
    fn window_handle(&self) -> Result<wry::raw_window_handle::WindowHandle<'_>, wry::raw_window_handle::HandleError> {
        use wry::raw_window_handle::{RawWindowHandle, WindowHandle, XlibWindowHandle};
        let raw = RawWindowHandle::Xlib(XlibWindowHandle::new(self.0 as _));
        // SAFETY: the id names a window owned by our parent process, which outlives us (we exit
        // when its pipe closes); X11 ids are valid across processes.
        Ok(unsafe { WindowHandle::borrow_raw(raw) })
    }
}

/// Inkreel's window on Windows (an HWND), which the embedded reader sits inside.
#[cfg(windows)]
struct ForeignHwnd(std::num::NonZeroIsize);

#[cfg(windows)]
impl wry::raw_window_handle::HasWindowHandle for ForeignHwnd {
    fn window_handle(&self) -> Result<wry::raw_window_handle::WindowHandle<'_>, wry::raw_window_handle::HandleError> {
        use wry::raw_window_handle::{RawWindowHandle, Win32WindowHandle, WindowHandle};
        let raw = RawWindowHandle::Win32(Win32WindowHandle::new(self.0));
        // SAFETY: the HWND belongs to our parent process, which outlives us (we exit when its
        // pipe closes); HWNDs are valid across processes and a child window may have a parent
        // in another process.
        Ok(unsafe { WindowHandle::borrow_raw(raw) })
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let embed: Option<u64> = args.iter().position(|a| a == "--embed").and_then(|i| args.get(i + 1)).and_then(|s| s.parse().ok());
    let dev = std::env::var("INKREEL_NOVEL_DEV").as_deref() == Ok("1");
    #[cfg(target_os = "linux")]
    if embed.is_some() {
        // SAFETY: still single-threaded; GTK hasn't started yet.
        unsafe { std::env::set_var("GDK_BACKEND", "x11") };
    }

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    {
        let proxy = proxy.clone();
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines() {
                let Ok(line) = line else { break };
                match serde_json::from_str::<ToReader>(&line) {
                    Ok(msg) => {
                        if proxy.send_event(UserEvent::Host(msg)).is_err() {
                            return;
                        }
                    }
                    Err(e) => eprintln!("inkreel-novel: ignoring a message from Inkreel: {e}"),
                }
            }
            let _ = proxy.send_event(UserEvent::HostGone);
        });
    }

    let window: Option<Window> = match embed {
        Some(_) => None,
        None => match WindowBuilder::new()
            .with_title("Inkreel")
            .with_inner_size(LogicalSize::new(860.0, 1000.0))
            .with_min_inner_size(LogicalSize::new(360.0, 400.0))
            .build(&event_loop)
        {
            Ok(w) => Some(w),
            Err(e) => {
                send(&FromReader::Error { message: format!("Couldn't open the reader window: {e}") });
                std::process::exit(1);
            }
        },
    };

    let book: Arc<Mutex<Option<PathBuf>>> = Arc::default();
    let book_for_protocol = book.clone();
    let ipc_proxy = proxy.clone();
    let builder = WebViewBuilder::new()
        .with_custom_protocol("inkreel".into(), move |_id, req| serve(&req, &book_for_protocol))
        .with_url(START_URL)
        .with_ipc_handler(move |req: Request<String>| {
            let _ = ipc_proxy.send_event(UserEvent::Page(req.into_body()));
        })
        .with_navigation_handler(|url| allowed_navigation(&url))
        // Links are opened by the page's own click handler (checked in `open_external`); nothing
        // else may open windows.
        .with_new_window_req_handler(|_url, _features| NewWindowResponse::Deny)
        // Belt and braces after the CSP: any HTTP(S) the engine still tries goes nowhere.
        .with_proxy_config(ProxyConfig::Http(ProxyEndpoint { host: "127.0.0.1".into(), port: "9".into() }))
        .with_incognito(true)
        .with_devtools(dev)
        .with_hotkeys_zoom(false)
        .with_focused(true);

    let built = build(builder, window.as_ref(), embed);
    let webview = match built {
        Ok(w) => w,
        Err(e) => {
            send(&FromReader::Error { message: format!("The web engine didn't start: {e}") });
            std::process::exit(1);
        }
    };
    send(&FromReader::Ready);

    let mut pending_open: Option<serde_json::Value> = None;
    let mut page_ready = false;
    let mut closing: Option<Instant> = None;

    event_loop.run(move |event, _target, control_flow| {
        *control_flow = match closing {
            Some(deadline) if Instant::now() >= deadline => {
                // The page didn't answer in time; its last position was already sent.
                send(&FromReader::Closed);
                ControlFlow::Exit
            }
            Some(deadline) => ControlFlow::WaitUntil(deadline),
            None => ControlFlow::Wait,
        };
        let eval = |js: String| {
            let _ = webview.evaluate_script(&js);
        };
        let call = |f: &str, arg: &serde_json::Value| format!("window.inkreel && inkreel.{f}({arg})");
        let mut begin_close = |control_flow: &mut ControlFlow| {
            if closing.is_none() {
                let deadline = Instant::now() + Duration::from_millis(1500);
                closing = Some(deadline);
                *control_flow = ControlFlow::WaitUntil(deadline);
                if page_ready {
                    eval("window.inkreel && inkreel.close()".into());
                }
            }
        };
        match event {
            Event::UserEvent(UserEvent::Host(msg)) => match msg {
                ToReader::Open { path, title, cfi, settings } => {
                    *book.lock().unwrap() = Some(PathBuf::from(path));
                    if let Some(w) = &window {
                        w.set_title(&format!("{title} — Inkreel"));
                    }
                    let open = serde_json::json!({ "title": title, "cfi": cfi, "settings": settings.sanitized(), "dev": dev });
                    if page_ready {
                        eval(call("open", &open));
                    } else {
                        pending_open = Some(open);
                    }
                }
                ToReader::Key { key } => {
                    const KEYS: [&str; 8] = ["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "PageUp", "PageDown", " ", "Escape"];
                    if KEYS.contains(&key.as_str()) {
                        eval(call("key", &serde_json::Value::String(key)));
                    }
                }
                ToReader::Bounds { x, y, width, height } => {
                    let _ = webview.set_bounds(wry::Rect {
                        position: wry::dpi::PhysicalPosition::new(x, y).into(),
                        size: wry::dpi::PhysicalSize::new(width.max(1), height.max(1)).into(),
                    });
                }
                ToReader::Visible { visible } => {
                    let _ = webview.set_visible(visible);
                }
                ToReader::Focus => {
                    if let Some(w) = &window {
                        w.set_focus();
                    }
                    let _ = webview.focus();
                }
                ToReader::Close => begin_close(control_flow),
                ToReader::Dev { action } if dev => eval(call("dev", &serde_json::Value::String(action))),
                ToReader::Snapshot { path } if dev => snapshot(&webview, path),
                ToReader::Dev { .. } | ToReader::Snapshot { .. } => {}
            },
            Event::UserEvent(UserEvent::HostGone) => *control_flow = ControlFlow::Exit,
            Event::UserEvent(UserEvent::Page(raw)) => {
                if raw.len() > MAX_PAGE_MSG {
                    return;
                }
                let msg = match serde_json::from_str::<PageMsg>(&raw) {
                    Ok(m) => m,
                    Err(e) => {
                        eprintln!("inkreel-novel: ignoring a message from the page: {e}");
                        return;
                    }
                };
                match msg {
                    PageMsg::Ready => {
                        page_ready = true;
                        if let Some(open) = pending_open.take() {
                            eval(call("open", &open));
                        }
                    }
                    PageMsg::Opened { title } => send(&FromReader::Opened { title: clip(title, 300) }),
                    PageMsg::Position { cfi, fraction, at_end, chapter } => {
                        if cfi.len() <= MAX_CFI && cfi.starts_with("epubcfi(") && fraction.is_finite() {
                            send(&FromReader::Position {
                                cfi,
                                fraction: fraction.clamp(0.0, 1.0),
                                at_end,
                                chapter: chapter.map(|c| clip(c, 300)),
                            });
                        }
                    }
                    PageMsg::Settings { settings } => send(&FromReader::Settings { settings: settings.sanitized() }),
                    PageMsg::Link { url } => open_external(&url),
                    PageMsg::Error { message } => send(&FromReader::Error { message: clip(message, 500) }),
                    PageMsg::Close => {
                        send(&FromReader::Closed);
                        *control_flow = ControlFlow::Exit;
                    }
                    PageMsg::DevDone { info } if dev => send(&FromReader::DevDone { info: clip(info, 4000) }),
                    PageMsg::DevDone { .. } => {}
                    PageMsg::DevResize { width, height } if dev => {
                        if let Some(w) = window.as_ref() {
                            w.set_inner_size(LogicalSize::new(width.clamp(360.0, 4000.0), height.clamp(400.0, 4000.0)));
                        }
                    }
                    PageMsg::DevResize { .. } => {}
                }
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => begin_close(control_flow),
            _ => {}
        }
    });
}

#[cfg(target_os = "linux")]
fn build(builder: WebViewBuilder, window: Option<&Window>, embed: Option<u64>) -> wry::Result<WebView> {
    use tao::platform::unix::WindowExtUnix;
    use wry::WebViewBuilderExtUnix;
    match (window, embed) {
        (Some(w), _) => builder.build_gtk(w.default_vbox().expect("tao windows have a default box")),
        (None, Some(xid)) => builder
            .with_bounds(wry::Rect {
                position: wry::dpi::PhysicalPosition::new(0, 0).into(),
                size: wry::dpi::PhysicalSize::new(1, 1).into(),
            })
            .build_as_child(&ForeignX11(xid)),
        (None, None) => unreachable!("either a window or a parent"),
    }
}

#[cfg(windows)]
fn build(builder: WebViewBuilder, window: Option<&Window>, embed: Option<u64>) -> wry::Result<WebView> {
    match (window, embed) {
        (Some(w), _) => builder.build(w),
        (None, Some(hwnd)) => {
            let hwnd = std::num::NonZeroIsize::new(hwnd as isize).ok_or(wry::Error::UnsupportedWindowHandle)?;
            builder
                .with_bounds(wry::Rect {
                    position: wry::dpi::PhysicalPosition::new(0, 0).into(),
                    size: wry::dpi::PhysicalSize::new(1, 1).into(),
                })
                .build_as_child(&ForeignHwnd(hwnd))
        }
        (None, None) => unreachable!("either a window or a parent"),
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
fn build(builder: WebViewBuilder, window: Option<&Window>, _embed: Option<u64>) -> wry::Result<WebView> {
    // macOS: always the reader's own window (Inkreel never passes `--embed` there).
    builder.build(window.ok_or(wry::Error::UnsupportedWindowHandle)?)
}

/// Developer autopilot: save what the reader shows as a PNG.
#[cfg(target_os = "linux")]
fn snapshot(webview: &WebView, path: String) {
    use webkit2gtk::{SnapshotOptions, SnapshotRegion, WebViewExt};
    use wry::WebViewExtUnix;
    webview.webview().snapshot(SnapshotRegion::Visible, SnapshotOptions::NONE, None::<&webkit2gtk::gio::Cancellable>, move |r| {
        let info = match r {
            Ok(surface) => match std::fs::File::create(&path).map_err(|e| e.to_string()).and_then(|mut f| surface.write_to_png(&mut f).map_err(|e| e.to_string())) {
                Ok(()) => format!("saved {path}"),
                Err(e) => format!("snapshot failed: {e}"),
            },
            Err(e) => format!("snapshot failed: {e}"),
        };
        send(&FromReader::DevDone { info });
    });
}

#[cfg(not(target_os = "linux"))]
fn snapshot(_webview: &WebView, _path: String) {
    send(&FromReader::DevDone { info: "snapshots are Linux-only".into() });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_pages_and_book_sections_load() {
        assert!(allowed_navigation("inkreel://app/reader.html"));
        assert!(allowed_navigation("blob:inkreel://app/5d1c-…"));
        assert!(!allowed_navigation("https://example.com/"));
        assert!(!allowed_navigation("inkreel://evil/reader.html"));
        assert!(!allowed_navigation("file:///etc/passwd"));
        assert!(!allowed_navigation("blob:https://example.com/x"));
    }

    #[test]
    fn only_web_and_mail_links_open_outside() {
        assert!(external_ok("https://standardebooks.org/"));
        assert!(external_ok("mailto:someone@example.com"));
        assert!(!external_ok("file:///etc/passwd"));
        assert!(!external_ok("javascript:alert(1)"));
        assert!(!external_ok("inkreel://app/book"));
        assert!(!external_ok("https://example.com/\n--flag"));
        assert!(!external_ok("smb://host/share"));
    }

    #[test]
    fn page_csp_matches_the_header() {
        let html = std::str::from_utf8(assets::get("reader.html").unwrap().1).unwrap();
        let meta = html.split("Content-Security-Policy\" content=\"").nth(1).and_then(|s| s.split('"').next()).unwrap();
        let norm = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
        assert_eq!(norm(meta), norm(assets::CSP));
    }

    #[test]
    fn page_messages_are_a_closed_set() {
        assert!(serde_json::from_str::<PageMsg>(r#"{"type":"close"}"#).is_ok());
        assert!(serde_json::from_str::<PageMsg>(r#"{"type":"run","cmd":"rm"}"#).is_err());
        assert!(serde_json::from_str::<PageMsg>(r#"{"type":"position","cfi":1}"#).is_err());
    }

    #[test]
    fn serves_assets_with_csp_and_nothing_else() {
        let book = Mutex::new(None);
        let get = |u: &str| serve(&Request::builder().uri(u).body(Vec::new()).unwrap(), &book);
        let r = get("inkreel://app/reader.html");
        assert_eq!(r.status(), StatusCode::OK);
        assert!(r.headers()["Content-Security-Policy"].to_str().unwrap().contains("script-src 'self'"));
        assert_eq!(get("inkreel://app/../Cargo.toml").status(), StatusCode::NOT_FOUND);
        assert_eq!(get("inkreel://app/book").status(), StatusCode::NOT_FOUND);
        assert_eq!(get("inkreel://other/reader.html").status(), StatusCode::NOT_FOUND);
    }
}
