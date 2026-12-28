# Job 08: private sync that never loses your place — STATUS (after round 3, 2026-12-23)

Branch `big-bets/job-08` (worktree /home/user/repo/.claude/worktrees/agent-acc7368a34ea06c6b), base `library-search`. Never pushed.
Build: `CARGO_TARGET_DIR=<job dir>/target cargo build --release -j2 -p inkreel` (app; about 25 min on the loaded machine) and `<job dir>/target2` for core/tachibk tests and examples (two target folders so the app build doesn't block tests).

## Done
Round 1: registers + newest-wins merge, encrypted padded files (XChaCha20-Poly1305), simulator, Profile database layer, tachibk sync fields, one-chapter Komikku rule, design doc.
Round 2:
- `SharedClock` (`sync/mod.rs`): stamps use a shared time = own clock + offset that only moves forward (to the newest stamp seen; over a backwards clock jump), and counts by time-since-start while the computer stays on (Linux: /proc/uptime + boot id). Persisted in setting `sync_clock`.
- Small change files (`sync/store.rs`): `sync_reg.out` marks registers not yet in this device's files; a sync writes only those as a new small file; whole state again after 24 small files or when changes exceed an eighth of the state (min 64); files already merged are skipped (setting `sync_seen`: name, length, first 24 bytes).
- Edit info and saved searches are synced, with removal records.
- Settings → Sync card (`app/src/screens/settings.rs`): folder, key, New key, Sync now, last sync or error (`ProfileStore::sync_now`, setting `sync_last`). Autopilot: `sync-folder`, `sync-key <key>|new`, `sync-now`.
- Whole-file Komikku bridge `sync::komikku::bridge_backup` + stand-in phone tool `examples/komikku_bridge.rs`.

Round 3:
- Komikku bridge keeps the file byte for byte: `tachibk::raw::patch_chapters` / `patch_file` rewrite only chapter fields 4, 5, 6, 11, 12 of the chapters that must change; `sync::komikku::bridge_file(store, file_bytes, now)` uses it. Test `patching_a_chapter_keeps_unknown_fields_byte_for_byte` (made-up file with unknown fields at top, manga and chapter level; no real Komikku/Mihon backup is in the repo: `INKREEL_TEST_BACKUP` is unset). Bridge still NOT in Settings (no real Komikku run).
- Sync on opening a Profile (`Message::AutoSynced`, off the UI thread) and on leaving it / closing the app (`sync_in_background`, waits at most 4 s on close). Failure: logged + shown in Settings → Sync, never a dialog. One sync at a time (mutex in `sync_folder_inner`). `ProfileStore::sync_auto`.
- Time-since-start: Linux run; Windows (`GetTickCount64` + registry BootId via `reg query`) and macOS (`mach_continuous_time` + `kern.bootsessionuuid`) behind cfg. NEITHER compile-checked: the Windows cross check (`cargo check -p inkreel-core --target x86_64-pc-windows-gnu`, mingw is installed) stopped with "No space left on device" on the shared disk; no macOS toolchain. Do the Windows check first next round.
- App rebuilt (12m52s) with everything; app tests: `cargo test --release -p inkreel` → 60 passed, 0 failed, 2 ignored. Core 58 passed, tachibk 11 passed.
- Real app driven again, nobody presses Sync now: `<job dir>/drive3/run.sh` → 5 runs exit 0, shots in `drive3/shots/`: B shows the title edited on A ("My own title for Manga 1") and "Continue: Chapter 2 · page 13"; with an unreachable folder the Profile opens and Settings says "Last sync failed just now: No such file or directory".
- Disk: the shared disk filled during this round (3.6 GB free at one point). `target2` was deleted; example binaries kept in `<job dir>/bin/` (komikku_bridge, sync_bench, sync_sim). Only `<job dir>/target` remains (2.2 GB).

## Measured
`<job dir>/sync_sim_bin2 1000000 3` (= `cargo run --release -p inkreel-core --example sync_sim -- 1000000 3`), full output `sim-1M.log` (round 1: `sim-1M-round1.log`):
SIMLOG
- Inkreel, shared clock, faults + wrong clocks (half set while off, half while on): 1000000 schedules (seeds 0..1000000), 18752147 changes, 21197574 syncs, 2166403 crashes, 27498636 bad or other-Profile files skipped, 2401147 restores of an old copy, 1766 s
-   devices that ended different: 0   a change lost to one its author had seen: 0   damaged file accepted: 0   final value not the last by true time: 243952 (24.395%)   first failing seed: None
- Inkreel, shared clock, faults + wrong clocks, all set while the computer is off: 50000 schedules (seeds 0..50000), 937879 changes, 1060381 syncs, 107760 crashes, 1375276 bad or other-Profile files skipped, 119785 restores of an old copy, 66 s
-   devices that ended different: 0   a change lost to one its author had seen: 0   damaged file accepted: 0   final value not the last by true time: 17048 (34.096%)   first failing seed: None
- Inkreel, shared clock, faults + wrong clocks, all set while the computer is on: 50000 schedules (seeds 0..50000), 937604 changes, 1060216 syncs, 107961 crashes, 1376090 bad or other-Profile files skipped, 119926 restores of an old copy, 61 s
-   devices that ended different: 0   a change lost to one its author had seen: 0   damaged file accepted: 0   final value not the last by true time: 4006 (8.012%)   first failing seed: None
- Inkreel, raw device clocks (round 1), faults + wrong clocks: 50000 schedules (seeds 0..50000), 937958 changes, 1059974 syncs, 107941 crashes, 1374383 bad or other-Profile files skipped, 119991 restores of an old copy, 41 s
-   devices that ended different: 0   a change lost to one its author had seen: 0   damaged file accepted: 0   final value not the last by true time: 19739 (39.478%)   first failing seed: None
- Inkreel, shared clock, faults, right clocks: 50000 schedules (seeds 0..50000), 938262 changes, 1060261 syncs, 108525 crashes, 1374600 bad or other-Profile files skipped, 119854 restores of an old copy, 44 s
-   devices that ended different: 0   a change lost to one its author had seen: 0   damaged file accepted: 0   final value not the last by true time: 0 (0.000%)   first failing seed: None
- Komikku tie rule, no faults (comparison): 50000 schedules (seeds 0..50000), 1000734 changes, 1060199 syncs, 0 crashes, 1060199 bad or other-Profile files skipped, 0 restores of an old copy, 53 s
-   devices that ended different: 26648   a change lost to one its author had seen: 0   damaged file accepted: 0   final value not the last by true time: 36139 (72.278%)   first failing seed: Some(0)

10,000-manga Library (made up, for time/size only; load ~20), `TMPDIR=<job dir> target2/release/examples/sync_bench` → `bench-10k-round2.log` (round 1 in brackets):
- A first sync 2.82 s, 1,441,832 bytes, 120,008 registers [4.28 s]; B first sync 6.81 s [10.25 s]
- normal sync after one chapter's page changed: B 0.84 s, writes 4,136 bytes [2.49 s, 1,441,832 bytes]; A 2.39 s (reads B's whole first file once), writes 4,136 bytes [2.53 s]
- nothing new: 0.61–1.56 s, nothing written [1.86–2.13 s]

Real app, two data folders, one shared folder: `<job dir>/drive/run.sh` (xvfb, tiny-skia, autopilot scripts a1/a2/b1.txt) → all three runs exit 0, 7 screenshots in `drive/shots/`. Computer B (new empty Profile, same key) shows Manga 1 with "Continue: Chapter 2 · page 13". The reading on A was done by `komikku_bridge inkreel-read` (no Sources in the sandbox), everything else through the app. The app binary used was built just before Edit info/saved searches were added to sync (commit after it changes only core); rebuild to have them in the app.

Komikku bridge through a local WebDAV stand-in (`webdav.py`: GET/ETag, PUT/If-Match) and a stand-in phone applying Komikku's rule: `<job dir>/bridge-test.sh` → `bridge-test.log`. Tie case: the phone keeps its older page after round 1 (versions tie at 1), takes Inkreel's after round 2 (version 2); phone's later reading is taken by Inkreel; stale PUT gets 412.

Tests: see round 3 above (58 + 11 + 60 passed).

## Not done / next
1. Komikku for real: a real Komikku or Mihon file through the byte-for-byte test, real WebDAV client in the app, bridge switch in Settings with the plain warning, a real Komikku build (no emulator possible here).
2. Compile-check Windows and macOS time-since-start; sync on a timer / when a chapter closes; a folder picker button.
3. More registers: Trackers (unlink removal), page bookmarks, Local Library places by fingerprint, viewer flags, picked cover files.
4. Time-since-start on Windows/macOS; direct connection without a folder.
5. Capture cost: comparing the whole Library each sync is most of the 0.6–0.8 s at 10,000 manga.
6. Sum Reading Time across devices.
7. docs/PROGRESS.md not updated for sync yet.

## Needs the owner
- Confirm sync is back on (on hold since 2026-12-20; Start on this job was taken as yes).
- Review `docs/sync-design.md`; decide whether to publish it for outside review.
- Decide whether to offer Komikku the tie fix (nothing was sent anywhere).
- A phone or emulator with a Komikku build after 2026-12-19 for the real test.
Last commit: b6d1597 on big-bets/job-08
