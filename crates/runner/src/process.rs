//! Starting and stopping the runner process.

use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use tokio::process::{Child, Command};

use crate::{Error, Result, Runtime, api::Client};

#[derive(Clone, Debug)]
pub struct RunnerConfig {
    pub runtime: Runtime,
    /// The open Profile's runner directory (its Extensions + Source settings).
    pub root_dir: PathBuf,
    /// Max Java heap in MB. Measured: 256–320 MB keeps an idle runner around 320–400 MB RSS.
    pub heap_mb: u32,
    /// Let Suwayomi download its embedded Chromium (~243 MB, once, shared by every Profile) for
    /// Sources and Extensions that need a real browser.
    pub browser_engine: bool,
}

impl RunnerConfig {
    pub fn new(runtime: Runtime, root_dir: PathBuf) -> Self {
        Self { runtime, root_dir, heap_mb: 320, browser_engine: true }
    }
}

/// A running extension runner. Dropping it kills the process.
pub struct Runner {
    child: Child,
    client: Client,
}

impl Runner {
    pub async fn start(cfg: &RunnerConfig) -> Result<Self> {
        let port = free_port()?;
        std::fs::create_dir_all(&cfg.root_dir)?;
        if let Some(dir) = cfg.runtime.cds_archive.parent() {
            std::fs::create_dir_all(dir)?;
        }
        #[cfg(unix)]
        if cfg.browser_engine {
            share_browser_dir(&cfg.root_dir, &cfg.runtime.browser_dir)?;
        }
        let log = std::fs::File::create(cfg.root_dir.join("runner.log"))?;
        // Suwayomi caches covers and pages under `<java.io.tmpdir>/Tachidesk`, keyed by its own
        // manga ids, which every runner numbers from 1: with the shared /tmp, one Profile's
        // runner could serve another's cover. Each runner gets its own, emptied at start.
        let tmp = cfg.root_dir.join("tmp");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp)?;
        let mut cmd = java_command(cfg, port, &tmp);
        cmd.stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .kill_on_drop(true);
        // If Inkreel exits without a clean stop (crash, or closed while the runner was still
        // starting), the kernel ends Java too, so it never lingers holding memory and a port.
        // The signal follows the spawning thread; this runs on a long-lived runtime worker.
        #[cfg(target_os = "linux")]
        unsafe {
            cmd.pre_exec(|| {
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }

        let mut child = cmd.spawn().map_err(|e| Error::StartFailed(e.to_string()))?;
        let client = Client::new(format!("http://127.0.0.1:{port}"))?;

        let deadline = tokio::time::Instant::now() + Duration::from_secs(90);
        loop {
            if let Some(status) = child.try_wait()? {
                return Err(Error::StartFailed(format!(
                    "exited with {status}; see {}",
                    cfg.root_dir.join("runner.log").display()
                )));
            }
            if client.ping().await {
                break;
            }
            if tokio::time::Instant::now() > deadline {
                let _ = child.kill().await;
                return Err(Error::StartFailed("timed out waiting for it to answer".into()));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        tracing::info!(port, "extension runner ready");
        Ok(Self { child, client })
    }

    pub fn client(&self) -> &Client {
        &self.client
    }

    pub fn is_alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// For quitting: ask the runner to shut down cleanly and return at once; it finishes on
    /// its own after Inkreel has exited (on Linux it was already told to end with Inkreel).
    pub fn stop_in_background(mut self) {
        #[cfg(unix)]
        if let Some(pid) = self.child.id() {
            let _ = std::process::Command::new("kill").args(["-TERM", &pid.to_string()]).status();
            // Dropping the child handle would kill it outright (kill_on_drop) and cut its
            // clean shutdown short.
            std::mem::forget(self);
            return;
        }
        let _ = self.child.start_kill();
    }

    /// Ask the runner to shut down cleanly (so its database closes properly), then kill it.
    pub async fn stop(mut self) {
        #[cfg(unix)]
        if let Some(pid) = self.child.id() {
            let _ = std::process::Command::new("kill").args(["-TERM", &pid.to_string()]).status();
            if tokio::time::timeout(Duration::from_secs(5), self.child.wait()).await.is_ok() {
                return;
            }
        }
        let _ = self.child.kill().await;
    }
}

/// The runner's Java command line and environment (no stdio or process hooks).
fn java_command(cfg: &RunnerConfig, port: u16, tmp: &Path) -> Command {
    let p = "-Dsuwayomi.tachidesk.config.server";
    let mut cmd = Command::new(&cfg.runtime.java);
    cmd.args([
        "-XX:+UseSerialGC",
        "-XX:TieredStopAtLevel=1",
        "-Xss512k",
        "-XX:+AutoCreateSharedArchive",
    ])
    .arg(format!("-Xmx{}m", cfg.heap_mb))
    .arg(format!("-XX:SharedArchiveFile={}", cfg.runtime.cds_archive.display()))
    .arg(format!("-Djava.io.tmpdir={}", tmp.display()))
    .arg(format!("{p}.rootDir={}", cfg.root_dir.display()))
    .arg(format!("{p}.ip=127.0.0.1"))
    .arg(format!("{p}.port={port}"))
    .arg(format!("{p}.webUIEnabled=false"))
    .arg(format!("{p}.initialOpenInBrowserEnabled=false"))
    .arg(format!("{p}.systemTrayEnabled=false"))
    .arg(format!("{p}.kcefEnabled={}", cfg.browser_engine))
    // Inkreel runs Library Updates itself; the runner must not.
    .arg(format!("{p}.globalUpdateInterval=0"))
    .arg(format!("{p}.authMode=none"))
    .arg("-jar")
    .arg(&cfg.runtime.jar)
    // No desktop message bus: with it, the embedded Chromium asks KDE Wallet / GNOME Keyring for
    // a cookie-encryption key every time a Profile opens (an unlock prompt if the wallet is
    // locked). Without it Chromium uses its built-in key; Suwayomi keeps the cookies Sources
    // need in its own plain cookie store anyway, and nothing else in the runner uses the bus.
    .env("DBUS_SESSION_BUS_ADDRESS", "disabled:");
    cmd
}

/// Suwayomi keeps its embedded Chromium in `<rootDir>/bin/kcef`, and every Profile has its own
/// rootDir, so each Profile would download its own ~243 MB copy. Point them all at one shared
/// folder instead, keeping a copy a Profile already downloaded if the shared folder is empty.
#[cfg(unix)]
fn share_browser_dir(root_dir: &Path, shared: &Path) -> std::io::Result<()> {
    let link = root_dir.join("bin").join("kcef");
    match link.symlink_metadata() {
        Ok(m) if m.file_type().is_symlink() => {
            if std::fs::read_link(&link)? == shared {
                return std::fs::create_dir_all(shared);
            }
            std::fs::remove_file(&link)?;
        }
        Ok(m) if m.is_dir() => {
            let shared_empty = std::fs::read_dir(shared).map(|mut d| d.next().is_none()).unwrap_or(true);
            let moved = shared_empty && {
                let _ = std::fs::remove_dir(shared);
                if let Some(parent) = shared.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::rename(&link, shared).is_ok()
            };
            if !moved {
                std::fs::remove_dir_all(&link)?;
            }
        }
        Ok(_) => std::fs::remove_file(&link)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    std::fs::create_dir_all(shared)?;
    std::fs::create_dir_all(root_dir.join("bin"))?;
    std::os::unix::fs::symlink(shared, &link)
}

fn free_port() -> Result<u16> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    Ok(listener.local_addr()?.port())
}

#[cfg(all(test, unix))]
mod tests {
    use std::path::{Path, PathBuf};

    use super::share_browser_dir;

    fn tempdir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("inkreel-browser-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn link(root: &Path) -> PathBuf {
        root.join("bin").join("kcef")
    }

    #[test]
    fn profile_browser_folder_is_the_shared_one() {
        let dir = tempdir("fresh");
        let (root, shared) = (dir.join("profile"), dir.join("shared"));
        share_browser_dir(&root, &shared).unwrap();
        assert!(link(&root).symlink_metadata().unwrap().file_type().is_symlink());
        std::fs::write(link(&root).join("libcef.so"), b"x").unwrap();
        assert!(shared.join("libcef.so").is_file());
    }

    #[test]
    fn a_profile_download_moves_into_the_shared_folder() {
        let dir = tempdir("move");
        let (root, shared) = (dir.join("profile"), dir.join("shared"));
        std::fs::create_dir_all(link(&root)).unwrap();
        std::fs::write(link(&root).join("libcef.so"), b"old").unwrap();
        share_browser_dir(&root, &shared).unwrap();
        assert_eq!(std::fs::read(shared.join("libcef.so")).unwrap(), b"old");
        assert!(link(&root).symlink_metadata().unwrap().file_type().is_symlink());
    }

    #[test]
    fn a_second_copy_is_dropped_when_the_shared_folder_has_one() {
        let dir = tempdir("dupe");
        let (root, shared) = (dir.join("profile"), dir.join("shared"));
        std::fs::create_dir_all(&shared).unwrap();
        std::fs::write(shared.join("libcef.so"), b"shared").unwrap();
        std::fs::create_dir_all(link(&root)).unwrap();
        std::fs::write(link(&root).join("libcef.so"), b"dupe").unwrap();
        share_browser_dir(&root, &shared).unwrap();
        assert_eq!(std::fs::read(link(&root).join("libcef.so")).unwrap(), b"shared");
    }

    #[test]
    fn runner_has_no_desktop_message_bus() {
        // The runner's Chromium would otherwise ask KDE Wallet / GNOME Keyring for a key each
        // time a Profile opens, prompting to unlock a locked wallet.
        let runtime = crate::Runtime {
            java: "java".into(),
            jar: "runner.jar".into(),
            cds_archive: "runner.jsa".into(),
            browser_dir: "kcef".into(),
        };
        let cfg = crate::RunnerConfig::new(runtime, "profile".into());
        let cmd = super::java_command(&cfg, 4567, Path::new("tmp"));
        let bus = cmd.as_std().get_envs().find(|(k, _)| *k == "DBUS_SESSION_BUS_ADDRESS").and_then(|(_, v)| v);
        assert_eq!(bus, Some(std::ffi::OsStr::new("disabled:")));
    }

    #[test]
    fn sharing_twice_changes_nothing() {
        let dir = tempdir("twice");
        let (root, shared) = (dir.join("profile"), dir.join("shared"));
        share_browser_dir(&root, &shared).unwrap();
        std::fs::write(shared.join("libcef.so"), b"x").unwrap();
        share_browser_dir(&root, &shared).unwrap();
        assert!(link(&root).join("libcef.so").is_file());
    }
}
