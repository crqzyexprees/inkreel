//! Starting and stopping the runner process.

use std::{path::PathBuf, process::Stdio, time::Duration};

use tokio::process::{Child, Command};

use crate::{Error, Result, Runtime, api::Client};

#[derive(Clone, Debug)]
pub struct RunnerConfig {
    pub runtime: Runtime,
    /// The open Profile's runner directory (its Extensions + Source settings).
    pub root_dir: PathBuf,
    /// Max Java heap in MB. Measured: 256–320 MB keeps an idle runner around 320–400 MB RSS.
    pub heap_mb: u32,
    /// Let Suwayomi download its embedded Chromium for Sources that need a real browser.
    pub browser_engine: bool,
}

impl RunnerConfig {
    pub fn new(runtime: Runtime, root_dir: PathBuf) -> Self {
        Self { runtime, root_dir, heap_mb: 320, browser_engine: false }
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
        let log = std::fs::File::create(cfg.root_dir.join("runner.log"))?;
        // Suwayomi caches covers and pages under `<java.io.tmpdir>/Tachidesk`, keyed by its own
        // manga ids, which every runner numbers from 1: with the shared /tmp, one Profile's
        // runner could serve another's cover. Each runner gets its own, emptied at start.
        let tmp = cfg.root_dir.join("tmp");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp)?;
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
        .stdin(Stdio::null())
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

fn free_port() -> Result<u16> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    Ok(listener.local_addr()?.port())
}
