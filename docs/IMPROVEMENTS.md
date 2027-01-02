# Improvements

Audited 2027-01-01 against `main` (`f3a9ab3`). This file is the catalog of remaining work. Feature history stays in `docs/PROGRESS.md`. Nothing here is implemented yet. Two cleanup items were done on 2027-01-01 and removed from this file: the stale merged-manga text in the README and PROGRESS, and `.gitignore` now skipping `venv/` and `hs_err_pid*.log`.

The first save was a short synthesis. Four read-only audits were run beside it: core and tachibk; the app runtime, reader, books, and phone sync; the app UI; and the runner, slim engine, novel reader, packaging, and CI. The first three finished. Their reports were checked against the source, and the findings that held are below, first as a short priority list and then in detail under "Checked from the subagent reports". The fourth audit stopped on a usage limit and left no finished report, so runner, novel-reader, and packaging items appear here only where this file already cites the code. Claims from those reports that did not match the code are listed at the end and are not findings.

Each item names the code, what goes wrong, and a concrete fix. Items already listed as known limits in `docs/sync-design.md` or `engine/README.md` are included only when a next step is still open.

## Do first

These can lose a download, freeze the window, or let a local or LAN caller tie the app up.

1. Truncate download names by bytes, and refuse Windows device names. `crates/core/src/library.rs` `safe_name` (line 880) and `download_target` (line 283).
2. Bound every archive and backup read, and stop reopening a CBZ for every page. `app/src/downloads.rs` `cbz_read` (line 494), `app/src/books/epub.rs`, `app/src/books/archive.rs`, `crates/tachibk/src/lib.rs` `decode_bytes` (line 502), `crates/core/src/sync/mod.rs` `decode_file` (line 305).
3. Stop an unauthenticated phone upload from occupying a connection slot. `app/src/phone_server.rs` `serve` (line 365).
4. Load the Library off the UI thread. `app/src/app.rs` `Session::reload_library` (line 1496).
5. Make CI fail on clippy and rustfmt. `.github/workflows/ci.yml`.
6. Stop the sync clock from counting the same uptime twice, and stop an out-of-order category membership from becoming a removal. `crates/core/src/sync/mod.rs` `SharedClock`, `crates/core/src/sync/store.rs` `capture_in` and `apply`.
7. Tag runner, repo, and Library Update messages with the Profile they belong to. `app/src/app.rs` `RunnerStarted`, `RunnerStopped`, `RepoAdded`; `app/src/update.rs` `Msg::Done`.

## Correctness

### Download file names

`safe_name` keeps the first 120 Unicode scalar values. Linux `NAME_MAX` is 255 bytes. 120 CJK characters are 360 bytes, and `download_target` then appends `_<chapter id>.cbz`, so the write can fail with `ENAMETOOLONG`.

The comment says the name works on Linux and Windows. The function replaces `\ / : * ? " < > |` and trailing dots, and it does not replace the Windows device names `CON`, `PRN`, `AUX`, `NUL`, `COM1`–`COM9`, and `LPT1`–`LPT9`.

The trim of trailing dots and spaces happens before the 120-character cut (`library.rs` lines 885–886). A name whose 120th character is a dot or a space keeps that ending. On Windows and SMB a trailing dot or space is stripped, so a crafted title can collapse toward `.` or `..`.

Fix: truncate by UTF-8 bytes, leaving room for the `_<id>.cbz` suffix, trim dots and spaces again after the cut, reject `.` and `..`, and map a reserved device name to a prefixed name. Add tests with a long CJK title and with `CON`.

### Local Library locate

`app/src/screens/local.rs` `Msg::Located` (line 289) fingerprints the chosen path and calls `relocate_local_item` only when the fingerprint matches. `crates/core/src/local.rs` `relocate_local_item` (line 368) writes the new path and clears `missing`. It leaves `kind` and `fingerprint` as they were.

The UI check is the real guard. The store method should repeat it, and should refresh `kind` from the new path, so another caller cannot attach progress to a different file.

`file_fingerprint` (line 127) hashes the size plus the first and last 64 KiB. That is fast and documented. Two different files that share a size and those edges would be treated as the same item. A full hash on Locate, where the cost is paid once, would close that case.

`scan` stops at depth 6 (`MAX_DEPTH`, line 116). Folders nested deeper are skipped with no message. Either raise the cap or tell the person how many paths were left out.

The module comment says added folders are watched. The app rescans when the Local tab opens (`app/src/app.rs` around line 1075) and when Rescan is pressed. The scan itself already runs on a blocking worker. Update the comment, or add a real watcher if live updates are wanted.

### Archive and page reads

`cbz_read` opens the file and parses the ZIP central directory on every page. The reader and comic EPUBs both go through it (`app/src/books/mod.rs`). It allocates `entry.size()` from the ZIP header and then reads to the end with no cap.

The same unbounded reads appear in:

- `app/src/books/epub.rs` `read` (a whole spine document into a `String`) and the picture read in `cover`
- `app/src/books/archive.rs` `unpack_into` (every picture written with no per-archive byte limit; the 2 GB trim runs after the unpack) and `first_page` (`uncompress_archive_file` into an unbounded `Vec`)
- `crates/tachibk/src/lib.rs` `Backup::decode_bytes` (gzip expanded with no output limit)
- `crates/core/src/sync/mod.rs` `decode_file` (deflate expanded with no output limit; folder sync already refuses a file larger than 256 MiB before decrypt)

Fix: keep one open archive while a chapter is read; reject an entry whose declared or actual size is past a page limit; cap gzip and deflate output. A comic page of a few tens of megabytes is enough. A backup or sync file can stay under the existing 256 MiB file cap, with a separate expanded-size cap.

`archive.rs` `cache_root` (line 23) and `app/src/books/pdf.rs` `downloaded` (line 43) call `DataDir::default_location()` instead of the data directory the app opened. The normal app opens that same default, so the paths match today. A caller that passes another `DataDir` without setting `INKREEL_DATA_DIR` writes the archive cache and a downloaded PDFium into the real data folder. Pass the active data directory in. The unpacked-archive cache is shared by every Profile under `<data>/cache/archives/`; that sharing is the current design, and it should stay keyed by the archive path, size, and modified time.

`pdf.rs` downloads PDFium from GitHub on first PDF open when the library is not bundled. The AppImage bundles it. A source build on a machine with no network cannot open a PDF until that download has succeeded once. Password-protected PDFs already show a clear message.

### Hidden Profile timing

`crates/core/src/profiles.rs` `unlock_hidden` (line 106) says the time taken says nothing about how many hidden Profiles exist. It hashes a dummy PIN only when there are no hidden Profiles. Otherwise it runs Argon2 once per hidden Profile. The answer can stay the same while the duration grows with the count.

Fix: always run a fixed number of Argon2 checks (the maximum number of hidden Profiles the picker allows, or one check against a stored dummy hash when the count is below that), and keep the existing lockout in `pin_guard`.

### Statement reuse

`ProfileStore::sync_chapters` (`crates/core/src/library.rs` line 598) calls `query_row` and `execute` for every chapter, so SQLite compiles the same SQL again each time. `backup::restore` (`crates/core/src/backup.rs` line 126) does the same inside the manga loop. `set_chapters_read` compiles its `UPDATE` once per id.

`backup::create` already uses `prepare_cached` for the per-manga reads. Use `prepare_cached` in the restore and chapter-sync loops as well.

### Small logic and API nits

- `crates/core/src/migrate.rs` line 77 uses `!(n.chapter_number <= max_read)`. On a NaN chapter number that marks the chapter read, while `>` would not. Chapter numbers from a Source should be finite; still write the comparison as `n.chapter_number > max_read` after rejecting non-finite numbers. Clippy flags the negated form.
- `crates/core/src/watch.rs` `update_failure` (line 104) loads every failure and then searches for one manga. Query that manga directly.
- `crates/runner/src/api.rs` defines `normalize_order` after the test module (line 591). Move it above the tests.
- `app/src/install_all.rs` `uninstalled` (line 36) is used from tests. Production code uses `users_uninstalled`. Either switch the remaining test to the production helper or mark `uninstalled` as test-only.

## Performance

### Library load on the UI thread

`Session::reload_library` runs `library_all`, merged-source queries, categories, and update failures synchronously. Many update paths call it, including reader progress, downloads finishing, and Settings. `app/src/app.rs` already logs an update that stays on the UI thread longer than `SLOW_UPDATE`.

`library_all` (`crates/core/src/library.rs` line 439) runs `LIBRARY_SELECT` (line 117), which uses several correlated subqueries per manga: chapter counts, unread counts, category ids, last read, downloads, bookmarks, and whether reading has started. Each merged manga then calls `fill_merged_counts` (line 766), which gathers that manga's chapters again.

`Session::library_text` (`app/src/app.rs` line 1606) asks SQLite for each Source name and, for a merged manga, for `merge_sources`, the first time Library search runs after a reload. `Session::reuse_cover` (line 1596) reads the manga row from SQLite on the UI thread.

Fix: run the reload on a worker and apply the result as a message; replace the correlated counts with grouped joins; fill merged counts in one pass; cache Source names on the session. `chapter` already has indexes on `(manga_id)` and `(manga_id, read)` (`crates/core/src/schema.rs` lines 85–86). Measure `EXPLAIN QUERY PLAN` on a large Library before adding `(manga_id, bookmark)` or `(manga_id, last_page_read)`.

### Lists drawn in full

- `app/src/screens/library.rs` (line 394) builds a cover card for every manga that passes the current filter, and calls `Session::failure` for each card. `failure` (`app/src/app.rs` line 1517) scans the failure list.
- `app/src/screens/manga.rs` (line 836) builds a row for every shown chapter, and `bookmarks_on` (line 156) scans the manga's page bookmarks for each row.
- `app/src/screens/browse.rs` (line 1037) builds a card for every result loaded so far. More results append as the person scrolls.
- Extensions already shows at most 300 available rows (`app/src/screens/extensions.rs` line 359).

Fix: a windowed list or grid that builds only the visible rows, and a `HashSet` of failing manga ids plus a map from chapter id to bookmark count.

### Caches

When a Profile opens, `app/src/app.rs` (lines 583–588) trims the page cache and `covers/browse` (150 MB). It does not trim `covers/icons/`, `covers/local/`, or `covers/<manga id>.jpg`. A manga cover file is removed in some merge and migrate paths (`remove_cached_cover`), and icon and local-cover files stay until something else deletes them.

`Session::covers` keeps decoded covers in memory. Runner covers are dropped when leaving Browse (`forget_runner_covers`). Manga covers stay for the life of the Profile session.

Fix: the same size-capped trim used for pages, run when a Profile opens, for the icon and local cover folders. Drop decoded manga covers that are not on the current screen once the in-memory set passes a budget.

### Sync lock and close

`docs/sync-design.md` already records these, and the code still matches:

- `sync_merge_with` (`crates/core/src/sync/store.rs` line 911) takes the immediate write lock, then `capture_in` scans the Library. A page-progress write waits on that lock. Measured earlier at 0.6–1.6 s for 10,000 manga when nothing changed.
- Closing the window (`app/src/app.rs` line 665) waits up to 4 seconds for the close sync, and the window does not redraw during that wait.

Fix: capture into memory, then take the lock only to compare and save; on close, start the sync and close the window, finishing the sync in the background with the same durability the design already requires of a crash mid-sync.

Folder sync reads a foreign or undecryptable file in full and does not record it in `sync_seen` (`sync_folder_inner`, around line 1011). The next sync reads that file again. Remember the name, length, and 24-byte head of a file that failed to open, and skip it until those change. A file already in `sync_seen` is skipped after the 24-byte head (lines 1004–1008). The gap is only the file that failed to open.

Removal records in `sync_reg` are kept for good, by design (`docs/sync-design.md`). Compaction is safe only after every device that syncs that Profile has seen the record. Leave compaction until that rule is designed.

## Phone sync and the runner

### LAN server

`PhoneServer::start` (`app/src/phone_server.rs` line 169) binds `0.0.0.0:47821`. The login is HTTP Basic Auth. Settings already shows the generated username and password. A wrong login waits 400 ms and returns the same 401 (`WRONG_LOGIN_PAUSE`, `handle`). There is no lockout after repeated failures, unlike Profile PINs.

`serve` reads a PUT body only when the login matches. After a 401 it still drains up to `MAX_UPLOAD` (256 MiB) so Komikku receives the answer, and that drain holds one of 16 connection slots for up to 180 seconds. Sixteen such connections stall the phone server.

`home_address` (line 423) connects a UDP socket to `10.255.255.255:1` and reports the local address the kernel chose. A VPN or Docker route can make Settings show an address the phone cannot reach.

Fix:

- Answer 401 first, then close, or drain at most a small remainder. Komikku needs the 401; it does not need the server to store the body.
- Count failed logins per client address and pause that address, the same way PIN entry locks.
- Prefer the address of the interface on the same subnet as the default gateway, and let Settings show every candidate when more than one is plausible.
- HTTP on a home LAN is the current Komikku setup. Document that the password crosses the LAN in the clear. TLS is a later option, and only if Komikku can be pointed at it.

The phone file itself is not encrypted. `docs/sync-design.md` already says so, and Settings says so beside each choice.

### Runner

Suwayomi is started on `127.0.0.1` with `authMode=none` (`crates/runner/src/process.rs` line 154). Another program on the same machine can call that port while a Profile is open. Bind stays on loopback, and add a random token that the GraphQL client sends, if Suwayomi's auth mode can be set without breaking extensions.

The built-in browser is on by default (`browser_engine: true`). Cloudflare-protected Sources still fail unless an external FlareSolverr is configured. That gap is already in the v1.4 list (`docs/PROGRESS.md`, item 9).

### Slim engine

`engine/README.md` lists the problems to fix before a real Profile uses `INKREEL_ENGINE=slim`:

- Manga ids last only for one engine run, so a cover cached by that id can belong to another manga after a restart. Browse covers are already stored by Source and address; Library covers that were never saved are still missing after a slim-engine restart (`docs/PROGRESS.md`, merged-manga notes).
- `fetch_manga` with chapters off returns no chapters.
- `setPref` saves in the background, and a stop can kill the engine before the file is written.
- A details URL that differs from the requested URL gets a new id.
- The cookie jar keeps one cookie per host.
- `INKREEL_ENGINE` is read on every call.

`engine/src/Engine.java` adds two more:

- `bytes` (line 104) copies the whole HTTP body to a temp file with no size cap.
- `setPref` (line 94) accepts String, Boolean, and `Set<String>` from the preference's default-value type. Integer and float preferences throw `Unsupported setting type`.

Suwayomi remains the default. These matter when the slim engine is taken off the trial flag.

### Komikku limits that are already designed

These are Komikku merge rules, documented in `crates/core/src/sync/komikku.rs` and `docs/sync-design.md`. They stay open as product limits:

- A category removed here, a manga's last category, a bookmark taken off, and a history entry removed or made earlier are kept here and are not sent, because Komikku would put the old value back.
- Feeds are taken from a phone file that contains them, and none are written back. Komikku drops field 610 on its next upload.
- One phone per Profile.
- Each merged-manga change Komikku cannot keep leaves another dormant issue on the phone. `phone_merge_issued` remembers the issue last sent so the same issue is not sent again while nothing changed. Forgetting the phone server clears that memory (`phone_forget`).

## Product gaps still on the roadmap

From `docs/PROGRESS.md`, still unbuilt:

- Cloudflare without FlareSolverr.
- Windows installer, parked with the slim runner as a default.
- Trackers, parked.
- Smaller comic files, parked.
- Sync registers not carried yet: Trackers, page bookmarks, Local Library places, per-manga reader settings, Source settings, and a picked cover file.
- `app/src/app_update.rs` checks GitHub Releases and opens the download page. It does not download or install an update. That matches the module comment. An in-app update would be new work.

## Build, packaging, and repo hygiene

`.github/workflows/ci.yml` installs the clippy component and then runs `cargo build --workspace --locked` and `cargo test --workspace --locked`. Add `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --locked -- -D warnings` after the current warnings are fixed. There is no `cargo-deny` or `cargo-audit` step, and no `deny.toml`.

`packaging/appimage/io.github.crqzyexprees.inkreel.appdata.xml` hardcodes `<release version="@VERSION@" date="2026-12-04"/>`. The description lists Profiles, Backups, Reading Modes, Downloads, and the Local Library. It omits Sync, phone sync, merged manga, Feed, and Edit info. `docs/PROGRESS.md` already says to bump the release date with the next version.

The AppImage workflow builds on a version tag and uploads an artifact. Creating the GitHub Release is still a manual step, which the workflow comment already states.

## Suggested order

1. `safe_name` byte limit and reserved names, with tests.
2. Page and backup size caps, and one open CBZ per chapter read.
3. Phone server: stop draining unauthenticated uploads; add a per-address login pause.
4. Turn on clippy and rustfmt in CI, and clear the warnings those checks report.
5. Library reload off the UI thread, then windowed Library and chapter lists.
6. Cached cover trim, and `prepare_cached` in restore and chapter sync.
7. Hidden-Profile Argon2 timing.
8. Sync capture outside the write lock, and a close that does not wait on the UI thread.
9. Slim-engine fixes from `engine/README.md`, before that engine becomes the default.
10. AppStream description and release date, at the next release.

Also early, from the checked reports below: the sync clock, waiting category memberships, backup restore of an existing manga row, migrate chapter 0, and Profile-tagged runner messages.

Parked work (Trackers, the Windows installer, comic recompression) stays parked until it is asked for again.

## Checked from the subagent reports

These were in the three finished subagent reports and match the current source. Items already described above are expanded here rather than repeated in full. Line numbers are from this checkout.

### Sync clock runs ahead

`SharedClock::now` (`crates/core/src/sync/mod.rs` lines 52–60) advances `last` and leaves `boot` and `boot_ms` unchanged. `now_since_boot` (lines 66–77), when the boot id still matches, sets `last` to `last + (boot_ms - saved boot_ms)`. `observe` (lines 81–87) calls `now` and can move `last` forward again without a new boot sample.

Folder sync passes `boot_time()` into `sync_merge_with` (`crates/core/src/sync/store.rs` lines 920 and 944). Between folder syncs, `sync_capture` (line 290), phone `preview` (`crates/core/src/sync/komikku.rs` line 1138), and phone `exchange` (line 1233, `boot = None`) call `clock.now` and save the clock. The next folder sync then adds the whole uptime since the previous folder sync on top of a `last` that `now` already advanced. `observe` pulls other devices up to the highest stamp, so the inflated time spreads. `sync_capture` also uses the wall clock, so a clock change while the computer is on still moves the shared time. `now_since_boot` exists to avoid that.

Fix: read the clock through `now_since_boot` on every production path, and clear `boot` whenever `now` or `observe` advances `last` without a new boot sample. Add a test that interleaves `sync_capture` with a folder sync on the same boot. `sync_with_folder_at` passes `boot = None` (line 949), so the current tests do not cover this.

### Category membership can be deleted by file order

`apply` writes a `g` register only when the manga and the category already exist (`crates/core/src/sync/store.rs` lines 834–837). If either is missing, it continues and leaves the Library unchanged. `sync_merge_with` still saves the register (line 931).

On the next sync, `capture_in` runs before the newly arrived base file is merged. A `g` register whose value is present, and whose membership is not in the Library, is treated as removed here (lines 542–555). Feeds wait for their saved search (`feed_waits_for_its_search`, and `waiting` in `apply` at lines 617–626). Merged-manga registers wait for their Sources. Category membership has no such wait, and a manga or category that arrives later does not re-apply the waiting `g` registers.

A cloud folder that delivers a small delta before the whole-state file can therefore turn a membership into a removal record and sync that removal to the other devices.

Fix: keep a `g` register waiting while its manga or category is absent, and apply waiting memberships when that manga or category arrives, the same way Feeds wait for their saved search. Add a test that applies the membership file before the manga file.

### Backup restore keeps the highest merged-manga issue

`komikku::current_merged` (`crates/core/src/sync/komikku.rs` lines 84–94) picks a merged manga by `(favorite, issue)`. `backup::latest_issues_only` (`crates/core/src/backup.rs` lines 92–99) picks by issue number alone.

A phone Backup can still contain an older `#inkreel-N` entry that is out of the Library, beside the live merged manga at the first address after it was merged again. Restore then keeps the higher issue and drops the live one.

Fix: rank restore the same way as `current_merged`, and share one helper.

### Backup restore leaves an existing manga row half filled

When restore finds a manga that is already in the Profile, the `UPDATE` (`backup.rs` lines 210–236) raises `favorite`, fills `date_added` only when it is 0, replaces `title` only when the stored title is `''`, and fills artist, author, description, thumbnail, viewer flags, and notes only when those are null or empty. It does not write genre, status, `initialized`, `chapter_flags`, `excluded_scanlators`, `update_strategy`, or `memo`.

A Source missing from the Backup is inserted as a stub with the merged manga's title (`backup.rs` lines 382–385). That title is not empty, so a later restore of the Source's own manga keeps the merged title. A sync stub created from a merge reference carries only title and thumbnail (`store.rs` lines 656–660). The later `'m'` apply updates only `favorite` and `date_added` (lines 694–699). `manga_id_or_stub` does copy the manga register's ride when it creates the row (lines 590–610). The gap is the row that already exists. New rows default to `initialized = 0` (`schema.rs` line 48), and the existing-row update never sets `initialized`.

Tracking restore inserts the full row and, on conflict, updates only `last_chapter_read` and `total_chapters` (`backup.rs` lines 329–331). Score, status, dates, media id, and tracking URL stay as they were. Trackers are parked as a feature; a Backup that already contains them still drops those fields on a second restore.

Fix: on an existing row, fill genre, status, scanlator exclusions, chapter flags, and memo when the stored value is still the empty default, set `initialized` from the Backup when the Backup says the manga was initialized, and replace a stub title. On a tracking conflict, take the Backup's score and dates when the stored ones are still empty. On `'m'` apply, fill the ride fields when the row is still uninitialized.

`backup::create` (`backup.rs` line 507) runs its queries with no read transaction. A Library Update that commits between those queries can produce a Backup whose categories, manga, and chapters come from two moments. Start a deferred transaction and read once so the rest of the export sees one snapshot. `create` already uses `prepare_cached` inside the manga loop (lines 576–644); the cost left is the missing snapshot and the per-manga queries themselves.

### Migrate treats chapter 0 as unknown

`merge::key` (`crates/core/src/merge.rs` lines 16–19) treats chapter number 0 and up as a real number. The runner uses -1 when a Source gave no number. `migrate::key` (`crates/core/src/migrate.rs` lines 37–39) matches only numbers greater than 0, and its comment says a number of 0 or less means unknown. `max_read` starts at 0.0 (line 63), so "nothing read" and "chapter 0 read" are the same value. The range check on line 65 also requires `chapter_number > 0.0`.

Fix: use the same chapter-number rule as merge, and track `max_read` as an optional value. Add a test with chapter 0 read.

`migrate_manga` has no `from == to` guard. The Migrate screen refuses the same manga (`app/src/screens/migrate.rs` line 111). A direct call with the same id and the default options (`remove_old: true`, `migrate.rs` lines 24–27) adds each chapter's reading time onto itself (line 96) and then takes that manga out of the Library (lines 142–144) and deletes its custom cover (lines 153–155). `migrate_manga` also does not reject Source 6969. Reject `from == to` and a merged manga inside `migrate_manga`.

### Stub metadata, tachibk edits, and the protobuf field walker

`Backup::encode_gzip` calls `fill_required` (`crates/tachibk/src/lib.rs` lines 525–555) so Mihon and Komikku see the proto2 fields their decoder requires: manga source, url, and favorite; chapter url and name; history url and last read; category name. `raw::edit` encodes added history, chapters, manga, and categories with `encode_to_vec` and does not call that helper (lines 749–751, 772–774, 803–807).

The current phone path fills those fields. `chapter_from` sets `url` and `name` (`komikku.rs` lines 707–722), `history_entry` sets `url` and `last_read` (lines 725–727), and `add_categories` sets `name` (line 761). Another caller of the public `raw::edit` API can still write a file that this crate accepts and Komikku rejects.

`raw::fields` (lines 604–629) adds 8 or 4 to the offset with no `checked_add`, casts a length with `as usize`, and casts `key >> 3` to `u32`. A field number of 0 is accepted. On this 64-bit build a length that does not fit `usize` is the case that truncates; the unchecked adds can still walk off a truncated fixed-width field, and a debug build panics if the offset overflows.

Fix: fill the required fields on every message `raw::edit` adds, and use `checked_add`, `usize::try_from`, and a field number that rejects 0.

`raw::edit` scans every patch list once per manga (lines 792–795), and `edit_manga` scans the chapter patches once per chapter (line 728). Index the patches by manga and by `(manga, chapter)` before the walk.

### PIN lock is shared and a success clears it

`pin_guard` is one row for the whole app (`crates/core/src/schema.rs` line 12). A successful `verify_pin` or `unlock_hidden` deletes that row (`crates/core/src/profiles.rs` lines 140–143). Two wrong tries against one Profile, then the correct PIN of a different Profile, clear the count. The lock also uses the wall clock (`locked_for`, line 129), so setting the clock forward ends it.

`check_lock` and `record_try` are separate calls, with the Argon2 check between them (`verify_pin`, lines 252–256; `unlock_hidden`, lines 107–118). Two callers can both pass the lock check before either records a failure.

The picker opens a Profile with no PIN without calling `verify_pin` (`app/src/screens/profiles.rs` lines 168–172). `verify_pin` itself accepts any input when the Profile has no PIN (`pin_matches`, lines 259–265), and a success still deletes `pin_guard`. A caller that used `verify_pin` on such a Profile would clear the counter. `hash_pin` rejects anything other than 4–6 ASCII digits (lines 287–290). `verify_pin` and `unlock_hidden` do not make that check before Argon2.

Hidden Profile names are unique across hidden and visible Profiles (`schema.rs` line 4, `profiles.rs` lines 175–179 and 198–204). Creating or renaming a visible Profile to a hidden Profile's name reports that the name exists. The new Profile's colour is `count % 8` over every Profile, including hidden ones (lines 182–185).

Fix: count failures per Profile, and keep a separate counter for hidden-Profile unlock that a success on another Profile does not clear. Do not treat a missing PIN as a successful try. Check the lock and record the try in one transaction, before Argon2. Tie an active lock to boot time as well as the wall clock. Make visible names unique among visible Profiles, and choose the colour from visible Profiles only. Reject a PIN that is not 4–6 digits before Argon2. Keep the Argon2 padding already described under Hidden Profile timing.

### Profile pictures, app.db, and avatars

`set_avatar` (`profiles.rs` lines 228–238) reads the current `avatar-*.png`, writes `avatar-{now_millis}.png`, then deletes the path it read. Two calls in the same millisecond write the same name, and the delete removes the picture just written. `avatar` picks the lexicographically greatest file name (line 224), so a clock that steps backward leaves the older, higher timestamp as the picture.

`Profiles::open` (`profiles.rs` lines 41–59) sets a busy timeout and creates the app schema. It does not set WAL or `foreign_keys`. `ProfileStore::open` does set WAL (`library.rs` lines 250–251), and the Profile schema turns foreign keys on (`schema.rs` line 27). `app.db` is the file the comment says two windows may open at once.

Fix: write the new avatar under a unique name, then delete every other `avatar-*.png`. Enable WAL on `app.db`.

### Local fingerprints, bookmarks, and download paths

`file_fingerprint` (`crates/core/src/local.rs` lines 134 and 138) calls `read` once for each 64 KiB piece. A short read, which a network filesystem may return, hashes fewer bytes and can change the fingerprint of an unchanged file. Read each piece until it is full or the file ends.

`page_bookmark` has no foreign key (`crates/core/src/schema.rs` lines 216–221). `remove_local_item` (`crates/core/src/local.rs` lines 388–401) deletes the local row and leaves its page bookmarks. `remove_local_root` (lines 377–382) deletes the items and also leaves their bookmarks. SQLite can reuse a row id that was not declared `AUTOINCREMENT`, and the next item can inherit those bookmarks. Nothing in this tree deletes a `chapter` row, so the same reuse for chapters is only a risk if a later change starts deleting chapters. Delete `page_bookmark` rows with the local item or the local root, and add the same cleanup if chapters start being deleted.

`delete_download` (`crates/core/src/library.rs` line 325) refuses a path with `starts_with` the downloads folder. That check is lexical, so a stored path containing `..` can point outside the folder. Reject `..` components, or compare canonical paths.

### Sync key change deletes files before the replacement is written

When the sync key changes, `sync_folder_inner` deletes this device's old `.inksync` files and stores the new key id (`crates/core/src/sync/store.rs` lines 968–977) before it reads, merges, and writes the new whole-state file. A failure after that delete leaves the folder without the old files and without the new one. The write path also leaves the `.tmp` file if rename fails (lines 1038–1047). `phone_keep` removes its partial file when the rename fails (`phone.rs` lines 85–88).

After the write, `out` is cleared only for the exact `(key, time, dev)` that was written (lines 1071–1081), and `pending` is limited to keys still in `state.regs` (lines 1030–1036). That part already matches the concurrency rule. Do not reopen it as a finding.

Fix: write and sync the new file first, then delete the old-key files. Remove the `.tmp` file when the write fails.

`raw::edit_file` (`crates/tachibk/src/lib.rs` lines 821–823) gunzips with no output limit, the same gap as `Backup::decode_bytes`.

### Sync capture, phone state, and locks

`capture_in` loads every manga, including the description (`store.rs` lines 349–366), then builds each chapter value and compares it (lines 372–408). Manga values are serialized before the compare as well (lines 418–420). The write lock is held for that scan. Compare the stored scalars first, and serialize only when a register actually changes. A dirty-row table is a later step if the compare is still too slow.

`phone_state` finds a chapter and a history entry by scanning the lists (`komikku.rs` lines 527 and 542). `last_read` takes the maximum history time for a chapter URL (lines 417–418). `place` uses the first matching history entry (line 527). When a file has two history rows for one chapter, those two reads can disagree. `phone_state` also calls itself on `base` (line 421). Build one map per manga from chapter URL to the chapter and to the latest history row, and use that map for both reads.

An unconfirmed "My own server" sync decodes the kept file in `phone_preview` (`phone.rs` lines 94–96), `phone_take_download` reads the kept file again (line 124), and `phone_take` reads it a third time (line 106). The client keeps the downloaded bytes in `held` and clones `out.bytes` for the PUT (`phone_client.rs` lines 152 and 195). Decode once and pass the parsed file through preview and apply. Compare a digest instead of keeping the whole download beside the upload body.

`merge::gather` matches each hidden chapter against the shown chapters with a nested scan (`merge.rs` lines 679–687). Index the shown chapters by chapter number.

`phone_merge_issued` is a map updated after an exchange (`komikku.rs` lines 1237–1241) and cleared by `phone_forget` (`phone.rs` lines 61–67). Nothing in the exchange drops an identity whose merged manga is gone. Drop those entries once the merged manga is gone from this Profile and from the phone file.

`sync_folder_inner` and `phone_take` each take a process-wide mutex (`store.rs` line 955, `phone.rs` line 104). A sync of one Profile waits for a sync of another. A lock per Profile is enough for the overlap those comments describe.

Windows `boot_time` (`store.rs` lines 1136–1148) runs `reg query` on each folder sync. The comment says that path has not been compiled or run. On Windows a console program started that way can flash a window. Cache the boot id for the process, and start `reg` with no window. This checkout was not run on Windows.

### Saved-search filters

`save_search` stores `filters_json` as given (`saved_search.rs` lines 37–45). Backup restore turns a blank filter list into `[]` (`backup.rs` lines 466 and 483). A saved search that arrives inside a phone Feed does the same (`komikku.rs` line 686). A saved search from phone field 600 stores `filter_list` as it is (line 657). Folder sync writes `c[2]` and uses `[]` only when that field is missing (`store.rs` line 788). An empty string and `[]` then look like different saved searches and keep rewriting the register. Normalize a blank filter list to `[]` in one helper used by save, restore, and both phone paths.

### Errors

`Error::Sync(String)` and `Error::Merge(String)` (`crates/core/src/lib.rs` lines 52–56) turn every sync and merge failure into one English sentence. The UI cannot tell a missing folder from a corrupt phone file except by matching that sentence. Keep the sentence for people, and add variants the caller can match: folder missing, path not absolute, newer format, corrupt phone file.

### Phone client download

"My own server" accepts `http://` as well as `https://` (`app/src/phone_client.rs` lines 81–82) and sends the WebDAV password as Basic Auth (lines 112–113). The GET body is read with `rsp.bytes()` and no size cap (line 151). The phone server already refuses an upload over 256 MiB.

Folder segments are joined into the URL with no check for `..` and no encoding (lines 105 and 130). A redirect is not followed. The `Location` header is copied into the error string (lines 120–121), and a failed client sync stores that string in `phone_last` (lines 58 and `phone.rs` lines 158–161).

`app/Cargo.toml` line 20 enables reqwest `rustls-tls`, which uses the bundled Mozilla roots. A WebDAV server trusted only by a certificate installed on the computer fails with an unknown issuer.

Fix: cap the download at the same 256 MiB, warn before sending a password over `http://` to a host that is not loopback, reject `.` and `..` folder segments, keep a redirect target out of `phone_last` when it carries a query string, and use the system certificate store as well as the bundled roots.

### Phone server request parsing

The connection and login limits are in "LAN server" above. The parser has three more gaps.

`parse_head` (`phone_server.rs` line 280) stores the last `Content-Length` and does not reject a second one. An authenticated PUT with chunked encoding is refused (lines 377–386). An unauthenticated PUT is not read as a body; the declared length is drained after the 401 (lines 397–418). `MKCOL` returns 201 for any path (line 97). The file handler treats any path ending in `/backup.proto` as the phone file (line 95). Storage is still the open Profile, so a odd path does not escape onto the disk. Two Komikku folders that both end in that name are the same file.

Settings says the served phone file "stays on this computer" (`settings.rs` line 1215). The server binds every interface. Say that the file and the password travel on the local network in the clear.

### EPUB XML

`epub::xml` (`app/src/books/epub.rs` lines 145–146) parses with `allow_dtd: true` and the default node limit. A crafted `container.xml` or OPF can expand entities while the document is parsed. Turn DTDs off for these files, or set a node limit, in addition to the read caps already listed above. `epub::resolve` normalizes `..` in memory and does not extract the archive onto the disk.

### Links, PDF download, and the update check

`Manga::Msg::OpenWeb` asks the Source for a web address and passes it to `open::that_detached` (`manga.rs` lines 341–343). `Message::OpenUrl` does the same with the GitHub release address (`app.rs` lines 845–847, `app_update.rs` line 33). Neither checks that the address is `http` or `https`. Allow only those schemes, and allow the update link only when it is an `https` GitHub address.

`pdf::ensure` downloads with `reqwest::get` and no timeout (`pdf.rs` line 75) while holding the download lock. `find` treats any existing file as the library (line 59). `extract` writes a fixed `.part` name (lines 102–104), so two processes can share that file. `render` opens the PDF again for every page (lines 136–143). Give the download a timeout, include the process id in the partial name, and keep the open document while pages are drawn. The download already checks a SHA-256 before extraction (lines 82–84).

`app_update::newer` drops a pre-release suffix before comparing (`app_update.rs` lines 38–53). `newer("0.2.0", "0.2.0-beta")` is false, so a beta build is not told that `0.2.0` is newer. Treat a final version as newer than the same version with a pre-release suffix.

The only `unsafe` block in the app is the removal of `WAYLAND_DISPLAY` (`novel.rs` lines 48–58). `main` calls it before iced starts (`main.rs` lines 26–28). `Profiles::open` is still alive on the stack during that call. Read the setting, drop the connection, then change the environment.

### Work inside view and update

`migrate::view` loads every chapter of the manga on each frame, only to count the read ones (`migrate.rs` line 182). `extensions::view` reads `extension_repos` on each frame (`extensions.rs` line 275). `Session::source_name` falls back to SQLite when the runner list does not contain the Source (`app.rs` lines 1631–1638). The reader subtitle, each chapter row of a merged manga, Similar, and Migrate call it. `downloads::status` scans the waiting queue and the failed list (`downloads.rs` lines 89–97), and the chapter list calls it once per chapter.

The Local screen calls `exists` on each added folder while the folder panel is open (`local.rs` line 355), asks SQLite for each unfinished EPUB's position (line 477), and rebuilds the series groups on each frame (`grouped`, lines 75–84). Browse, Search, Feed, and Similar each build `in_library_keys` on each frame (`browse.rs` line 1036, `search.rs` line 148, `feed.rs` line 381, `similar.rs` line 601). History stops at 300 rows (`history.rs` line 18) and draws all of them. The download queue and the update-failure list are drawn in full.

`library::view` counts each category by scanning the shown manga (`library.rs` lines 312–317) and calls `failure` once per card (line 395). `failure` rebuilds the failing list every time (`app.rs` lines 1510–1519). That list filters on `f.source`. The UI audit quoted `f.source_id`; that field name is not what the code uses. The cost is still one full scan per card.

`App::animating` scans every decoded cover (`app.rs` lines 531–537). `Fx::animating` scans every hover entry (`fx.rs` lines 95–101). Hover entries are cleared when the screen identity changes (`fx.rs` line 57). They stay in the map after the hover animation has settled.

The width slider writes the setting on every `Msg::Width` (`reader.rs` lines 813–816). Page turns write progress on the UI thread (`save_progress`, lines 694–707). Bulk cancel calls `cancel_download` once per chapter, and each call saves the queue (`manga.rs` lines 491–494, `downloads.rs` line 249). Bulk delete removes each CBZ on the UI thread (`manga.rs` lines 496–501). `enqueue_downloads` calls `job` once per chapter (`downloads.rs` lines 208–221), and `job` reads the chapter, the manga, the Source name, and the merged manga (lines 163–177). Locate fingerprints the chosen file on the UI thread (`local.rs` lines 289–305). `edit_info::source_cover` reads the cover file on the UI thread (`edit_info.rs` lines 411–415).

Fix: cache the counts and names the views need, window the long lists, index download status by chapter id, save the queue once for a bulk cancel, and move the file and database work off the UI thread. Save the width when the slider is released, which `WidthDone` already uses to re-decode.

### Messages that outlive the Profile

`RunnerStarted` writes the new Source names into whatever Profile is open (`app.rs` lines 766–785). `RunnerStopped` sets that Profile's runner state to stopped (lines 794–798). Neither message carries a Profile id or a runner handle. `RunnerHandle::is` exists (`runner_handle.rs` line 34) and is used when phone settings finish (`settings.rs` line 349). Switching Profile stops the old runner and starts the new one. A late `RunnerStopped` from the old runner marks the new Profile's runner stopped, and the idle stop then leaves that runner alone because the state is no longer Ready (`app.rs` line 900). A late `RunnerStarted` from a Profile that was left, including a hidden Profile, writes that Profile's Source names into the Profile now open.

`RepoAdded` and `UpdatesCounted` have the same missing identity (`app.rs` lines 830 and 1224). `update::Msg::Done` and `Msg::Progress` have no Profile id. A `Done` is ignored only when this session has no update in progress (`update.rs` lines 256–278). A `Done` already queued from the previous Profile can finish the new Profile's update.

Fix: tag those messages with the Profile id and the runner or update generation, and ignore a message whose id is not the open session.

### Downloads, close, and a deleted Profile

Aborting a download cannot stop `write_cbz` once the blocking write has started (`downloads.rs` lines 421–428). Cancel removes the `.part` file on the UI thread (lines 245–247), and a finished write deletes the page-cache files (lines 424–426). If that chapter is open in the reader and was listed before the download finished, scrolling back can miss those cache files. Pass a cancel flag into the write, check it before the rename and before deleting the cache files, and point an open reader at the finished CBZ.

Closing the window saves reader progress and waits up to 4 seconds for sync (`app.rs` lines 665–678). It does not save an open novel's reading time or send the novel reader a close. Save that progress before the wait, and do not block the window on the sync.

The half-minute phone note opens the Profile store with no existence check (`app.rs` lines 911–915). The phone server does the same (`phone_server.rs` line 103). `ProfileStore::open` creates the Profile folder (`library.rs` lines 244–246). A note or a phone request that arrives after the Profile was deleted can create `profiles/<id>/profile.db` again. Folder sync checks that the database exists first (`app.rs` line 1895). Applying phone Source settings does too (`settings.rs` line 331). Use the same check in the phone note and the phone server.

### Cache lifetime

`pages::cached` and the archive cache touch a file by opening it read-only and calling `set_modified` (`pages.rs` line 59, `archive.rs` line 91). On Windows a read-only handle cannot set the modified time, so the least-recently-used trim would follow creation time. This checkout was not run on Windows. Open the file for write when touching the time, and do that touch off the async worker.

The page cache and `covers/browse` are trimmed when a Profile opens, and not again during the session. AniList covers are loaded with `load_icon` (`similar.rs` line 502, `app.rs` lines 1140–1145). `load_icon` stores the bytes as they arrived (`covers.rs` lines 242–257). Those files live in `covers/icons/`, which the open-time trim does not touch. Opening a manga writes `covers/<id>.jpg` (`app.rs` line 1164). Changing a cover through `set_manga_edit` removes the old custom cover files (`edit.rs` lines 146–151). Backup restore calls `write_edit` (`backup.rs` line 253), which does not. Folder sync writes `manga_edit` itself (`store.rs` lines 767–774) and does not remove the previous custom cover file either. The unpacked archive cache is shared under `<data>/cache/archives/` and is not removed when a Profile is deleted.

Fix: trim those folders on a size budget, shrink AniList covers the way manga covers are shrunk, remove a custom cover file when sync or restore replaces it, and delete a Profile's unpacked pages with the Profile, or key that cache so one Profile's delete can find them.

### Reader

An undecoded page is given height `width * 1.45` (`reader.rs` lines 728–733). A webtoon strip is often much taller. `PageLoaded` stores the decoded page and does not move the scroll offset (lines 1102–1113). A page that finishes decoding above the current place pushes the visible strip down. When the height of a page above the viewport changes, scroll by the difference. Estimate a pending webtoon page from the heights already decoded.

Automatic Webtoon mode sets `decode_width` and leaves pages that are already `Ready` (lines 1114–1132). `Msg::Mode` turns `Ready` slots into `Evicted` so they decode again at the new width (lines 1200–1204). Do the same on the automatic switch when the decode width changes.

The kept window is 3 pages behind and 6 ahead, and prefetch is 4 (`reader.rs` lines 105–108 and 663–673). Short webtoon slices can fill the viewport with more slices than that window keeps. Size the window by pixels as well as by page count.

The strip builds every page on each scroll (`reader.rs` around line 1941). `from_image` holds the full RGBA image and a cropped copy of each 4096-pixel slice (`pages.rs` lines 97–114). Draw only the slices near the viewport, and crop from the decoded image without keeping both full copies.

In a two-page spread, `turn` sets `current` to the first page of the pair (lines 1366–1390). `save_progress` and `leave` treat the chapter as finished only when `current + 1` has reached the page count (lines 684 and 701). Leaving from the last spread of an odd-length chapter leaves the chapter unread. Use the last page of the shown pair.

`spread_slot` draws `slices[0]` only (`reader.rs` lines 1866–1869). A page taller than 4096 pixels loses the rest. `spread_pairs` treats a page with no dimensions yet as not wide (lines 971–972), so pairs can change after those pages decode. The backward prefetch is one page (`window_around`, line 672), which is short of a two-page step. Spread layout subtracts `BAR_HEIGHT` from the window height (line 1890) even though fullscreen layout already drops that bar (line 1578).

"Fill" sends `Msg::Width(100)` and does not send `Msg::WidthDone` (`reader.rs` lines 1615 and 1625–1626). `WidthDone` is what re-decodes at the new width (line 1214). Ctrl+0 sends both (line 1475). The Fill chip should send both too.

Pan starts from `pointer`, which begins at the origin (`reader.rs` lines 206 and 402). `PanMove` always replaces `pointer`, and it scrolls only while `panning` is set (lines 1237–1242). The first drag after a zoom that had no pointer move uses a stale point. Record the point on `PanStart`, and ignore a move that has no start point.

The wheel handler turns pages only when zoom is at most 1 (`reader.rs` lines 1152–1157). While zoomed, the wheel does nothing. Arrow keys turn pages rather than panning. Changing chapter copies the zoom and does not snap a right-to-left page back to the right edge (lines 1439–1441). `turn` does that snap (lines 1393–1396).

`Retry` re-lists only when there are no slots (lines 1345–1354). An offline list sets empty paths and no client (lines 530–531). After the network returns, Retry asks for those empty paths again. Re-list when the chapter was opened offline.

Shortcuts match the lowercase characters `f`, `b`, and `n` (`reader.rs` lines 1460 and 1477, `app.rs` lines 949 and 956). Caps Lock or Shift can miss them. Match ASCII letters without regard to case.

The chapter rail maps the whole chapter count onto one slider (`reader.rs` lines 1766–1775). The paged top bar has Back, the page count, and the mode controls, and no previous or next chapter button (lines 1543–1566). Scrolling mode has arrow-key chapter changes (lines 1486–1487) and a Next chapter button at the end of the strip (line 1963). Add a one-chapter step that does not depend on the rail.

### Keyboard and navigation

Escape is handled in the reader and the novel reader (`app.rs` lines 940–946). Other screens ignore it, including edit info, Browse drawers, and the Profile PIN form.

`go_back` handles Manga, Source settings, Migrate, Downloads, Reader, Update failures, and Browse when a global search has a back screen (`app.rs` lines 984–994). It does nothing for the novel reader, Browse inside one Source, a Local series, or a Profile sub-screen.

`focus_search` focuses Library and Browse only (`app.rs` lines 998–1005). Extensions, Local, and Migrate have search boxes that Ctrl+F does not focus. The manga page has no chapter search.

The PIN form and the Create form already submit on Enter (`profiles.rs` lines 549, 578, and 585). The PIN form does not focus its input when it opens. The hidden-Profile unlock form does focus its input. Settings PIN fields and the delete-name field have no `on_submit` (`settings.rs` lines 1004, 1010, 1080, and 1086).

Fix: Escape closes the open drawer or form, Back leaves the novel, the Source, the Local series, and the Profile sub-screen, Ctrl+F focuses the search box on the current screen, and the PIN field is focused when the form opens.

### Actions with no confirmation

There is no multi-select on the Library or the chapter list. Mark all read, mark previous read, delete downloads, leaving the Library, New key, Delete category, Uninstall, removing a Local item or folder, and removing a History entry run on one click (`manga.rs` lines 386–395, 432–450, and 496–501; `settings.rs` lines 499–502 and 620–623; `extensions.rs` line 151; `local.rs` lines 316–325; `history.rs` lines 59–66). Ask before the ones that drop reading progress, files, or the sync key.

`ask_about_edits` runs for a tab change (`app.rs` lines 1024–1026). Switch Profile and window close do not call it (`app.rs` lines 665–678 and 730–756). Source settings Back leaves unsaved text drafts (`source_settings.rs` lines 171–179). Ask before those paths drop an edit, or save the drafts.

### Toasts, a failed runner, and silent errors

The toast timer is `time::every` for 5 or 12 seconds (`app.rs` lines 502–506). A second toast that arrives near the end of the first can be dismissed by the first timer. There is one toast slot, so a new message replaces an error that had a button. Give each toast its own expiry.

When the runner fails, `sources_loaded` stays false (`app.rs` lines 787–790). Feed then says "Starting Sources…" (`feed.rs` line 393). Similar says "Sources are still starting." (`similar.rs` lines 457–458). The missing-extension count stays 0 (`app.rs` lines 1524–1526). The nav bar says "Sources unavailable" and offers no retry (`app.rs` line 1396). Show the failure, and offer Retry.

`AddCategory` ignores the store error and clears the name (`settings.rs` lines 491–497). A repo index fetch logs a failed repo and still returns the repos that worked (`extensions.rs` lines 124–128). `RepoIndex(Err(_))` is ignored (line 212). `RemoveRepo` deletes the database row and leaves `state.extensions` as it was (lines 204–207). Show those errors, and refresh the extension list after a repo is removed.

### Settings busy flag and secrets

Restore clears `busy` before it starts applying phone Source settings (`settings.rs` lines 288–316). Create Backup, Restore, and Sync now are disabled while `busy` is set (lines 959–992). They become available again while the runner is still stopped for those settings. `busy` lives on `settings::State`. Leaving Settings and opening it again loads a new state with `busy` empty (`app.rs` lines 1090–1092). `RestorePicked` and `Delete` do not check `busy` (`settings.rs` lines 592 and 726). Keep the busy flag on the session until the phone settings have been applied, and refuse a second restore or delete while it is set.

The sync key and the served phone password are ordinary text fields (`settings.rs` lines 987 and 1206). The WebDAV password field is already secret (line 1223). Hide the sync key and the served password until the person asks to see them.

### Finished downloads and back stacks

When a download finishes, the manga page reloads its downloaded list only if that page is showing (`downloads.rs` lines 310–312). The Library is not reloaded, so a downloaded-chapter count on the Library stays old until something else reloads it. Update that count, or reload the Library, when the download is recorded.

Manga, Browse, Migrate, Downloads, and Update failures keep the previous screen in a `Box<Screen>`. A long path of Similar, Browse, and Manga keeps each of those screens' chapter and result lists. Stats loads its numbers when the tab opens (`stats.rs` line 32) and does not reload when a download finishes while Stats is showing.

### Similar, search, and edit info

An AniList recommendation with no cover hashes the site URL (`similar.rs` line 627). `remember_icons` stores only recommendations that have a cover (line 502). `want_cover` returns when that hash is missing (`app.rs` line 1141) and does not mark the cover failed. `cover_image` draws a blank label unless the cover is `Failed` (`library.rs` lines 526–531). The comment says the title card should show. Mark a missing cover failed so the title is drawn.

The AniList query asks for `format` (`similar.rs` line 96). `Media` does not read it (lines 155–166). A light novel can be offered as a manga to search for on a comic Source. Read `format` and label or skip `NOVEL`.

Similar's Source search uses the Info Source's title (`similar.rs` lines 460–471). The AniList search uses the merged manga's own `source_title` (`ask_anilist`, lines 446–447). Changing the Info Source reloads the merge panel and does not reset Similar (`merge.rs` lines 132–142). Use the Info Source title for both, and clear Similar when the Info Source changes.

An AniList title with no English, romaji, or native name becomes an empty string (`similar.rs` line 221). An apostrophe is punctuation (`similar.rs` line 30), so `Don't` splits before the search words are chosen. `icon_key`, the page cache name, and the archive cache name use `DefaultHasher` (`app.rs` lines 149–153, `pages.rs` line 39, `archive.rs` line 30). That hash is not a stable file name across Rust versions. Use a stable hash for names kept on disk.

An unfielded Library search looks in the description as well as the title (`library_search.rs` line 81). The help text says a plain word may match the description (line 7). A negated word such as `-men` uses that same match, so a description containing "moment" is hidden. The help for `-comedy` says it leaves out anything mentioning the word (line 9). Limit a short negated word to whole words, or require `-desc:` before a description exclusion. `status:` and `category:` are not search fields.

Edit info is offered for every manga whose Source is not 0 (`manga.rs` line 703). `open_edit_info` returns without a message when `source_details` or `manga_edit` fails or returns nothing (`edit_info.rs` lines 279–283). `source_details` reads the manga row (`edit.rs` lines 99–118), so a manga whose page is open still has details even if its Source has not been refreshed. The silent return is real when that read fails. Show the error instead of ignoring the click. The report's claim that a Backup restore leaves `source_details` empty does not match this query.

`MangaEdit::cleaned` treats a blank field as no edit (`edit.rs` lines 57–66). The edit-info test says a blank field is the Source's again (`edit_info.rs` lines 585–587). Each field already has Reset. Keep blank as an intentional clear, and use Reset to return to the Source text.

### Profiles, theme, and the dev driver

Creating a Profile from a Backup calls `profiles.create` before the Backup is read (`profiles.rs` lines 284–301). If the file cannot be read, the error says the empty Profile was kept (`profiles.rs` lines 375–381). Read the Backup first, or delete the Profile when the read fails.

Declining the phone's Source settings still passes those Source ids into the install offer (`profiles.rs` lines 315–319). Pass an empty list when the person declines.

PIN and Create errors use the normal text colour (`profiles.rs` lines 552 and 590). The hidden-Profile unlock error uses the danger colour (line 656).

Hiding a Profile calls `remember_for_picker` (`settings.rs` lines 661–665). That function returns immediately when the Profile is hidden (`appearance.rs` lines 33–35) and leaves the old `id:theme` entry in the picker setting. Remove that entry when the Profile is hidden. The id is the Profile's number, not a separate secret.

The current theme is a process-wide atomic (`ui.rs` lines 177–186). A unit test sets it (`ui.rs` lines 589–598). Another test that reads the theme in parallel can see that change. Keep the test's theme local, or lock the atomic for the test.

`main` always includes `autopilot` (`main.rs` line 6). The driver runs only when `INKREEL_AUTOPILOT` names a readable script (`autopilot.rs` lines 178–181). With that script, `backup` writes a Backup to the given path (`autopilot.rs` lines 494–498). Source settings are included when the Profile's Backup setting says so (`settings.rs` lines 235–245). `shot` and `novel-shot` write the image to the given path (lines 391–406). `add-repo` confirms the repo (lines 726–731). `install` installs the named extension (lines 741–747). `set` writes any Profile setting (lines 671–675). `picker unlock` types a PIN (line 519). `docs/PROGRESS.md` describes this as a dev driver, and screenshot runs set the variable. Compile the module only for debug or an explicit feature if a release build should not contain it. The variable has to be set in the process environment.

### Shared widgets

`first_line` is copied in `similar.rs`, `search.rs`, and `feed.rs`. Discovery strips, tri-state chips, and confirmation bars are written separately on several screens. `manga::format_date` does its own calendar math while History uses `chrono`. Move the shared pieces into `ui.rs` after the behaviour bugs above. The copies have already drifted in hover and date formatting; that cleanup does not fix those bugs by itself.

Sync and library SQL is built with string replacement (`library.rs` lines 133–138 and 194–198). Register payloads are positional JSON arrays. `komikku.rs`, `store.rs`, `merge.rs`, and `library.rs` each mix the wire format, the SQL, and a long test module. Split those after the behaviour is fixed, and give the register arrays named fields that still serialize as the same JSON arrays.

### Tests the reports asked for

The clock interleaving, a category membership applied before its manga, migrate of chapter 0, and `migrate_manga` with the same id have no tests. A PIN test that fails twice on one Profile and then succeeds on another would lock the lockout rule. `sync_with_folder_at` should grow a helper that passes a boot sample.

### Report claims that did not match

- The UI report quoted `failing` as filtering `f.source_id`. The code filters `f.source` (`app.rs` line 1513).
- Create Profile name and PIN inputs already submit on Enter (`profiles.rs` lines 578 and 585).
- Choosing a Profile with no PIN opens it without calling `verify_pin` (`profiles.rs` lines 168–172). The lockout clear is `verify_pin` itself, when a caller uses it on a Profile with no PIN.
- Clearing `sync_reg.out` already matches the `(key, time, dev)` that was written (`store.rs` lines 1071–1081).
- Chapter rows are not deleted in this tree, so bookmark reuse after a chapter delete is not a current path. Local item removal does leave bookmarks.
- `write_edit` is what backup restore calls. Phone and folder sync write `manga_edit` directly. Neither removes the previous custom cover file. The report's claim that phone sync calls `write_edit` did not match.
- A redirect `Location` is stored in `phone_last` because the client records the error string. It is not stored as a separate field.
- Autopilot `backup` includes Source settings only when that Backup setting is on. The report said the Backup always includes them.
- The UI report said Edit info does nothing after a Backup restore because `source_details` is missing. `source_details` reads the manga row, which is present while that manga's page is open. The click is ignored only when that read fails.
- The Windows modified-time touch and the Windows `reg` console were read from the code. This checkout was not run on Windows.

### Still unchecked

The runner, slim engine, novel reader, packaging, and CI audit did not finish. Do not treat the notes from that interrupted run as findings. The items already listed in this file for those areas were checked directly. A finished pass over `crates/runner`, `engine/`, `crates/novel-reader`, `packaging/`, and `.github/` is still open.
