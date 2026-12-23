//! PDF pages rendered with PDFium (the engine inside Chrome), loaded at runtime from
//! `libpdfium.so` / `pdfium.dll`. Packaged builds ship it next to the executable; otherwise it is
//! downloaded once from a pinned bblanchon/pdfium-binaries release and checked against a SHA-256.
//! Kept behind this small module so a pure-Rust renderer (e.g. hayro) can replace it later.

use std::{
    io::Read,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

use pdfium_render::prelude::*;
use sha2::{Digest, Sha256};

/// Must match the `pdfium_*` API feature of `pdfium-render` (0.9.6 → 8125).
const RELEASE: &str = "chromium/8125";

/// (file in the release, SHA-256 of that file, path of the library inside it).
type Asset = (&'static str, &'static str, &'static str);

/// The pinned download for a system and CPU, or `None` where no build is pinned.
const fn asset_for(os: &str, arch: &str) -> Option<Asset> {
    Some(match (os.as_bytes(), arch.as_bytes()) {
        (b"linux", b"x86_64") => {
            ("pdfium-linux-x64.tgz", "e1c3ce6e270cb5e0c20816b379ad9f2c1309972697c505f508de92bf5e7d6659", "lib/libpdfium.so")
        }
        (b"linux", b"aarch64") => {
            ("pdfium-linux-arm64.tgz", "8b8818f2ec57d1b213d952ca6d7f0ffeca9d0110487d0e20ad83ba918bc92efa", "lib/libpdfium.so")
        }
        (b"windows", b"x86_64") => {
            ("pdfium-win-x64.tgz", "9a964261760cff52570aabf038ab346d3a5034dd8b30d0d5fe8861235d356b8b", "bin/pdfium.dll")
        }
        (b"windows", b"aarch64") => {
            ("pdfium-win-arm64.tgz", "d394ba61991fb53f4d87f70988035f337d9e73f2bd2c3c1b966df8c43fcabb05", "bin/pdfium.dll")
        }
        (b"macos", b"aarch64") => {
            ("pdfium-mac-arm64.tgz", "4939bd935ac83ddc09a3a4f038bc43a19cea1660316a3667f26cb07a070e139d", "lib/libpdfium.dylib")
        }
        (b"macos", b"x86_64") => {
            ("pdfium-mac-x64.tgz", "8a5193535b80c7215d8932f6647ae5097465b6dba2811602c21e120c2af112b0", "lib/libpdfium.dylib")
        }
        _ => return None,
    })
}

/// This build's download. On other systems PDFs need `INKREEL_PDFIUM` or a library shipped
/// next to the executable.
const ASSET: Option<Asset> = asset_for(std::env::consts::OS, std::env::consts::ARCH);

/// Tall pages (e.g. webtoon strips exported to PDF) are capped at this height when rendered.
const MAX_HEIGHT: i32 = 32_000;

static PDFIUM: OnceLock<Pdfium> = OnceLock::new();
static BINDING: Mutex<()> = Mutex::new(());
static DOWNLOAD: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn lib_name() -> PathBuf {
    Pdfium::pdfium_platform_library_name().into()
}

/// Where the downloaded engine lives (shared by all Profiles).
fn downloaded() -> PathBuf {
    inkreel_core::DataDir::default_location().path().join("pdfium").join(RELEASE.replace('/', "-")).join(lib_name())
}

/// `INKREEL_PDFIUM`, then next to the executable (and `../lib` for an AppImage), then the download.
fn candidates() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::env::var_os("INKREEL_PDFIUM").map(PathBuf::from).into_iter().collect();
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        v.push(dir.join(lib_name()));
        v.push(dir.join("../lib").join(lib_name()));
    }
    v.push(downloaded());
    v
}

fn find() -> Option<PathBuf> {
    candidates().into_iter().find(|p| p.is_file())
}

/// Make sure the engine is on disk, downloading it (≈6 MB, once) if needed.
pub async fn ensure() -> Result<(), String> {
    if PDFIUM.get().is_some() || find().is_some() {
        return Ok(());
    }
    let _guard = DOWNLOAD.lock().await;
    if find().is_some() {
        return Ok(());
    }
    let Some((asset, sha, inner)) = ASSET else {
        return Err("there is no PDF engine download for this system".into());
    };
    let url = format!("https://github.com/bblanchon/pdfium-binaries/releases/download/{}/{asset}", RELEASE.replace('/', "%2F"));
    tracing::info!("downloading the PDF engine from {url}");
    let fail = |e: &dyn std::fmt::Display| format!("couldn't download the PDF engine: {e}");
    let bytes = reqwest::get(&url)
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| fail(&e))?
        .bytes()
        .await
        .map_err(|e| fail(&e))?;
    if hex::encode(Sha256::digest(&bytes)) != sha {
        return Err(fail(&"the file's checksum didn't match"));
    }
    let target = downloaded();
    tokio::task::spawn_blocking(move || extract(&bytes, inner, &target))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| fail(&e))
}

fn extract(tgz: &[u8], inner: &str, target: &Path) -> std::io::Result<()> {
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(tgz));
    for entry in archive.entries()? {
        let mut entry = entry?;
        if entry.path()?.to_string_lossy().trim_start_matches("./") != inner {
            continue;
        }
        let mut buf = Vec::new();
        entry.read_to_end(&mut buf)?;
        std::fs::create_dir_all(target.parent().expect("has a parent"))?;
        let part = target.with_extension("part");
        std::fs::write(&part, buf)?;
        return std::fs::rename(part, target);
    }
    Err(std::io::Error::other(format!("{inner} is missing from the download")))
}

fn pdfium() -> Result<&'static Pdfium, String> {
    if let Some(p) = PDFIUM.get() {
        return Ok(p);
    }
    let _guard = BINDING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(p) = PDFIUM.get() {
        return Ok(p);
    }
    let path = find().ok_or("the PDF engine isn't installed yet")?;
    let bindings = Pdfium::bind_to_library(&path).map_err(|e| format!("couldn't load the PDF engine ({}): {e:?}", path.display()))?;
    Ok(PDFIUM.get_or_init(|| Pdfium::new(bindings)))
}

fn open<'a>(pdfium: &'a Pdfium, path: &Path) -> Result<PdfDocument<'a>, String> {
    pdfium.load_pdf_from_file(path, None).map_err(|e| match e {
        PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::PasswordError) => {
            "This PDF is password-protected (not supported yet)".to_owned()
        }
        e => format!("couldn't open this PDF: {e:?}"),
    })
}

pub fn page_count(path: &Path) -> Result<usize, String> {
    Ok(open(pdfium()?, path)?.pages().len() as usize)
}

/// Render page `index` (0-based) at `width` pixels wide.
pub fn render(path: &Path, index: usize, width: u32) -> Result<image::DynamicImage, String> {
    let doc = open(pdfium()?, path)?;
    let page = doc.pages().get(index as PdfPageIndex).map_err(|e| format!("no page {}: {e:?}", index + 1))?;
    let config = PdfRenderConfig::new().set_target_width(width.max(1) as Pixels).set_maximum_height(MAX_HEIGHT);
    page.render_with_config(&config)
        .and_then(|b| b.as_image())
        .map_err(|e| format!("couldn't draw page {}: {e:?}", index + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Downloads the engine into the real data dir: `cargo test -p inkreel -- --ignored pdf`.
    #[tokio::test]
    #[ignore = "network"]
    async fn pdf_download_and_render() {
        ensure().await.unwrap();
        let path = std::env::temp_dir().join(format!("inkreel-{}.pdf", std::process::id()));
        {
            let pdfium = pdfium().unwrap();
            let mut doc = pdfium.create_new_pdf().unwrap();
            for _ in 0..3 {
                doc.pages_mut().create_page_at_end(PdfPagePaperSize::a4()).unwrap();
            }
            doc.save_to_file(&path).unwrap();
        }
        assert_eq!(page_count(&path).unwrap(), 3);
        let img = render(&path, 2, 800).unwrap();
        assert_eq!(img.width(), 800);
        assert!((1120..1140).contains(&img.height()), "A4 ratio, got {}", img.height());
        assert!(render(&path, 3, 800).is_err());
        std::fs::remove_file(&path).unwrap();
    }
}
