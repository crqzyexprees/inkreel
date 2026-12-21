//! Locating (or downloading) Java and the Suwayomi-Server jar.

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::{Error, Result};

/// The Suwayomi-Server release Inkreel is tested against (stable channel).
pub const SUWAYOMI_VERSION: &str = "v2.4.2373";

#[derive(Clone, Debug)]
pub struct Runtime {
    pub java: PathBuf,
    pub jar: PathBuf,
    /// Shared AppCDS archive: makes the runner start faster after the first launch.
    pub cds_archive: PathBuf,
    /// Shared embedded-Chromium folder, so Profiles don't each download their own copy.
    pub browser_dir: PathBuf,
}

impl Runtime {
    /// Find Java and the jar. `INKREEL_JAVA` / `INKREEL_SUWAYOMI_JAR` win; then what a packaged
    /// build ships with the executable (see [`bundled`]); then `java` on PATH and the jar
    /// downloaded into `<data>/runtime/`.
    pub fn locate(data_dir: &Path) -> Result<Self> {
        let runtime_dir = data_dir.join("runtime");
        let java_name = if cfg!(windows) { "java.exe" } else { "java" };
        let java = std::env::var_os("INKREEL_JAVA")
            .map(PathBuf::from)
            .or_else(|| bundled(&Path::new("runtime").join("bin").join(java_name)))
            .or_else(|| which("java"))
            .ok_or(Error::JavaMissing)?;
        let jar = std::env::var_os("INKREEL_SUWAYOMI_JAR")
            .map(PathBuf::from)
            .or_else(|| bundled(Path::new(&jar_name())))
            .unwrap_or_else(|| runtime_dir.join(jar_name()));
        Ok(Self {
            java,
            jar,
            cds_archive: runtime_dir.join("runner.jsa"),
            browser_dir: runtime_dir.join("kcef"),
        })
    }

    pub fn jar_present(&self) -> bool {
        self.jar.is_file()
    }

    /// Download the pinned Suwayomi-Server jar and verify its SHA-256 against the release's
    /// `Checksums.sha256`. `progress` receives (downloaded, total) bytes.
    pub async fn download_jar(&self, mut progress: impl FnMut(u64, u64)) -> Result<()> {
        let base = format!("https://github.com/Suwayomi/Suwayomi-Server/releases/download/{SUWAYOMI_VERSION}");
        let client = reqwest::Client::builder().user_agent("inkreel").build()?;
        let sums = client.get(format!("{base}/Checksums.sha256")).send().await?.error_for_status()?.text().await?;
        let name = jar_name();
        let expected = sums
            .lines()
            .find(|l| l.trim_end().ends_with(&name))
            .and_then(|l| l.split_whitespace().next())
            .ok_or_else(|| Error::Checksum(name.clone()))?
            .to_ascii_lowercase();

        let mut resp = client.get(format!("{base}/{name}")).send().await?.error_for_status()?;
        let total = resp.content_length().unwrap_or(0);
        let parent = self.jar.parent().expect("jar has a parent dir");
        tokio::fs::create_dir_all(parent).await?;
        let tmp = self.jar.with_extension("part");
        let mut file = tokio::fs::File::create(&tmp).await?;
        let mut hasher = Sha256::new();
        let mut done = 0u64;
        use tokio::io::AsyncWriteExt;
        while let Some(chunk) = resp.chunk().await? {
            hasher.update(&chunk);
            file.write_all(&chunk).await?;
            done += chunk.len() as u64;
            progress(done, total);
        }
        file.flush().await?;
        drop(file);
        if hex::encode(hasher.finalize()) != expected {
            let _ = tokio::fs::remove_file(&tmp).await;
            return Err(Error::Checksum(name));
        }
        tokio::fs::rename(&tmp, &self.jar).await?;
        Ok(())
    }
}

fn jar_name() -> String {
    format!("Suwayomi-Server-{SUWAYOMI_VERSION}.jar")
}

/// A file shipped with a packaged build: `<exe dir>/<rel>` (Windows layout) or
/// `<exe dir>/../lib/inkreel/<rel>` (the AppImage's `usr/bin` + `usr/lib/inkreel`).
/// A dev build (`target/<profile>/inkreel`) has neither, so it falls through to the defaults.
fn bundled(rel: &Path) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    [dir.join(rel), dir.join("..").join("lib").join("inkreel").join(rel)].into_iter().find(|p| p.is_file()).map(|p| p.canonicalize().unwrap_or(p))
}

fn which(cmd: &str) -> Option<PathBuf> {
    let name = if cfg!(windows) { format!("{cmd}.exe") } else { cmd.to_owned() };
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|p| p.join(&name))
        .find(|p| p.is_file())
}
