//! Cover thumbnails: cached on disk per Profile, fetched directly from the Source's CDN when
//! possible (no JVM needed), otherwise through the runner (which sends the Source's headers).

use std::{path::PathBuf, time::Duration};

use iced::widget::image::Handle;

use crate::runner_handle::RunnerHandle;

/// Covers are stored downscaled to this width.
const COVER_WIDTH: u32 = 320;

#[derive(Clone, Debug)]
pub struct CoverRequest {
    pub cache_file: PathBuf,
    pub thumbnail_url: Option<String>,
    pub source: i64,
    pub url: String,
    pub title: String,
    /// The runner's own id, when we already know it (Browse results).
    pub runner_id: Option<i64>,
}

pub async fn load(req: CoverRequest, runner: RunnerHandle) -> Result<Handle, String> {
    if let Ok(bytes) = tokio::fs::read(&req.cache_file).await {
        return Ok(Handle::from_bytes(bytes));
    }
    let raw = match direct(&req).await {
        Some(raw) => raw,
        // Some Sources never answer for some covers: give up rather than wait forever.
        None => tokio::time::timeout(Duration::from_secs(45), via_runner(&req, &runner))
            .await
            .map_err(|_| "cover took too long".to_owned())??,
    };
    let small = tokio::task::spawn_blocking(move || shrink(&raw)).await.map_err(|e| e.to_string())??;
    if let Some(dir) = req.cache_file.parent() {
        let _ = tokio::fs::create_dir_all(dir).await;
    }
    let _ = tokio::fs::write(&req.cache_file, &small).await;
    Ok(Handle::from_bytes(small))
}

async fn direct(req: &CoverRequest) -> Option<Vec<u8>> {
    let url = req.thumbnail_url.as_deref().filter(|u| u.starts_with("http"))?;
    let client = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Safari/537.36")
        .timeout(Duration::from_secs(15))
        .build()
        .ok()?;
    let resp = client.get(url).send().await.ok()?;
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
        let client = reqwest::Client::builder().timeout(Duration::from_secs(15)).build().map_err(|e| e.to_string())?;
        let resp = client.get(&url).send().await.map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Err(format!("icon: HTTP {}", resp.status()));
        }
        resp.bytes().await.map_err(|e| e.to_string())?.to_vec()
    } else {
        runner.client().await?.get_bytes(&url).await.map_err(|e| e.to_string())?
    };
    image::guess_format(&bytes).map_err(|e| format!("bad icon: {e}"))?;
    if let Some(dir) = cache_file.parent() {
        let _ = tokio::fs::create_dir_all(dir).await;
    }
    let _ = tokio::fs::write(&cache_file, &bytes).await;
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
    if let Some(dir) = cache_file.parent() {
        let _ = tokio::fs::create_dir_all(dir).await;
    }
    let _ = tokio::fs::write(&cache_file, &small).await;
    Ok(Handle::from_bytes(small))
}
