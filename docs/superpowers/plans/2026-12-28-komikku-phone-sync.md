# Phone Sync with Komikku Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Komikku's WebDAV sync talks to Inkreel, either with Inkreel serving the file on the home network or through the user's own WebDAV server, and Library, reading progress, history and categories travel both ways.

**Architecture:** The phone's file is turned into folder sync's own registers (`crates/core/src/sync`), stamped with the phone's times, and merged by the existing `ProfileStore::sync_merge`, so one rule decides every change and the phone's changes go on to the other computers through the folder. From the merged registers, the file handed back to the phone is the phone's own bytes with only the fields that must change edited (and Inkreel-only manga, chapters and categories appended); Komikku's version and `favoriteModifiedAt` are set so its merge takes them. A small HTTP server in the app answers Komikku; a small client talks to the user's server.

**Tech Stack:** Rust; prost (`crates/tachibk`); rusqlite; `tiny_http` 0.12 (new; MIT OR Apache-2.0) for the server; `reqwest` 0.12 with its `blocking` feature (already a dependency of the app) for the client; iced 0.14.

**Spec:** `docs/superpowers/specs/2026-12-28-komikku-phone-sync-design.md` (read it first, including "Komikku's merge" and "How Komikku syncs").

## Global Constraints

- Apache-2.0 project: no GPL/AGPL dependencies (ADR 0004); check and note each new crate's licence in the commit.
- Never reveal that a hidden Profile exists (ADR 0003): nothing the server answers, logs or shows may differ for a hidden Profile, and a phone's outcome reaches only the Profile it was for.
- Komikku's file: only the fields named in Task 1 change; every other byte stays as it was.
- The server runs only while Inkreel runs and at least one Profile has "Inkreel is the server" on; port `47821` (`PHONE_PORT`), all interfaces.
- One choice per Profile: Phone sync Off / Inkreel is the server / My own server (setting `phone_mode` = absent, `serve`, `dav`).
- Profile settings used: `phone_mode`, `phone_user`, `phone_pass`, `phone_last` (same shape as `sync_last`: `ok|<ms>|<taken>|<sent>` or `err|<ms>|<why>`), `phone_dav_url`, `phone_dav_user`, `phone_dav_pass`, `phone_dav_folder` (default `komikku`), `phone_dav_etag`.
- The phone's last file is kept at `<profile dir>/komikku/backup.proto` (`DataDir::profile_dir(id)`).
- Every database write goes through `ProfileStore::write_tx` (or `sync_merge`, which uses it).
- UI text in plain words, the project's terms capitalised as in `GLOSSARY.md` (Profile, Library, Source, Extension).
- Real-app checks run in the nested `kwin_wayland --virtual` session (never the user's monitors), with the autopilot.
- Commit messages end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Review Focus

1. **Phone clock off by minutes:** a change made on the computer after the phone's (by real time) may lose if the phone's clock runs ahead; a change made on the computer after it has *seen* the phone's change must always reach the phone. Test in Task 5: `computer_change_after_seeing_the_phones_wins_whatever_the_phone_clock`.
2. **Someone else on the same Wi-Fi** (a laptop on a café network with the server on): wrong logins get the same answer as a login that matches nothing, slowed down; no path or timing tells a hidden Profile apart. Test in Task 7: `wrong_logins_look_alike_and_are_slowed`.
3. **The phone uploads while the same Profile is syncing through the folder or the reader is saving a page:** both finish, nothing is lost. Test in Task 6: `phone_upload_and_folder_sync_at_once`.
4. **Komikku's file from another fork or version** (unknown fields at every level, gzip or not, a manga with no url): read without loss, unknown bytes kept. Tests in Task 1 (`edits_keep_unknown_fields_byte_for_byte`, `gzip_in_gzip_out`) and Task 3 (`manga_without_url_is_skipped`).
5. **A manga added on the phone whose Source isn't installed here:** it appears in the Library and the Install offer comes up as after a Restore. Checked in Task 10's real-app run.

---

### Task 1: Edit a Komikku file field by field

**Files:**
- Modify: `crates/tachibk/src/lib.rs` (module `raw`)
- Test: same file, `mod tests`

**Interfaces:**
- Consumes: `raw::fields`, `raw::put_message`, `raw::put_varint` (exist); `ChapterPatch` (exists).
- Produces:
  ```rust
  pub struct MangaPatch { pub manga: usize, pub favorite: Option<bool>, pub favorite_modified_at: Option<i64>,
      pub date_added: Option<i64>, pub categories: Option<Vec<i64>>, pub version: Option<i64>,
      pub history: Option<Vec<BackupHistory>> }
  #[derive(Default)] pub struct FileEdits { pub chapters: Vec<ChapterPatch>, pub manga: Vec<MangaPatch>,
      pub add_chapters: Vec<(usize, BackupChapter)>, pub add_manga: Vec<BackupManga>, pub add_categories: Vec<BackupCategory> }
  impl FileEdits { pub fn is_empty(&self) -> bool }
  pub fn edit(raw: &[u8], e: &FileEdits) -> Option<Vec<u8>>        // protobuf itself
  pub fn edit_file(file: &[u8], e: &FileEdits) -> Option<Vec<u8>>  // gzip undone and redone if present
  ```
  Field numbers: manga 100 `favorite`, 107 `favorite_modified_at`, 13 `date_added`, 17 `categories` (unpacked, one field per value), 109 `version`, 104 `history`, 16 chapters; Backup 1 manga, 2 categories. A replaced field: drop every old occurrence, write the new value(s) at the end of the message. Added chapters go after the manga's other fields; added manga and categories after the Backup's other fields, encoded with prost. Empty `raw` plus additions is a valid Backup.

- [ ] **Step 1: Write the failing tests**
  - `edits_keep_unknown_fields_byte_for_byte`: a made-up file with unknown fields (tags 9000 at Backup, manga and chapter level, plus a manga with no edits); after `edit` with one `MangaPatch { favorite: Some(false), favorite_modified_at: Some(5), categories: Some(vec![2, 0]), .. }`, one `ChapterPatch`, one added chapter, one added manga, one added category: `Backup::decode_bytes` shows exactly those values; every unknown field's bytes appear unchanged in the output (`raw::fields` of each level compared); the untouched manga's bytes appear verbatim.
  - `no_edits_is_the_same_bytes`: `edit(raw, &FileEdits::default()) == Some(raw.to_vec())`.
  - `additions_to_nothing_make_a_backup`: `edit(&[], &e)` with one added manga and category decodes to a Backup with just those.
  - `gzip_in_gzip_out`: `edit_file` on a gzipped file returns gzip that decodes to the edited Backup.
  - Existing `patching_a_chapter_keeps_unknown_fields_byte_for_byte` keeps passing (keep `patch_chapters`/`patch_file` as thin wrappers over `edit`/`edit_file`).
- [ ] **Step 2: Run** `cargo test -p tachibk` → the new tests fail (`FileEdits` not defined).
- [ ] **Step 3: Implement** `MangaPatch`, `FileEdits`, `edit`, `edit_file` in `raw`.
- [ ] **Step 4: Run** `cargo test -p tachibk` → all pass.
- [ ] **Step 5: Commit** `tachibk: edit a Komikku file field by field (Library state, categories, history, added manga and chapters)`.

### Task 2: Shared register keys and values

**Files:**
- Modify: `crates/core/src/sync/store.rs`
- Test: existing sync tests in `store.rs`

**Interfaces:**
- Produces (in `store.rs`, `pub(crate)`): `manga_key(source: i64, url: &str) -> String`, `chapter_key(source: i64, manga_url: &str, chapter_url: &str) -> String`, `category_key(name: &str) -> String`, `member_key(source: i64, manga_url: &str, category: &str) -> String`; `chapter_value(cmp: [i64; 5], name: &str, scanlator: Option<&str>, number: f64, date_upload: i64, source_order: i64) -> Vec<u8>` (cmp = read, bookmark, page, last read ms, read duration ms); `manga_value(favorite: bool, ride: &MangaRide) -> Vec<u8>` with `pub(crate) struct MangaRide { title, artist, author, description, genre: String, status: i64, thumbnail_url, date_added: i64 }`; `category_value(sort: i64, flags: i64, hidden: bool) -> Vec<u8>`; `member_value() -> Vec<u8>`; `pub(crate) fn cmp_of(value: &[u8]) -> Option<serde_json::Value>` (the compared part). Byte-for-byte what `capture_in` writes today.

- [ ] **Step 1:** Replace the inline `format!`/`value(..)` calls in `capture_in` and the key parsing in `apply` with these functions; no behaviour change.
- [ ] **Step 2: Run** `cargo test -p inkreel-core sync` → every existing sync test passes unchanged (they compare whole databases, so any byte difference fails them).
- [ ] **Step 3: Commit** `Sync: register keys and values in one place, for the phone bridge`.

### Task 3: The phone's file as registers

**Files:**
- Modify: `crates/core/src/sync/komikku.rs` (replace `bridge_chapter`, `bridge_backup`, `bridge_file`, `Place`, `Bridge`; keep `KOMIKKU_DEV = 0`)
- Test: same file

**Interfaces:**
- Consumes: Task 2's keys and values; `State`, `Reg`, `Stamp` (`sync/mod.rs`).
- Produces: `pub fn phone_state(file: &tachibk::Backup, base: Option<&tachibk::Backup>, held: &State, offset: i64, now: u64) -> State`.
  Rules (stamps are shared time: phone ms + `offset`; a phone time of 0 becomes 1; device `KOMIKKU_DEV`):
  - each manga with a url → `manga_key`: `manga_value(favorite, ride from the file)`, stamped `favorite_modified_at`.
  - each chapter with a url → `chapter_key`: cmp `[read, bookmark, last_page_read, history.last_read for that url or 0, history.read_duration or 0]`, stamped max(chapter `last_modified_at` s×1000, that `last_read`).
  - each category name in the file → `category_key`: if `held` has a present value for it, that same value (Komikku's order isn't Inkreel's sort; no change); otherwise `category_value(order, flags, hidden)`; stamped category `last_modified_at` (s×1000) or 1.
  - a manga's categories (orders mapped to names through the file's categories) → `member_key` present, stamped the manga's `favorite_modified_at`.
  - in `base` but gone from `file`: a category → removal stamped `now`; a manga's membership → removal stamped the manga's `favorite_modified_at` in `file` if newer than in `base`, else `now`.

- [ ] **Step 1: Write the failing tests:** `phone_reading_becomes_chapter_registers` (page 7 at lmt 1000 s → cmp `[0,0,7,…]`, stamp 1_000_000+offset, dev 0); `library_state_rides_on_favorite_modified_at`; `existing_category_keeps_inkreels_value`; `category_deleted_on_the_phone_is_a_removal` (in base, not in file → `value: None`, stamp `now`); `manga_without_url_is_skipped`; `zero_phone_time_is_old_news` (stamp 1).
- [ ] **Step 2: Run** `cargo test -p inkreel-core komikku` → fail.
- [ ] **Step 3: Implement** `phone_state`.
- [ ] **Step 4: Run** → pass.
- [ ] **Step 5: Commit** `Phone sync: Komikku's file read as sync registers, stamped with the phone's times`.

### Task 4: What the phone must be told

**Files:**
- Modify: `crates/core/src/sync/komikku.rs`
- Test: same file

**Interfaces:**
- Consumes: Task 1 `FileEdits`, `MangaPatch`, `ChapterPatch`; Task 2 helpers; Task 3 `phone_state`.
- Produces: `pub fn file_edits(file: &tachibk::Backup, merged: &State, offset: i64) -> tachibk::raw::FileEdits`.
  Compare `merged` with what `file` says (via `phone_state(file, None, &State::default(), offset, 0)`'s values, cmp parts only for chapters and manga):
  - chapter differs → `ChapterPatch` with Inkreel's read/bookmark/page, `version` = file's + 1, `last_modified_at` = (stamp − offset)/1000; its history differs → that manga's `history` replaced and its `version` = file's + 1.
  - manga favorite or membership set differs → `MangaPatch { favorite, favorite_modified_at: stamp − offset (ms, the newest of its manga and member registers), date_added (ride) when becoming a favorite, categories: orders of its present member registers }`.
  - a favorite manga in `merged` with no entry in `file` → `add_manga` built from its registers (ride fields, its chapter registers as chapters with `version` 1, history, categories as orders, `favorite_modified_at`).
  - a chapter register for a manga the file has but not that chapter → `add_chapters`.
  - a present category not in `file` → `add_categories`, `order` after the file's largest.
  - a category removal in `merged` that the file still has → nothing (Komikku never removes categories in sync: documented limit).

- [ ] **Step 1: Write the failing tests:** `newer_place_here_is_written_one_version_up`; `library_removal_here_is_written_with_its_time`; `manga_only_here_is_added_to_the_file`; `chapter_only_here_is_added_to_its_manga`; `category_only_here_is_added_after_the_others`; `nothing_differs_nothing_edited` (`file_edits(..).is_empty()`).
- [ ] **Step 2: Run** → fail. **Step 3: Implement.** **Step 4: Run** → pass.
- [ ] **Step 5: Commit** `Phone sync: what Komikku must be told, as edits to its own file`.

### Task 5: The bridge, against a stand-in phone

**Files:**
- Modify: `crates/core/src/sync/komikku.rs`, `crates/core/examples/komikku_bridge.rs`
- Create: `crates/core/src/sync/komikku_phone.rs` (Komikku's merge as in the spec's "Komikku's merge", for the tests and the example's stand-in phone; plain code, not test-only, since examples can't see test code)
- Test: `komikku.rs`

**Interfaces:**
- Consumes: Tasks 1–4; `ProfileStore::sync_merge(&[State], wall_ms, None) -> Result<(usize, usize, State)>`; `sync_clock()`; `sync_state()`.
- Produces:
  ```rust
  #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
  pub struct BridgeReport { pub taken: usize, pub told: usize }
  pub fn bridge(store: &ProfileStore, file: &[u8], base: Option<&[u8]>, wall_ms: u64) -> Result<(BridgeReport, Vec<u8>)>
  pub fn komikku_merge(phone: &tachibk::Backup, file: &tachibk::Backup) -> tachibk::Backup   // in komikku_phone.rs
  ```
  `bridge`: decode `file` (empty = no file yet) and `base`; `phone_state` → `sync_merge(&[phone])` (applies what the phone won, in one transaction) → `file_edits(file, merged)` → `edit_file`. `taken` = registers the phone won, `told` = edits made.

- [ ] **Step 1: Write the failing tests** (each with one Profile, a stand-in phone `Backup`, and rounds of: `out = bridge(store, phone_bytes, base)`; `phone = komikku_merge(phone, decode(out))`; phone uploads):
  - `phone_reads_computer_follows` and `computer_reads_phone_follows` (the latter may need a second round on a version tie; assert it settles within 2).
  - `manga_added_on_the_phone_appears_here` and `manga_added_here_appears_on_the_phone`.
  - `library_removal_travels_both_ways`; `category_membership_travels_both_ways`.
  - `computer_change_after_seeing_the_phones_wins_whatever_the_phone_clock` (phone clock 2 h ahead).
  - `first_contact_with_an_empty_phone` (`bridge(store, &[], None)` → the phone gets the Library) and `first_contact_with_a_full_phone_and_an_empty_profile`.
  - `unknown_fields_survive_rounds` (unknown tags in the phone's file are still there after 3 rounds).
  - `taken_from_the_phone_goes_on_through_the_folder`: a second Profile syncing through a folder with the first gets the phone's page.
- [ ] **Step 2: Run** `cargo test -p inkreel-core komikku` → fail.
- [ ] **Step 3: Implement** `bridge` and `komikku_merge`; switch `examples/komikku_bridge.rs` `bridge` to the new function (`bridge <data-dir> <downloaded> <upload>` keeps its arguments).
- [ ] **Step 4: Run** `cargo test -p inkreel-core` → all pass.
- [ ] **Step 5: Commit** `Phone sync: the bridge (Library, places, history, categories) against a stand-in Komikku`.

### Task 6: The phone's file for a Profile

**Files:**
- Create: `crates/core/src/sync/phone.rs` (add `pub mod phone;` in `sync/mod.rs`)
- Test: same file

**Interfaces:**
- Consumes: Task 5 `bridge`, `BridgeReport`.
- Produces (on `ProfileStore`):
  ```rust
  pub struct PhoneFile { pub bytes: Vec<u8>, pub etag: String }
  pub fn phone_etag(bytes: &[u8]) -> String          // hex of the first 16 bytes of SHA-256
  pub fn phone_take(&self, incoming: Option<&[u8]>, wall_ms: u64) -> Result<(BridgeReport, PhoneFile)>
  pub fn phone_keep(&self, bytes: &[u8]) -> Result<()>
  pub fn phone_login(&self) -> Result<(String, String)>       // makes and keeps phone_user (8 random a–z0–9) and phone_pass (20 random) once
  pub fn phone_new_password(&self) -> Result<String>
  pub fn phone_record(&self, outcome: &std::result::Result<(usize, usize), String>) -> Result<()>  // writes phone_last
  ```
  `phone_take(Some(b))`: `bridge(b, base = kept file)`, then keeps `b` as the base (written to a temporary name, then renamed). `phone_take(None)`: `bridge(kept file or empty, base = kept file)`. Returns the file to hand to the phone.

- [ ] **Step 1: Write the failing tests:** `take_upload_keeps_it_as_the_base`; `download_with_nothing_new_is_the_same_etag_twice`; `a_change_here_changes_the_etag`; `login_is_made_once`; `phone_upload_and_folder_sync_at_once` (two threads, own connections: `phone_take` and `sync_now`, 50 rounds, no error, both changes present).
- [ ] **Step 2: Run** → fail. **Step 3: Implement.** **Step 4: Run** → pass.
- [ ] **Step 5: Commit** `Phone sync: the phone's file kept per Profile; login made on first use`.

### Task 7: The server Komikku talks to

**Files:**
- Create: `app/src/phone_server.rs`; Modify: `app/src/main.rs` (module), `app/Cargo.toml` (`tiny_http = "0.12"`)
- Test: `app/src/phone_server.rs`

**Interfaces:**
- Consumes: Task 6 on `ProfileStore`; `ProfileStore::open(&DataDir, i64)`.
- Produces:
  ```rust
  pub const PHONE_PORT: u16 = 47821;
  pub struct Account { pub profile: i64, pub user: String, pub pass: String }
  pub struct PhoneRequest<'a> { pub method: &'a str, pub path: &'a str, pub auth: Option<&'a str>,
      pub if_none_match: Option<&'a str>, pub body: &'a [u8] }
  pub struct PhoneResponse { pub status: u16, pub etag: Option<String>, pub body: Vec<u8> }
  pub struct PhoneEvent { pub profile: i64, pub outcome: Result<(usize, usize), String> }
  pub fn handle(req: &PhoneRequest, accounts: &[Account], data: &DataDir, wall_ms: u64) -> (PhoneResponse, Option<PhoneEvent>)
  pub struct PhoneServer { /* thread, accounts: Arc<Mutex<Vec<Account>>>, events: Arc<Mutex<Vec<PhoneEvent>>> */ }
  impl PhoneServer { pub fn start(data: DataDir, accounts: Vec<Account>) -> std::io::Result<Self>;
      pub fn set_accounts(&self, a: Vec<Account>); pub fn take_events(&self) -> Vec<PhoneEvent>; pub fn stop(self) }
  pub fn home_address() -> Option<std::net::IpAddr>   // UDP socket "connected" to 10.255.255.255:1, nothing sent
  ```
  `handle`: Basic auth compared in constant time against every account (always all of them); no match → 401 with `WWW-Authenticate: Basic realm="Inkreel"`, empty body, after a 400 ms pause in the worker. Matched: `MKCOL` any path → 201; `GET` a path ending `/backup.proto` → `phone_take(None)`: `If-None-Match` equal to its etag (quotes ignored) → 304, else 200 with the bytes and `ETag: "<etag>"`; `PUT` that path → `phone_take(Some(body))` → 201 with the etag of the returned file (never 412: every upload is merged, never taken wholesale); other paths 404, other methods 405. Logs never name a Profile. Each request opens the Profile on its own connection; four worker threads.

- [ ] **Step 1: Write the failing tests** (calling `handle` directly, with a temp `DataDir` and two Profiles, one hidden): `mkcol_get_put_round`; `get_twice_with_nothing_new_is_304`; `put_is_merged_not_taken_wholesale` (a page newer here survives an upload with an older one); `wrong_logins_look_alike_and_are_slowed` (unknown user, right user wrong password, hidden Profile's user with wrong password: identical status, headers and body, each ≥ 400 ms); `other_paths_and_methods`.
- [ ] **Step 2: Run** `cargo test -p inkreel phone_server` → fail.
- [ ] **Step 3: Implement** `handle`, `PhoneServer` (tiny_http `Server::http(("0.0.0.0", PHONE_PORT))`), `home_address`.
- [ ] **Step 4: Run** → pass.
- [ ] **Step 5: Commit** `Phone sync: Inkreel answers Komikku's WebDAV sync (tiny_http, MIT OR Apache-2.0)`.

### Task 8: Settings → Sync → Phone, with Inkreel as the server

**Files:**
- Modify: `app/src/app.rs`, `app/src/screens/settings.rs`, `app/src/autopilot.rs`

**Interfaces:**
- Consumes: Task 6 and Task 7.
- Produces: `App::phone_server: Option<PhoneServer>`; `App::refresh_phone_server(&mut self)` (opens each Profile from `Profiles::list()` once, collects `Account`s where `phone_mode = serve`, starts / updates / stops the server); `Message::PhoneEvents`; settings `Msg::PhoneMode(PhoneMode)`, `Msg::PhoneNewPassword`; `enum PhoneMode { Off, Serve, Dav }`; autopilot `phone off|serve|dav`.
  - At launch and after `Msg::PhoneMode` / `Msg::PhoneNewPassword` / a Profile deleted: `refresh_phone_server`. A port already in use → the error in Settings ("Another program is using port 47821"), not a dialog.
  - While the server runs, `iced::time::every(1 s)` → `Message::PhoneEvents` → `take_events()`; for each event write `phone_last` (already written by the worker) and, only if `self.session` is that Profile: reload the Library, refresh Settings → Sync's status line if open, toast "Phone synced: N changes taken" when N > 0, and `check_install_offer()`.
  - Settings, inside the Sync card, under a "Phone (Komikku)" heading: three-way choice Off / Inkreel is the server / My own server. Serve shows: "In Komikku's sync settings choose WebDAV and enter:", Address `http://<home_address>:47821`, Folder `komikku`, Username, Password (with "New password"), the status line from `phone_last`, and "Komikku's sync file isn't encrypted. This way it stays on this computer. Inkreel must be open for the phone to sync."

- [ ] **Step 1:** Implement the above.
- [ ] **Step 2: Run** `cargo build -p inkreel && cargo test -p inkreel` → builds, all pass.
- [ ] **Step 3: Real app** (virtual display): Profile with `phone serve`, a shot of Settings → Sync showing address, username, password.
- [ ] **Step 4: Commit** `Phone sync: Settings → Sync → Phone, Inkreel as the server`.

### Task 9: My own WebDAV server

**Files:**
- Create: `app/src/phone_client.rs`; Modify: `app/src/app.rs` (sync on open / leave / close / Sync now), `app/src/screens/settings.rs`, `app/Cargo.toml` (`reqwest` feature `blocking`)
- Test: `app/src/phone_client.rs` (a stub WebDAV server on tiny_http in the test: stores bytes, ETag, honours `If-None-Match` and `If-Match` → 412)

**Interfaces:**
- Consumes: Task 6.
- Produces: `pub fn sync_with_server(store: &ProfileStore, wall_ms: u64) -> Result<(usize, usize), String>` (reads `phone_dav_*`; `MKCOL` each folder level, 201/405/409 fine; `GET` with `If-None-Match: <phone_dav_etag>`: 200 → `phone_take(Some)`, 304 → `phone_take(None)`, 404 → `phone_take(None)`; if the result differs from what the server holds: `PUT` with `If-Match` (when an etag is known) → on success `phone_keep(result)` and `phone_dav_etag` from the response (or the etag of a fresh `GET` if the response has none); 412 → start again once; then `phone_record`).
  - Runs wherever folder sync runs for that Profile (opening, leaving, closing the app, Sync now), after folder sync, on the same background thread; outcome guarded by Profile like `AutoSynced`.
  - Settings, "My own server": Address, Username, Password, Folder (default `komikku`), the status line, and "The phone's sync file isn't encrypted: whoever runs that server can read your Library and anything else Komikku puts in it."

- [ ] **Step 1: Write the failing tests:** `first_sync_puts_the_library`; `phone_change_on_the_server_comes_here`; `nothing_new_is_a_304_and_no_put`; `someone_else_put_first_412_then_retry`.
- [ ] **Step 2: Run** → fail. **Step 3: Implement.** **Step 4: Run** → pass.
- [ ] **Step 5: Commit** `Phone sync: through your own WebDAV server`.

### Task 10: The whole way round, and the notes

**Files:**
- Modify: `crates/core/examples/komikku_bridge.rs` (`phone-webdav <phone-file> <url> <user> <pass>`: Komikku's protocol from the spec with `komikku_merge`), `docs/sync-design.md` (a "Phone (Komikku)" section), `docs/PROGRESS.md`, `GLOSSARY.md` if a new term appears

- [ ] **Step 1: Real app, Inkreel as the server** (virtual display; the stand-in phone run from the session script): A has a Library and serve on; the stand-in phone syncs (reading the login from A's `profile.db`), reads a chapter, adds a manga from a Source A hasn't installed, syncs again; A shows the page, the new manga and the Install offer; A reads on; the phone syncs and has A's page. B, syncing with A through a folder, shows the phone's page. Shots of each.
- [ ] **Step 2: Real app, own server:** the stand-in WebDAV server from `docs/big-bets/job-08/evidence/webdav.py` (or Task 9's stub as an example), A in `dav` mode, the same story.
- [ ] **Step 3: Docs:** design and limits (needs Inkreel open; one phone per Profile; Komikku's tie can take one extra sync; categories deleted here stay on the phone; the file isn't encrypted), PROGRESS status.
- [ ] **Step 4: Run** `cargo test --workspace --locked && cargo clippy --workspace --all-targets --locked` → all pass, no new warnings.
- [ ] **Step 5: Commit** `Phone sync: checked the whole way round in the real app; notes`.
- [ ] **Step 6: With the user:** their phone on Komikku v1.14.3 against Inkreel on this computer (they type the address and login), one read each way.
