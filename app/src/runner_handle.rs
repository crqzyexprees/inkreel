//! Lazily-started extension runner for the open Profile (ADR 0001/0003).
//!
//! The runner starts in the background when a Profile opens (so the first chapter doesn't wait),
//! is started again on demand if it was stopped, and is stopped after a stretch of not being used.

use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use inkreel_runner::{AnyEngine as Client, AnyRunner as Runner, EngineKind, RunnerConfig};

#[derive(Clone)]
pub struct RunnerHandle {
    cfg: RunnerConfig,
    inner: Arc<tokio::sync::Mutex<Option<Runner>>>,
    last_used: Arc<std::sync::Mutex<Instant>>,
    /// First-launch download progress of the runner (bytes done, bytes total).
    pub download: Arc<(AtomicU64, AtomicU64)>,
}

impl std::fmt::Debug for RunnerHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RunnerHandle")
    }
}

impl RunnerHandle {
    /// Whether both are the same open session's runner: a Profile closed and opened again gets
    /// a new handle, so an answer for the old one can be told apart.
    pub fn is(&self, other: &RunnerHandle) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
    }

    pub fn new(cfg: RunnerConfig) -> Self {
        Self {
            cfg,
            inner: Arc::default(),
            last_used: Arc::new(std::sync::Mutex::new(Instant::now())),
            download: Arc::default(),
        }
    }

    fn touch(&self) {
        *self.last_used.lock().unwrap() = Instant::now();
    }

    pub fn idle_for(&self) -> Duration {
        self.last_used.lock().unwrap().elapsed()
    }

    /// A client for the running runner, starting it (and downloading it on first launch) if needed.
    pub async fn client(&self) -> Result<Client, String> {
        self.touch();
        let mut guard = self.inner.lock().await;
        if let Some(runner) = guard.as_mut() {
            if runner.is_alive() {
                return Ok(runner.client());
            }
        }
        // The small engine (INKREEL_ENGINE=slim) does not need the Suwayomi download.
        if EngineKind::from_env() == EngineKind::Suwayomi && !self.cfg.runtime.jar_present() {
            let progress = self.download.clone();
            self.cfg
                .runtime
                .download_jar(move |done, total| {
                    progress.0.store(done, Ordering::Relaxed);
                    progress.1.store(total, Ordering::Relaxed);
                })
                .await
                .map_err(|e| e.to_string())?;
        }
        let runner = Runner::start(&self.cfg).await.map_err(|e| e.to_string())?;
        let client = runner.client();
        *guard = Some(runner);
        self.touch();
        Ok(client)
    }

    /// For quitting: signal the runner to stop without waiting for it. If it is still
    /// downloading or starting, leave it (the download resumes next launch, and on Linux Java
    /// ends with Inkreel).
    pub fn stop_on_exit(&self) {
        let Ok(mut guard) = self.inner.try_lock() else { return };
        if let Some(runner) = guard.take() {
            runner.stop_in_background();
        }
    }

    /// Run `f` with the runner stopped, and nothing able to start it meanwhile (for its settings
    /// files: it reads them once, and rewrites them whole).
    pub async fn while_stopped<T: Send + 'static>(&self, f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
        let mut guard = self.inner.lock().await;
        if let Some(runner) = guard.take() {
            runner.stop().await;
        }
        tokio::task::spawn_blocking(f).await.map_err(|e| e.to_string())
    }

    pub async fn stop(&self) {
        if let Some(runner) = self.inner.lock().await.take() {
            runner.stop().await;
        }
    }
}
