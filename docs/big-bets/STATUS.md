# Job 04: Inkreel for Windows and Mac — STATUS (round 1, 2026-12-23)
Branch `big-bets/job-04`, worktree /home/user/repo/.claude/worktrees/agent-a9eb561247e458762 (base `library-search`). Never pushed.
J = /tmp/claude-0/s/544548556366/scratchpad/big-bets/jobs/04 (scripts/, logs/, page/, msys/, dl/, wine/, wine32/, target*/).

## Hard limit of this round
No Windows or Mac machine, and pushing is refused, so GitHub Actions never ran. Nothing here ran on real Windows or macOS.

## Done (code, all committed)
- crates/runner/src/process.rs: `platform` module per system.
  - Windows: job object with KILL_ON_JOB_CLOSE held by `Runner` (engine + its Chromium end with Inkreel); clean stop = Ctrl+C in Java's hidden console (CREATE_NO_WINDOW, AttachConsole, GenerateConsoleCtrlEvent, own handler swallows our copy, std handles restored), fallback kill after 5 s; `stop_in_background` waits up to 3 s on Windows; shared browser folder = junction (`cmd /C mklink /J`), falls back to a per-Profile folder.
  - macOS: `/bin/sh` watcher ends Java when Inkreel's pid is gone. Linux unchanged (PDEATHSIG).
  - New tests: java shutdown hook (all systems, skipped without java), watcher (unix), job + Ctrl+C (windows).
- app/src/books/pdf.rs: `asset_for(os, arch)` with pins for linux x64/arm64, windows x64/arm64, macos arm64/x64.
- Novels: `--embed <HWND>` in crates/novel-reader (wry `build_as_child`), app passes the Win32 handle, Settings switch shown on Windows; macOS own window only; `windows_subsystem = "windows"` for release builds of both programs.
- app/src/app_update.rs: update notice links to the system's installer asset (no self-install).
- packaging/windows/: build.sh (MSYS2 on Windows, or cross on Linux), inkreel.nsi, pins.sh, mingw-libs.txt. assets/icons/inkreel.ico.
- packaging/macos/: build.sh (.app + .dmg, ad hoc or Developer ID + notarytool), Info.plist, entitlements.plist, pins.sh.
- .github/workflows/desktop.yml: windows-latest, macos-latest (arm64), macos-15-intel, plus Linux pictures. Triggers: tags v*, push to big-bets/job-04, PRs touching those paths, manual.
- dev/ci/make-fixtures.py: generated CBZ/PDF/EPUB + autopilot run1/run2.

## Measured here (commands in J/scripts; logs in J/logs)
- `. scripts/winenv.sh; cargo check --workspace --tests --offline --target x86_64-pc-windows-gnu` → 0 errors, 0 warnings, all 5 crates, against real MSYS2 dav1d 1.5.5 + libarchive 3.8.12 (msys/root; pins in packaging/windows/mingw-libs.txt).
- Windows test programs linked with mingw-w64 gcc 13 for tachibk, inkreel-core, inkreel-runner, inkreel-novel. NOT the app (inkreel.exe): its release build was stopped for time, so linking the app is unverified.
- Under Wine 9.0 (`scripts/wine.sh <exe>`): tachibk 9/9; inkreel-novel 5/5; inkreel-core 45/46; inkreel-runner 24 pass, 4 fail, 1 ignored. Total 83 pass, 5 fail.
  - PASS closing_the_job_ends_the_process, ctrl_c_reaches_a_console_program.
  - PASS java_asked_to_stop_runs_its_shutdown_hooks with the real Temurin 25 Windows JVM under Wine (logs/wine-java-hook.log, 14.6 s). In the plain run it is skipped (no java.exe on Wine's PATH).
  - FAIL x4 junction tests: Wine's cmd can't do `mklink /J` ("Failed to open"). Unknown on real Windows.
  - FAIL core `library::tests::a_category_can_be_hidden_and_an_older_profile_gains_the_column`: "database is locked" when 4 connections open an old Profile at once; 4 of 4 runs. Existing test, passes on Linux. Wine or a real Windows problem: unknown.
- Installer: `scripts/installer-test.sh nsis/setup-test.exe` under 32-bit Wine → 20/20 (install, Start menu, Installed-apps key, install over an older copy removes old jar/runtime file, uninstall leaves the reader's data, books and a foreign file). Payload was stand-in files, not the real app. First attempt left inkreel.ico behind because Wine's menu builder still had it open; test now waits 5 s. Could happen with Explorer too: unverified.
- Cross-linked Windows Java runtime on Linux: 114 MB, `java.exe -version` runs under Wine. Found: Temurin 25 JDK zips have no jmods; build.sh now uses the separate pinned jmods archive on Linux.
- CI autopilot scripts on Linux (existing /target/release/inkreel, Xvfb, tiny-skia, INKREEL_PDFIUM set because the sandbox proxy blocks the app's own download): run1 + run2 exit 0, 11 screenshots, CBZ reopens at page 3 of 6 (logs/linux-run*.log, fixtures/shots).
- PDFium: 6 archives downloaded, the 2 existing pins match, 4 new sums recorded (J/pdfium).
- macOS `cargo check --target aarch64-apple-darwin` (`. scripts/macenv.sh`, zig cc for the C parts): see "Latest" below.
- Linux `cargo test -p inkreel-runner --lib`: see "Latest" below.

## Unverified until CI runs
Everything on real Windows/macOS: MSYS2 build on windows-latest; app exe link; WebView2 novel window and HWND embedding; Ctrl+C stop and job object with the real engine + Chromium; junction; PDFium dll load; NSIS with the real payload and Explorer; the whole macOS path (compile+link, objc/WebKit, dylibbundler, codesign, hdiutil, watcher, PDFium dylib, novel window, Intel runner label `macos-15-intel`); the autopilot on both; start time/memory/scrolling.

## Not done
Self-installing updates; signing (Windows not wired at all); exe icon resource; universal Mac binary; embedded novels on macOS; CBR in the CI script; browse + download in the CI script; screenshot comparison across systems.

## Next round
1. Push, read the first CI run, fix in order: Windows build → tests → autopilot → installer; then macOS.
2. Decide the SQLite "database is locked" failure on real Windows (busy_timeout before migration?).
3. If junction via cmd fails anywhere, write the reparse point directly (FSCTL_SET_REPARSE_POINT).
4. Self-update: download installer + .sha256 from the release, verify, run `/S` (Windows) / replace the .app (macOS). Needs signing first.

## Needs the owner
- Push `big-bets/job-04` (or allow pushing) so `.github/workflows/desktop.yml` runs.
- Confirm the Windows installer is back on (parked in docs/PROGRESS.md).
- Signing accounts: Apple Developer Program (~$99/yr); SignPath (free for accepted open source) or Azure Artifact Signing (~$10/month). Secrets the Mac script reads: MACOS_SIGN_IDENTITY, APPLE_ID, APPLE_TEAM_ID, APPLE_APP_PASSWORD.

## Latest
- 16:12 Linux `cargo test --release -p inkreel-runner --lib`: 27 passed, 0 failed, 1 ignored (incl. the new watcher and java-hook tests, system Java 21).
- 16:20 (round end) macOS check still running on the overloaded machine (load 30): 206 crates checked with no error, incl. ring, sqlite and dav1d-sys build steps and `tachibk`; the other four Inkreel crates not reached yet. Linux `cargo check --workspace --tests` (the app's Linux paths after my edits) also still running. `scripts/finish.sh` is waiting for both and appends their results below and into page/index.html. If no line follows, they never finished: rerun `. scripts/macenv.sh; cargo check --workspace --tests --offline --target aarch64-apple-darwin`.
- Last commit: 5c7c699.

# Round 2 (2026-12-23, from 16:20)
Asked: (1) record macOS/Linux checks, (2) build inkreel.exe + inkreel-novel.exe and the real installer, (3) run the real app under Wine with the autopilot, (4) decide the "database is locked" failure.

## Done / measured
- (1) macOS: `cargo check --workspace --tests --offline --target aarch64-apple-darwin` FINISHED rc=0 (31 min 43 s wall): all 5 Inkreel crates type-check, 0 errors; only note is cargo's future-incompat warning for dependency `block v0.1.6`. Nothing linked. (logs/check-mac-3.log). x86_64-apple-darwin not run.
- (4) "database is locked": ours, not Wine's. SQLite doesn't use the busy timeout where waiting could deadlock (bundled sqlite3.c: RESERVED lock "busy-handler ... not when obtaining the RESERVED lock"; btree loop only retries while `inTransaction==TRANS_NONE`). 4 openers on a pre-WAL database race; Wine's timing makes it lose every time, Linux rarely. Measured with the old pattern (ignored test `busy_without_waiting`, 100 rounds each): Linux 0, 0, 1 refused → 1 of 300 rounds. Fix: `while_busy` retry (5 s) around the WAL switch, schema and column migration in ProfileStore::open and Profiles::open (commit 53b1bc5). Linux core tests after the fix: 46/46 (target-linux). Wine after the fix: see logs/sqlite-wine.log (lines below when done).
- Packaging pipeline run end to end on Linux with stand-in programs (test exes) and the REAL runtime, jar, PDFium: app folder 307 MB, setup.exe 186 MB (makensis took ~10 min on the loaded box). Found + fixed: MSYS2 meta-package without a mingw64 folder broke unpacking. New: `INKREEL_WIN_BIN` to package programs built elsewhere; programs are stripped.
- Engine under Wine: the packaged Windows java.exe + Suwayomi jar started under Wine 9.0 crashes in `java.net.NetworkInterface.getAll` (0xc06d007f = a Windows function Wine doesn't have), called while seeding SecureRandom (logs/wine-engine.log, logs/wine-engine-hs_err.log). So the engine cannot be shown under this Wine; that is Wine, not Inkreel. Real Windows: unverified.

## Running when written (scripts record their own results)
- Windows build of the app: `cargo build --locked --config 'profile.dev.package."*".opt-level=1' --config profile.dev.debug=0 --target x86_64-pc-windows-gnu -p inkreel -p inkreel-novel` (quick build, not release; log logs/win-app-build.log). ~10 crates/minute of ~518 on the loaded machine.
- `scripts/round2.sh` waits for it, then: app folder (build.sh --no-installer) → `scripts/wine-app.sh run1|run2` (demo backup C:\demo, shots in wine/drive_c/shots, logs/wine-app-run*.log, leftover-process check) → real installer → `scripts/installer-test.sh` → `scripts/record.py` (rewrites results.json and page/index.html). Progress: logs/round2.log (ends with DONE).
- `scripts/bg2.sh`: Windows core tests under Wine x5 + the measurement, then (after the Windows build) Linux `cargo check --workspace --tests` → logs/linux-check2.log.
- 16:52 Wine after the SQLite fix: core 46/46 in 5 runs of 5 (logs/sqlite-wine.log). Old pattern under Wine: refused in 56 of 100 rounds. Wine total now 84 pass / 4 fail (the 4 junction tests).
- 16:46 Installer test with the real 307 MB payload except the two programs (stand-ins): 20/20 under 32-bit Wine (logs/installer-test-standin.log; nsis/setup-standin-exes.exe, 186 MB).
- results.json + scripts/record.py + scripts/page.py now produce page/index.html; record.py is rerun by round2.sh and bg2.sh as results arrive.
- 16:57 (round 2 end) Windows build of the app at 216 of ~518 crates, no error; about 30 more minutes at this load. NOT done in this round: inkreel.exe, the installer with the real programs, the app under Wine. round2.sh and bg2.sh are still running and will fill results.json, page/index.html and logs/round2.log by themselves. If logs/round2.log doesn't end with DONE, rerun `scripts/round2.sh` (it waits for `rc=` in logs/win-app-build.log; restart the build with the command above if it died; the mac check is finished so nothing is paused any more).
- Last commit: 53b1bc5 on big-bets/job-04.
## Next round
1. Read logs/round2.log and the page; fix whatever the Wine run of the app shows (first ever start of the Windows program).
2. Engine under Wine is blocked by Wine itself (NetworkInterface.getAll); only real Windows can show engine start/stop.
3. Still needs the owner: push the branch so desktop.yml runs; installer un-parked; signing accounts.

# Round 3 (2026-12-23, from 17:43)
- Round-2 scripts finished (logs/round2.log ends DONE). Windows build of the app: rc=0 (quick build: deps opt-level 1, no debug info; not the release CI makes). inkreel.exe 57 MB, inkreel-novel.exe 8 MB after strip (copies in keep/). App folder 307 MB → dist/Inkreel-1.3.0-windows-x64-setup.exe 210 MB.
- The 4 installer failures (first install: exit code, uninstall.exe, Start menu, registry) were the DISK BEING FULL at 17:20 (the Linux check died with "No space left on device" in the same minute; the test took 2 minutes in all, so no timeout). Nothing wrong in the installer. After freeing 7 GB: `scripts/installer-test.sh dist/...setup.exe` → 20/20 with the real programs (logs/installer-test-real.log; the failed run is logs/installer-test-real-diskfull.log). The test now prints the exit code and allows 900 s.
- Real Windows program under Wine 9.0 (`scripts/wine-app.sh run1|run2`, software drawing, autopilot scripts in wine/drive_c/demo): both runs exit 0, 6 + 2 screenshots, 0 processes left 8 s after each. Run 1: Profile from demo.tachibk (18 manga), local folder added, CBZ read to page 3 of 14. Run 2: same Profile, book reopens at page 3 of 14.
  - First attempt (17:11) drew most text blank: the Wine prefix had no fonts and the dark theme uses the system sans-serif (Font::DEFAULT); only Literata (bundled) text showed. After copying Liberation Sans into wine/drive_c/windows/Fonts everything draws (logs/wine-app-run*-nofonts.log = first attempt). Not changed in code: real Windows always has Segoe UI/Arial; bundling a sans font is the owner's call.
  - Engine: java.exe started inside the job object (JVM log shows it querying the job), then exited 1 (Wine's missing NetworkInterface call); the app showed "Sources aren't available: the extension runner did not start" and carried on. Engine start/stop stays unverified.
  - `mklink /J` refused by Wine on every engine start; app carried on with a per-Profile folder (the fallback path works).
  - Novel window not tried: Wine has no WebView2.
- Disk: deleted target-mac, zig, target/release, target/debug, JDK unpacks, msys/pkgs. Job dir now ~8 GB (target 3.8 G is the Windows build; delete it too if space is needed, keep/ has the two programs).
- FOUND + FIXED (commit 46c2e06): opening a novel under Wine made inkreel-novel.exe exit 0xC0000135 = DLL not found: the MinGW build imports WebView2Loader.dll and the package lacked it. Would have broken novels on every real Windows install. build.sh now copies it from `<target>/build/webview2-com-sys-*/out/x64/` (or WEBVIEW2_LOADER); the old guard never fired (grep -q + pipefail). With the DLL in place the helper starts and reports "WebView2 error ... File not found" (Wine has no WebView2 runtime).
- FOUND + FIXED (same commit): that report arrives on stdout, the app only classified stderr, so the reader saw "the novel reader stopped (exit code 1)". app/src/novel.rs now also classifies what the helper said → the WebView2 install hint. New unit-test line in novel.rs; NOT run (app tests need a full Linux debug build), only type-checked on Linux and Windows.
- Linux: `CARGO_TARGET_DIR=$J/target-linux cargo check --workspace --tests --offline` rc=0, 0 errors, 0 warnings, with the latest source (logs/linux-check2.log; the 17:20 attempt had died of the full disk).
- Mistake of mine: freeing disk I deleted target/debug (host build scripts and proc-macros), so the small rebuild of inkreel.exe with the novel fix became a full rebuild (logs/win-app-build3.log).
- 18:02 Installer rebuilt with WebView2Loader.dll (dist/, 210 MB) and retested under 32-bit Wine: 23/23 (the test now also looks for WebView2Loader.dll, libdav1d-7.dll, libarchive-13.dll). It contains the inkreel.exe from before the novel-hint fix.
- Still running at round end: rebuild of inkreel.exe (logs/win-app-build3.log), then `scripts/round3.sh`: restage, `wine-app.sh run3` (opens an EPUB; expect the WebView2 hint, shot w20-novel), rebuild + retest the installer, record, append a line here. logs/round3.log ends with DONE.
- Not run: the app's own unit tests on Linux (`cargo test -p inkreel`), incl. the new classify and installer-asset tests; x86_64-apple-darwin check.
- Last commit: see `git log -1` on big-bets/job-04 (b… "CI: the Windows install check also looks for WebView2Loader.dll").
## Next round
1. Read logs/round3.log; run `cargo test -p inkreel` on Linux.
2. Owner decisions: push the branch (CI), bundled sans font, installer un-parked, signing.
- 18:22 round3.sh: left running: 0 18:21 installer rc=0 18:22 installer test: 23 pass, 0 fail 

# Round 4 (2026-12-28): first runs on real Windows and real macOS
Branch pushed to origin (github.com/crqzyexprees/inkreel, branch big-bets/job-04). Workflow "Windows and macOS" (.github/workflows/desktop.yml).
Last full run: **52400770285** on commit 713c93f. Logs and artifacts kept in $J/ci/ (not in git). Watch with `gh run view <id> -R crqzyexprees/inkreel`; $J/scripts/ci.sh <id> prints one line per job (the step name it shows lags by minutes).

## Results per platform (run 52400770285)
| | Real Windows (windows-latest, MSYS2 MINGW64) | Real macOS arm64 (macos-latest) | macOS Intel (macos-15-intel) | Linux (ubuntu-24.04) |
|---|---|---|---|---|
| Build | pass, release; app folder 348 MB | pass; Inkreel.app 351 MB, ad-hoc signed only | not reached | pass |
| Tests | 149/149 (app 61, core 46, runner 28, tachibk 9, novel 5) | 148/148 (runner 27) | not reached | not run in this workflow |
| Autopilot (run1 + run2) | exit 0 twice, 11 screenshots, CBZ + PDF read, reopen at page 3 of 6, no java/inkreel left after 6 s | same, run from the app copied out of the .dmg; 11 screenshots | not reached | pass, 11 screenshots |
| Installer | Inkreel-1.3.0-windows-x64-setup.exe 198 MB (207,288,716 bytes, sha256 af0d8031…743f): install, install over, installed copy starts and draws, uninstall, data and books kept: all pass | Inkreel-1.3.0-macos-arm64.dmg 237 MB; mounted, app copied out and run | not reached | n/a |
| Engine with real Java | starts ("extension runner ready", "Sources ready"); gone after quit; test java_asked_to_stop_runs_its_shutdown_hooks passes; job-object test passes | starts; gone after quit | not reached | starts |
| Novels | **FAIL**: "waitfor novel" timed out after 240 s twice, no error logged, helper never sent Ready. The job is still green because the autopilot only warns on a wait timeout | pass: opened in its own window, page 2/8 after ArrowRight | not reached | pass |
Intel Mac at the time of writing: in_progress - Libraries. In three runs it either got no machine ("not acquired by Runner of type hosted") or sat in the "Libraries" step (brew install dav1d libarchive pkgconf dylibbundler) for 20+ minutes, probably building from source.
macOS cosmetic: the dark theme's default font comes out as a monospace face on the Mac (see screenshots in $J/ci/art/mac5).

## What the real machines found, in order (one commit each)
1. 31d1d0c MSYS2 MINGW64 no longer has mingw-w64-x86_64-nsis → NSIS from the runner's Windows install (choco if absent); build.sh finds makensis in Program Files. Same commit removes hs_err_pid*.log (Java crash logs from Wine that I had committed by mistake with git add -A in 46c2e06; they were pushed and are still in history) and ignores them.
2. 3433d5e Linux picture job needed libxkbcommon-x11-0.
3. f39720a, fa57e97 CI: later steps run after a failed test step (if: !cancelled()), cache kept on failure, --no-fail-fast.
4. f2d3ab9 Windows: set_modified through a read-only handle is "Access is denied" → cache "just read" marks never worked on Windows (2 app tests). Now opens for write. app/src/pages.rs, app/src/books/archive.rs.
5. 11032a6 build.sh: WebView2Loader.dll lives in build/webview2-com-sys/<hash>/out with newer cargo → found with find.
6. c93f8b3 Ctrl+C was ignored on the test machine (inherited "ignore" flag): neither ping nor Java ended (2 runner tests) → switch it on before starting a child.
7. 713c93f With it on, the key press also ended the sender (test exe and inkreel.exe exit 0xC000013A; our handler did not save us on real Windows, it did under Wine) → Inkreel ignores Ctrl+C while and after pressing it; on only while a child starts; one lock (platform::CTRL_C). Side effect: after the first engine stop, Ctrl+C in a terminal no longer ends a dev build of Inkreel on Windows.
8. 218d92a PowerShell "$pass:" parse error in the install check.
Mistake of mine: I cancelled run 52392517634 believing the test step hung; the step name shown by the API was just stale (it was already driving the app). Cost about 25 minutes. Each push also cancels the run in progress (concurrency group), so docs-only pushes use [skip ci].

## Still failing / not known
- Novels on real Windows (above). Next: run with RUST_LOG=inkreel=debug so the helper's stderr is logged; check WebView2 user-data folder (defaults to beside the exe) and whether the helper needs a message pump before Ready; make the autopilot exit non-zero on a wait timeout so CI goes red.
- Intel Mac never finished. Next: cache or bottle the brew step, or drop to arm64 + a universal build.
- Not shown: whether Java left by Ctrl+C or was killed after 5 s when the real app quit (log it); junction; Chromium children; GPU drawing; signing; SmartScreen/Gatekeeper; performance.
- Local Wine results from rounds 1 to 3 are unchanged; Wine runner test for Ctrl+C and job object re-run after change 7: 2/2 pass.
