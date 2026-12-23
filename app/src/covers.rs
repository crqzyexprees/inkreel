//! Cover thumbnails: cached on disk per Profile, fetched directly from the Source's CDN when
//! possible (no JVM needed), otherwise through the runner (which sends the Source's headers).

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};

use iced::widget::image::Handle;
use tokio::sync::oneshot;

use crate::runner_handle::RunnerHandle;

/// Covers are stored downscaled to this width.
const COVER_WIDTH: u32 = 320;

/// Covers fetched through the runner, per Source, at the same time. Extensions rate-limit every
/// request their Source makes, covers included (Comic Asura: one per 2 s), so asking for a whole
/// screen at once only builds a queue inside the runner that nothing can jump, not even the
/// Source's own search, and where the last covers run out of time.
const RUNNER_TURNS_PER_SOURCE: usize = 2;

/// How long one cover may take once it is actually being fetched (waiting for a turn is free).
const RUNNER_TIMEOUT: Duration = Duration::from_secs(30);

/// Shared HTTP clients, so covers and icons reuse connections, TLS sessions and DNS lookups
/// instead of paying for a new handshake per image.
static COVER_HTTP: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Safari/537.36")
        .timeout(Duration::from_secs(15))
        .connect_timeout(Duration::from_secs(10))
        .build()
        .unwrap_or_default()
});

static ICON_HTTP: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .user_agent("Inkreel")
        .timeout(Duration::from_secs(15))
        .connect_timeout(Duration::from_secs(10))
        .build()
        .unwrap_or_default()
});

#[derive(Clone, Debug)]
pub struct CoverRequest {
    pub cache_file: PathBuf,
    pub thumbnail_url: Option<String>,
    pub source: i64,
    pub url: String,
    pub title: String,
    /// The runner's own id, when we already know it (Browse results).
    pub runner_id: Option<i64>,
    /// A cover the person picked (Edit info): where its picture is kept, and its web address
    /// if it has one. When it can't be shown, the Source's cover is.
    pub custom: Option<(PathBuf, Option<String>)>,
}

/// A picture to use as a cover (Edit info).
#[derive(Clone, Debug)]
pub enum CustomSource {
    File(PathBuf),
    Url(String),
}

/// Read or fetch a picture for [`CoverRequest::custom`], shrunk like every cover (JPEG). The
/// error is worded for the person.
pub async fn custom_picture(from: CustomSource) -> Result<Vec<u8>, String> {
    let raw = match from {
        CustomSource::File(path) => tokio::fs::read(&path).await.map_err(|e| format!("Couldn't open that file: {e}"))?,
        CustomSource::Url(url) => {
            if !url.starts_with("https://") && !url.starts_with("http://") {
                return Err("That isn't a web address (it should start with https://)".to_owned());
            }
            let answer = COVER_HTTP.get(&url).send().await.and_then(|r| r.error_for_status());
            let read = async { answer?.bytes().await };
            read.await.map_err(|e| match e.status() {
                Some(code) => format!("That address answered {code}"),
                None => "Couldn't reach that address".to_owned(),
            })?.to_vec()
        }
    };
    tokio::task::spawn_blocking(move || shrink(&raw))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|_| "That isn't a picture Inkreel can read".to_owned())
}

/// A cover that doesn't need the Source: the one the person picked, else one cached earlier.
async fn on_hand(req: &CoverRequest) -> Option<Handle> {
    if let Some((kept, url)) = &req.custom {
        if let Ok(bytes) = tokio::fs::read(kept).await {
            return Some(Handle::from_bytes(bytes));
        }
        if let Some(url) = url {
            match custom_picture(CustomSource::Url(url.clone())).await {
                Ok(small) => {
                    crate::pages::write_atomic(kept, &small).await;
                    return Some(Handle::from_bytes(small));
                }
                Err(e) => tracing::debug!(url, "picked cover: {e}; showing the Source's"),
            }
        }
    }
    tokio::fs::read(&req.cache_file).await.ok().map(Handle::from_bytes)
}

pub async fn load(req: CoverRequest, runner: RunnerHandle) -> Result<Handle, String> {
    if let Some(cover) = on_hand(&req).await {
        return Ok(cover);
    }
    let raw = match direct(&req).await {
        Some(raw) => raw,
        None => {
            // Wait for a turn with this Source, then give the fetch itself a deadline.
            let asked = Instant::now();
            let _turn = gate(req.source).turn().await;
            let started = Instant::now();
            let raw = tokio::time::timeout(RUNNER_TIMEOUT, via_runner(&req, &runner))
                .await
                .unwrap_or_else(|_| Err("cover took too long".to_owned()));
            tracing::debug!(
                source = req.source,
                runner_id = ?req.runner_id,
                queued_ms = (started - asked).as_millis() as u64,
                fetch_ms = started.elapsed().as_millis() as u64,
                error = ?raw.as_ref().err(),
                "runner cover"
            );
            raw?
        }
    };
    let small = tokio::task::spawn_blocking(move || shrink(&raw)).await.map_err(|e| e.to_string())??;
    crate::pages::write_atomic(&req.cache_file, &small).await;
    Ok(Handle::from_bytes(small))
}

async fn direct(req: &CoverRequest) -> Option<Vec<u8>> {
    let url = req.thumbnail_url.as_deref().filter(|u| u.starts_with("http"))?;
    let resp = COVER_HTTP.get(url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let bytes = resp.bytes().await.ok()?.to_vec();
    image::guess_format(&bytes).ok().map(|_| bytes)
}

async fn via_runner(req: &CoverRequest, runner: &RunnerHandle) -> Result<Vec<u8>, String> {
    let client = runner.client().await?;
    let id = match req.runner_id {
        Some(id) => id,
        None => client.resolve_manga(req.source, &req.url, &req.title).await.map_err(|e| e.to_string())?.id,
    };
    client.thumbnail(id).await.map_err(|e| e.to_string())
}

/// The turn-taking for one Source's runner covers.
fn gate(source: i64) -> Arc<Gate> {
    static GATES: LazyLock<Mutex<HashMap<i64, Arc<Gate>>>> = LazyLock::new(Default::default);
    let mut gates = GATES.lock().unwrap_or_else(|e| e.into_inner());
    gates.entry(source).or_insert_with(|| Arc::new(Gate::new(RUNNER_TURNS_PER_SOURCE))).clone()
}

/// Lets `limit` holders through at a time; the most recent waiter goes next, because the newest
/// cover requests are the ones on screen now (older ones may belong to a list already left).
struct Gate {
    limit: usize,
    state: Mutex<GateState>,
}

#[derive(Default)]
struct GateState {
    busy: usize,
    waiting: Vec<oneshot::Sender<Turn>>,
}

/// A turn through a [`Gate`]; dropping it hands the turn on.
struct Turn(Option<Arc<Gate>>);

impl Gate {
    fn new(limit: usize) -> Self {
        Self { limit, state: Mutex::default() }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, GateState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    async fn turn(self: Arc<Self>) -> Turn {
        let rx = {
            let mut st = self.lock();
            if st.busy < self.limit {
                st.busy += 1;
                return Turn(Some(self.clone()));
            }
            let (tx, rx) = oneshot::channel();
            st.waiting.push(tx);
            rx
        };
        // A waiting sender is only dropped by sending on it (`Turn::drop`), so this succeeds. A
        // turn sent to a waiter that has since given up is dropped with it, which hands it on.
        rx.await.unwrap_or(Turn(None))
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let Some(gate) = self.0.take() else { return };
        let mut st = gate.lock();
        while let Some(tx) = st.waiting.pop() {
            match tx.send(Turn(Some(gate.clone()))) {
                Ok(()) => return,
                // That waiter gave up: disarm the turn it didn't take (dropping it armed would
                // take this lock again) and try the next one.
                Err(mut unused) => drop(unused.0.take()),
            }
        }
        st.busy -= 1;
    }
}

fn shrink(raw: &[u8]) -> Result<Vec<u8>, String> {
    shrink_image(image::load_from_memory(raw).map_err(|e| format!("bad cover image: {e}"))?)
}

fn shrink_image(img: image::DynamicImage) -> Result<Vec<u8>, String> {
    let img = if img.width() > COVER_WIDTH {
        img.resize(COVER_WIDTH, u32::MAX, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let mut out = std::io::Cursor::new(Vec::new());
    img.to_rgb8().write_to(&mut out, image::ImageFormat::Jpeg).map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

/// A Source / Extension icon: from the web directly, or through the runner for its own URLs.
/// Kept as-is (icons have transparency), cached on disk.
pub async fn load_icon(cache_file: PathBuf, url: String, runner: RunnerHandle) -> Result<Handle, String> {
    if let Ok(bytes) = tokio::fs::read(&cache_file).await {
        return Ok(Handle::from_bytes(bytes));
    }
    let bytes = if url.starts_with("http") {
        let resp = ICON_HTTP.get(&url).send().await.map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Err(format!("icon: HTTP {}", resp.status()));
        }
        resp.bytes().await.map_err(|e| e.to_string())?.to_vec()
    } else {
        runner.client().await?.get_bytes(&url).await.map_err(|e| e.to_string())?
    };
    image::guess_format(&bytes).map_err(|e| format!("bad icon: {e}"))?;
    crate::pages::write_atomic(&cache_file, &bytes).await;
    Ok(Handle::from_bytes(bytes))
}

/// A Local Library item's cover: its first page, shrunk and cached by content fingerprint.
pub async fn load_local(cache_file: std::path::PathBuf, item: inkreel_core::local::LocalItem) -> Result<Handle, String> {
    if let Ok(bytes) = tokio::fs::read(&cache_file).await {
        return Ok(Handle::from_bytes(bytes));
    }
    let book = crate::books::Book::from_local(&item)?;
    book.prepare().await?;
    let small = tokio::task::spawn_blocking(move || {
        let img = book.first_page(COVER_WIDTH)?;
        shrink_image(img)
    })
    .await
    .map_err(|e| e.to_string())??;
    crate::pages::write_atomic(&cache_file, &small).await;
    Ok(Handle::from_bytes(small))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(rgb: [u8; 3]) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(640, 900, image::Rgb(rgb)).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    /// Answers every request with this body, and says where.
    async fn serve(body: Vec<u8>) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = l.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut c, _)) = l.accept().await {
                let _ = c.read(&mut [0; 2048]).await;
                let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = c.write_all(head.as_bytes()).await;
                let _ = c.write_all(&body).await;
            }
        });
        format!("http://{at}/c.png")
    }

    fn bytes(h: &Handle) -> Vec<u8> {
        match h {
            Handle::Bytes(_, b) => b.to_vec(),
            other => panic!("{other:?}"),
        }
    }

    #[tokio::test]
    async fn custom_cover_falls_back_to_the_source() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.jpg");
        std::fs::write(&source, png([1, 2, 3])).unwrap();
        let custom = dir.path().join("custom/7.jpg");
        let ask = |custom| CoverRequest {
            cache_file: source.clone(),
            thumbnail_url: None,
            source: 1,
            url: "/m".into(),
            title: "M".into(),
            runner_id: None,
            custom,
        };
        // The web picture is gone (nothing listens there), or answers with something else.
        for dead in ["http://127.0.0.1:9/c.png".to_owned(), serve(b"<html>404</html>".to_vec()).await] {
            let got = on_hand(&ask(Some((custom.clone(), Some(dead))))).await.unwrap();
            assert_eq!(bytes(&got), png([1, 2, 3]));
            assert!(!custom.exists(), "nothing kept, so it's tried again next time");
        }
        // The picked file was deleted from the Profile.
        assert_eq!(bytes(&on_hand(&ask(Some((custom.clone(), None)))).await.unwrap()), png([1, 2, 3]));
        // A web picture that works is shown, shrunk, and kept.
        let got = on_hand(&ask(Some((custom.clone(), Some(serve(png([200, 0, 0])).await))))).await.unwrap();
        assert_eq!(image::load_from_memory(&bytes(&got)).unwrap().width(), COVER_WIDTH);
        assert_eq!(std::fs::read(&custom).unwrap(), bytes(&got));
    }

    #[tokio::test]
    async fn not_a_picture_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let (txt, pic) = (dir.path().join("a.png"), dir.path().join("b.png"));
        std::fs::write(&txt, "hello").unwrap();
        std::fs::write(&pic, png([0, 9, 0])).unwrap();
        let pick = |s| custom_picture(s);
        assert_eq!(pick(CustomSource::File(txt)).await.unwrap_err(), "That isn't a picture Inkreel can read");
        assert!(pick(CustomSource::File(dir.path().join("gone.png"))).await.unwrap_err().starts_with("Couldn't open that file"));
        assert_eq!(pick(CustomSource::Url(serve(b"<html>".to_vec()).await)).await.unwrap_err(), "That isn't a picture Inkreel can read");
        assert_eq!(pick(CustomSource::Url("ftp://x/y.png".into())).await.unwrap_err(), "That isn't a web address (it should start with https://)");
        assert_eq!(image::load_from_memory(&pick(CustomSource::File(pic)).await.unwrap()).unwrap().width(), COVER_WIDTH);
    }

    fn busy(g: &Gate) -> usize {
        g.lock().busy
    }

    async fn queued(g: &Gate, n: usize) {
        while g.lock().waiting.len() < n {
            tokio::task::yield_now().await;
        }
    }

    #[tokio::test]
    async fn gate_limits_and_serves_newest_first() {
        let g = Arc::new(Gate::new(2));
        let a = g.clone().turn().await;
        let b = g.clone().turn().await;
        assert_eq!(busy(&g), 2);
        let (done_tx, mut done_rx) = tokio::sync::mpsc::unbounded_channel();
        for i in 0..3 {
            let (gate, done) = (g.clone(), done_tx.clone());
            tokio::spawn(async move {
                let _t = gate.turn().await;
                done.send(i).unwrap();
                tokio::time::sleep(Duration::from_millis(20)).await;
            });
            queued(&g, i + 1).await;
        }
        drop(a);
        assert_eq!(done_rx.recv().await, Some(2), "the newest waiter goes first");
        drop(b);
        assert_eq!(done_rx.recv().await, Some(1));
        assert_eq!(done_rx.recv().await, Some(0));
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(busy(&g), 0);
    }

    #[tokio::test]
    async fn gate_skips_waiters_that_gave_up() {
        let g = Arc::new(Gate::new(1));
        let a = g.clone().turn().await;
        let gave_up = tokio::spawn(g.clone().turn());
        queued(&g, 1).await;
        gave_up.abort();
        let _ = gave_up.await;
        drop(a);
        assert_eq!(busy(&g), 0, "the abandoned turn is not leaked");
        let _c = tokio::time::timeout(Duration::from_secs(1), g.clone().turn()).await.expect("free again");
        assert_eq!(busy(&g), 1);
    }
}
