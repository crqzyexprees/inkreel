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
    /// Windows: the job the runner and everything it starts (its Chromium) belong to. Windows
    /// ends them all when the last handle to the job closes, which is when this is dropped or
    /// when Inkreel itself ends in any way, a crash included.
    #[cfg(windows)]
    _job: Option<platform::Job>,
}

impl Runner {
    pub async fn start(cfg: &RunnerConfig) -> Result<Self> {
        let port = free_port()?;
        std::fs::create_dir_all(&cfg.root_dir)?;
        if let Some(dir) = cfg.runtime.cds_archive.parent() {
            std::fs::create_dir_all(dir)?;
        }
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
        // Windows: Java gets a console of its own with no window. Nothing flashes up, and the
        // console is how it is later asked to stop (see `platform::ask_to_stop`).
        #[cfg(windows)]
        cmd.creation_flags(platform::CREATE_NO_WINDOW);
        // If Inkreel exits without a clean stop (crash, or closed while the runner was still
        // starting), the kernel ends Java too, so it never lingers holding memory and a port.
        // The signal follows the spawning thread; this runs on a long-lived runtime worker.
        // Windows does the same with a job object and macOS with a small watcher (below).
        #[cfg(target_os = "linux")]
        unsafe {
            cmd.pre_exec(|| {
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }

        let mut child = {
            #[cfg(windows)]
            let _ctrl_c = platform::let_ctrl_c_reach_children();
            cmd.spawn().map_err(|e| Error::StartFailed(e.to_string()))?
        };
        #[cfg(windows)]
        let job = child.raw_handle().and_then(|h| match platform::Job::ending_with_us(h) {
            Ok(job) => Some(job),
            Err(e) => {
                tracing::warn!("the runner isn't tied to Inkreel's lifetime: {e}");
                None
            }
        });
        #[cfg(all(unix, not(target_os = "linux")))]
        if let Some(pid) = child.id()
            && let Err(e) = platform::end_with(std::process::id(), pid)
        {
            tracing::warn!("the runner isn't tied to Inkreel's lifetime: {e}");
        }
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
        Ok(Self {
            child,
            client,
            #[cfg(windows)]
            _job: job,
        })
    }

    pub fn client(&self) -> &Client {
        &self.client
    }

    pub fn is_alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// For quitting: ask the runner to shut down cleanly and return at once; it finishes on
    /// its own after Inkreel has exited (on Linux it was already told to end with Inkreel).
    ///
    /// Windows ends the runner the moment Inkreel exits (the job object), so there this waits
    /// for it, up to three seconds.
    pub fn stop_in_background(mut self) {
        #[cfg(unix)]
        if let Some(pid) = self.child.id() {
            platform::ask_to_stop(pid);
            // Dropping the child handle would kill it outright (kill_on_drop) and cut its
            // clean shutdown short.
            std::mem::forget(self);
            return;
        }
        #[cfg(windows)]
        if let Some(pid) = self.child.id()
            && platform::ask_to_stop(pid)
        {
            let deadline = std::time::Instant::now() + Duration::from_secs(3);
            while std::time::Instant::now() < deadline && matches!(self.child.try_wait(), Ok(None)) {
                std::thread::sleep(Duration::from_millis(25));
            }
        }
        let _ = self.child.start_kill();
    }

    /// Ask the runner to shut down cleanly (so its database closes properly), then kill it.
    pub async fn stop(mut self) {
        if let Some(pid) = self.child.id()
            && platform::ask_to_stop(pid)
            && tokio::time::timeout(Duration::from_secs(5), self.child.wait()).await.is_ok()
        {
            return;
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
///
/// The pointer is a symlink on Linux and macOS and a directory junction on Windows (which needs
/// no special rights, unlike a Windows symlink). Where Windows can't make one (a drive that
/// isn't NTFS), the Profile simply keeps a browser of its own, as before.
fn share_browser_dir(root_dir: &Path, shared: &Path) -> std::io::Result<()> {
    let link = root_dir.join("bin").join("kcef");
    match link.symlink_metadata() {
        // True for a symlink and for a Windows junction.
        Ok(m) if m.file_type().is_symlink() => {
            std::fs::create_dir_all(shared)?;
            if let (Ok(a), Ok(b)) = (link.canonicalize(), shared.canonicalize())
                && a == b
            {
                return Ok(());
            }
            platform::remove_dir_link(&link)?;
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
    match platform::dir_link(shared, &link) {
        Err(e) if cfg!(windows) => {
            tracing::warn!("this Profile keeps its own browser folder: {e}");
            Ok(())
        }
        r => r,
    }
}

#[cfg(unix)]
mod platform {
    use std::path::Path;

    /// SIGTERM: Java runs its shutdown hooks (the database closes) and exits.
    pub fn ask_to_stop(pid: u32) -> bool {
        std::process::Command::new("kill").args(["-TERM", &pid.to_string()]).status().is_ok_and(|s| s.success())
    }

    pub fn dir_link(target: &Path, link: &Path) -> std::io::Result<()> {
        std::os::unix::fs::symlink(target, link)
    }

    pub fn remove_dir_link(link: &Path) -> std::io::Result<()> {
        std::fs::remove_file(link)
    }

    /// macOS has no "end this child when its parent dies" switch, so a tiny shell loop watches
    /// for it: once a second it checks that `parent` is still there, and tells `child` to stop
    /// when it isn't. It ends by itself when the child does. (Linux uses the kernel's own switch,
    /// so only the tests call this there.)
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    pub fn end_with(parent: u32, child: u32) -> std::io::Result<()> {
        use std::process::{Command, Stdio};
        const WATCH: &str = r#"while kill -0 "$1" 2>/dev/null; do kill -0 "$2" 2>/dev/null || exit 0; sleep 1; done; kill -TERM "$2" 2>/dev/null"#;
        let mut watcher = Command::new("/bin/sh")
            .args(["-c", WATCH, "inkreel-watch", &parent.to_string(), &child.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        // Collect it when it ends, so it doesn't linger as a dead entry in the process table.
        std::thread::spawn(move || {
            let _ = watcher.wait();
        });
        Ok(())
    }
}

#[cfg(windows)]
mod platform {
    use std::{
        io,
        os::windows::{io::RawHandle, process::CommandExt},
        path::Path,
        sync::{
            Mutex, Once,
            atomic::{AtomicBool, Ordering},
        },
        time::Duration,
    };

    use windows_sys::Win32::{
        Foundation::{BOOL, CloseHandle, HANDLE},
        System::{
            Console::{
                ATTACH_PARENT_PROCESS, AttachConsole, CTRL_C_EVENT, FreeConsole, GenerateConsoleCtrlEvent, GetConsoleCP, GetStdHandle, STD_ERROR_HANDLE,
                STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetConsoleCtrlHandler, SetStdHandle,
            },
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
                JobObjectExtendedLimitInformation, SetInformationJobObject,
            },
        },
    };

    /// Process creation flag: a console program gets a console with no window.
    pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    /// A job object set to end every process in it when its last handle closes. Inkreel holds the
    /// only handle, so Windows ends the runner (and the Chromium it started) when Inkreel ends,
    /// however that happens. This is Windows' counterpart of Linux's parent-death signal.
    pub struct Job(HANDLE);

    // SAFETY: a job handle may be used and closed from any thread.
    unsafe impl Send for Job {}
    unsafe impl Sync for Job {}

    impl Job {
        pub fn ending_with_us(process: RawHandle) -> io::Result<Self> {
            // SAFETY: plain Win32 calls; `info` is a zeroed plain-data struct of the size passed,
            // and `process` is a live process handle owned by the caller.
            unsafe {
                let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if handle.is_null() {
                    return Err(io::Error::last_os_error());
                }
                let job = Job(handle);
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let size = std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32;
                if SetInformationJobObject(job.0, JobObjectExtendedLimitInformation, (&raw const info).cast(), size) == 0
                    || AssignProcessToJobObject(job.0, process as HANDLE) == 0
                {
                    return Err(io::Error::last_os_error());
                }
                Ok(job)
            }
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: the handle is ours and still open.
            unsafe { CloseHandle(self.0) };
        }
    }

    /// While set, a Ctrl+C that reaches Inkreel itself is swallowed (see `ask_to_stop`).
    static SWALLOW: AtomicBool = AtomicBool::new(false);

    unsafe extern "system" fn on_ctrl(_kind: u32) -> BOOL {
        SWALLOW.load(Ordering::SeqCst) as BOOL
    }

    /// Starting a child and pressing Ctrl+C for another must not overlap (see below).
    static CTRL_C: Mutex<()> = Mutex::new(());

    /// A process can have Ctrl+C switched off, and its children inherit that. Services and build
    /// machines start programs that way, and `ask_to_stop` switches it off for Inkreel itself.
    /// Java started like that would never hear `ask_to_stop`. So switch it on, and hold the
    /// returned guard until the child is started.
    pub fn let_ctrl_c_reach_children() -> std::sync::MutexGuard<'static, ()> {
        let guard = CTRL_C.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: a Win32 call that only changes this process's "ignore Ctrl+C" flag.
        unsafe {
            SetConsoleCtrlHandler(None, 0);
        }
        guard
    }

    /// Windows has no SIGTERM. What makes Java run its shutdown hooks (so the database closes) is
    /// a Ctrl+C in its console, so: join the runner's hidden console for a moment, press Ctrl+C
    /// there, and leave. Returns whether the key press was delivered.
    pub fn ask_to_stop(pid: u32) -> bool {
        static HANDLER: Once = Once::new();
        let _guard = CTRL_C.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: plain Win32 console calls. `on_ctrl` only reads an atomic.
        unsafe {
            // The key press also reaches us while we sit in that console, and on real Windows
            // our own handler alone did not stop it ending us (0xC000013A on the test machine).
            // So Inkreel ignores Ctrl+C from here on; it is switched back on only while a child
            // is being started (`let_ctrl_c_reach_children`).
            SetConsoleCtrlHandler(None, 1);
            HANDLER.call_once(|| {
                SetConsoleCtrlHandler(Some(on_ctrl), 1);
            });
            // A process has one console at a time. A packaged Inkreel has none; one started from
            // a terminal leaves that terminal briefly and comes back.
            let had_console = GetConsoleCP() != 0;
            // Changing consoles can reset where our own output goes (a log file, a pipe): note
            // it now and put it back afterwards.
            let std = [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE].map(|which| (which, GetStdHandle(which)));
            let come_back = || {
                if had_console {
                    AttachConsole(ATTACH_PARENT_PROCESS);
                }
                for (which, handle) in std {
                    SetStdHandle(which, handle);
                }
            };
            FreeConsole();
            if AttachConsole(pid) == 0 {
                come_back();
                return false;
            }
            // The key press goes to every process in that console, which now includes us.
            SWALLOW.store(true, Ordering::SeqCst);
            let sent = GenerateConsoleCtrlEvent(CTRL_C_EVENT, 0) != 0;
            // Our own copy of the key press arrives on a new thread; give it time to land.
            std::thread::sleep(Duration::from_millis(150));
            FreeConsole();
            SWALLOW.store(false, Ordering::SeqCst);
            come_back();
            sent
        }
    }

    /// A directory junction: like a symlink to a folder, but any user may make one.
    pub fn dir_link(target: &Path, link: &Path) -> io::Result<()> {
        let out = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .creation_flags(CREATE_NO_WINDOW)
            .output()?;
        if out.status.success() && link.symlink_metadata().is_ok() {
            Ok(())
        } else {
            Err(io::Error::other(format!("mklink /J failed: {}", String::from_utf8_lossy(&out.stderr).trim())))
        }
    }

    pub fn remove_dir_link(link: &Path) -> io::Result<()> {
        std::fs::remove_dir(link).or_else(|_| std::fs::remove_file(link))
    }
}

fn free_port() -> Result<u16> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    Ok(listener.local_addr()?.port())
}

#[cfg(test)]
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

    fn wait_for(what: &str, secs: u64, mut done: impl FnMut() -> bool) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(secs);
        while !done() {
            assert!(std::time::Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    /// The real thing with a real JVM: asked to stop, Java runs its shutdown hooks (which is what
    /// closes the runner's database) and exits by itself. Skipped where no `java` is installed.
    #[test]
    fn java_asked_to_stop_runs_its_shutdown_hooks() {
        let java = if cfg!(windows) { "java.exe" } else { "java" };
        if std::process::Command::new(java).arg("-version").output().is_err() {
            eprintln!("skipped: no java on PATH");
            return;
        }
        let dir = tempdir("stop");
        std::fs::write(
            dir.join("Hook.java"),
            r#"import java.nio.file.*;
public class Hook {
    public static void main(String[] a) throws Exception {
        Path dir = Paths.get(a[0]);
        Runtime.getRuntime().addShutdownHook(new Thread(() -> {
            try { Files.writeString(dir.resolve("stopped"), "clean"); } catch (Exception e) {}
        }));
        Files.writeString(dir.resolve("started"), "x");
        Thread.sleep(60000);
    }
}"#,
        )
        .unwrap();
        let mut cmd = std::process::Command::new(java);
        cmd.arg(dir.join("Hook.java")).arg(&dir).stdin(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(super::platform::CREATE_NO_WINDOW);
        }
        #[cfg(windows)]
        let _ctrl_c = super::platform::let_ctrl_c_reach_children();
        let mut child = cmd.spawn().unwrap();
        #[cfg(windows)]
        drop(_ctrl_c);
        wait_for("java to start", 60, || dir.join("started").is_file());
        assert!(super::platform::ask_to_stop(child.id()), "the request to stop wasn't delivered");
        wait_for("java to exit", 20, || child.try_wait().unwrap().is_some());
        assert_eq!(std::fs::read_to_string(dir.join("stopped")).unwrap(), "clean");
    }

    /// macOS: the watcher ends the child once the parent is gone, and not before.
    #[cfg(unix)]
    #[test]
    fn a_child_ends_when_its_parent_is_gone() {
        use std::process::Command;
        let mut parent = Command::new("sleep").arg("60").spawn().unwrap();
        let mut child = Command::new("sleep").arg("60").spawn().unwrap();
        super::platform::end_with(parent.id(), child.id()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1500));
        assert!(child.try_wait().unwrap().is_none(), "the child was ended while its parent lived");
        parent.kill().unwrap();
        parent.wait().unwrap();
        wait_for("the child to end", 10, || child.try_wait().unwrap().is_some());
    }

    #[cfg(windows)]
    fn long_running() -> std::process::Child {
        use std::os::windows::process::CommandExt;
        let _ctrl_c = super::platform::let_ctrl_c_reach_children();
        std::process::Command::new("ping")
            .args(["-n", "60", "127.0.0.1"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .creation_flags(super::platform::CREATE_NO_WINDOW)
            .spawn()
            .unwrap()
    }

    /// Windows: closing the job (which is what happens when Inkreel ends, however it ends) ends
    /// the process in it.
    #[cfg(windows)]
    #[test]
    fn closing_the_job_ends_the_process() {
        use std::os::windows::io::AsRawHandle;
        let mut child = long_running();
        let job = super::platform::Job::ending_with_us(child.as_raw_handle()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(child.try_wait().unwrap().is_none());
        drop(job);
        wait_for("the process to end", 10, || child.try_wait().unwrap().is_some());
    }

    /// Windows: a Ctrl+C in the hidden console reaches the process, and doesn't end the caller.
    #[cfg(windows)]
    #[test]
    fn ctrl_c_reaches_a_console_program() {
        let mut child = long_running();
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert!(super::platform::ask_to_stop(child.id()));
        wait_for("the process to end", 10, || child.try_wait().unwrap().is_some());
    }
}
