# Saved Searches Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** On a Source's page in Browse, a person can save the current search text and filters under a name, run a saved one with one click from the Filters panel, and rename or delete it. Saved searches belong to a Profile and travel in Backups in Komikku's format.

**Architecture:**
- The runner crate converts its filter model (`FilterList`) to and from Komikku's saved-filter JSON.
- The core crate stores saved searches per Profile as opaque JSON. Restore and Create Backup move them through Backup field 600.
- Browse's Filters panel gets a Save button, a row of saved-search chips, and an inline name box and confirm line, following the category rename pattern in Settings.
- Autopilot commands drive it end to end in the virtual display.

**Tech Stack:** Rust 2024 workspace, iced 0.14 (app), rusqlite (core), prost (tachibk), serde_json (runner).

**Spec:** `docs/superpowers/specs/2026-12-20-saved-searches-design.md`

## Global Constraints

- **Backup field:** Backup field `600`, `repeated BackupSavedSearch`, with fields `1 name: string`, `2 query: string`, `3 filterList: string` (JSON) and `4 source: int64`. Field 610 (Feed) is out of scope.
- **Filter JSON format** (Komikku): one object per top-level filter, in order. Each object has these keys:
  - `"_type"`: one of `HEADER`, `SEPARATOR`, `SELECT`, `TEXT`, `CHECKBOX`, `TRISTATE`, `GROUP`, `SORT`, `AUTOCOMPLETE`.
  - `"name"`
  - `"_cmaps"`: maps each mapped field to its Java class name.
- **CHECKBOX, TRISTATE, TEXT, SELECT:** `"state"` is a **string**, and `_cmaps.state` is `java.lang.Boolean`, `java.lang.Integer` or `java.lang.String` to match. TriState is 0 ignore, 1 include, 2 exclude.
- **SELECT:** also has `"values"`, an array of strings.
- **GROUP:** `"state"` is an array of child objects (an entry can be `null`).
- **SORT:** has `"values"` and a `"state"` that is `{"index": n, "ascending": b}` or `null`.
- **`_cmaps.name`:** always `java.lang.String`.
- **No filters:** written as `"[]"`.
- Saved searches belong to one Profile and one Source. Names are unique per Source, ignoring case (`COLLATE NOCASE`, our call, like Profile names).
- **Restore only adds.** A saved search whose Source and name already exist is skipped, so the local copy wins.
- **Create Backup** includes every saved search in the Profile, including those for Sources not installed. Stored `filters_json` passes through byte for byte.
- **Applying a saved search:** a saved filter is applied only when the filter at the same position has the same kind and the same name, and the same rule holds inside Groups. Everything else is skipped, and the skipped ones are counted.
- **Changed-filters message:** "1 saved filter no longer exists on this Source" / "{n} saved filters no longer exist on this Source".
- **Save** is enabled when the search text isn't blank or at least one filter is set. The Saved row is hidden when this Source has none.
- No new dependencies. `cargo build --workspace --locked` and `cargo test --workspace --locked` must pass.
- App runs for testing happen **only** in the virtual display, following the recipe in `docs/PROGRESS.md` (`env -u WAYLAND_DISPLAY -u DISPLAY dbus-run-session --config-file=dev/test-session-bus.conf -- kwin_wayland --virtual --xwayland …`), never on the real screens.

## Review Focus

1. **A saved search from another app or fork whose JSON isn't a list** (garbage, or an object). Expected: no filters are applied, the search text still runs, and the panel says "This saved search's filters couldn't be read". The test goes in Task 1 (`unreadable_json_is_an_error`), and the handling in Task 5.
2. **A saved search that came from the phone with an `AUTOCOMPLETE` filter or a type Inkreel doesn't know.** Expected: it's counted as skipped when it has a value, and it's kept untouched in the next Backup. Tests: Task 1 (`unknown_and_changed_filters_are_skipped_and_counted`) and Task 4 (`saved_search_json_passes_through_unchanged`).
3. **Renaming to a name another saved search on the same Source already uses, differing only in case.** Expected: refused, with "There's already a saved search called …". The test goes in Task 3 (`rename_refuses_a_name_taken_on_the_same_source`).
4. **Switching Source, or going back to the Source list, while the name box or a confirm line is open.** Expected: they close, and the next Source shows its own saved searches. Task 5 resets this state in `PickSource` and `Sources`; the end-to-end script switches Source with the name box open.
5. **Restoring the same Backup twice.** Expected: no duplicates, and the second restore reports 0 saved searches added. The test goes in Task 4 (`restore_adds_saved_searches_once`).

---

### Task 1: Komikku saved-filter JSON for `FilterList`

**Files:**
- Create: `crates/runner/src/saved_filters.rs` (the conversion and its tests)
- Modify: `crates/runner/src/lib.rs` (add `mod saved_filters;`, which needs no re-export because it only adds methods to `FilterList`)

**Interfaces:**
- Consumes: `FilterList { pub filters: Vec<Filter>, .. }`, `FilterList::reset()`, `FilterList::new`, `Filter`, `TriState`, `SortState` (all in `source_config.rs`)
- Produces:
  - `impl FilterList { pub fn saved_json(&self) -> String }`: this list in Komikku's format.
  - `impl FilterList { pub fn apply_saved_json(&mut self, json: &str) -> Result<usize, serde_json::Error> }`: resets to the Source's defaults, applies what matches, and returns how many saved filters **with a value** couldn't be applied. An empty or blank `json` means `"[]"`. It is an `Err` only when the text isn't a JSON array.

- [ ] **Step 1: Write the failing tests** in `saved_filters.rs` (`#[cfg(test)] mod tests`). Build the list directly with `FilterList::new(vec![...])`:
  - `Header("Note")`
  - `Separator`
  - `CheckBox{"Completed"}`
  - `TriState{"Gore"}`
  - `Text{"Author"}`
  - `Select{"Status", ["Any","Ongoing","Completed"], 0}`
  - `Sort{"Sort", ["Popular","Latest"], None}`
  - `Group{"Language", [CheckBox "Japanese", CheckBox "Korean"]}`

  Every state starts at its default. Then set: Completed = true, Gore = Exclude, Author = "Oda", Status = 2, Sort = `Some{index 1, ascending true}`, Korean = true.

  `saved_json_is_komikku_format`: `serde_json::from_str::<Value>(&list.saved_json())` equals the following. Key order doesn't matter; `S` is `"java.lang.String"`.
  ```rust
  json!([
    {"_type":"HEADER","name":"Note","_cmaps":{"name":S}},
    {"_type":"SEPARATOR","name":"","_cmaps":{"name":S}},
    {"_type":"CHECKBOX","name":"Completed","state":"true","_cmaps":{"name":S,"state":"java.lang.Boolean"}},
    {"_type":"TRISTATE","name":"Gore","state":"2","_cmaps":{"name":S,"state":"java.lang.Integer"}},
    {"_type":"TEXT","name":"Author","state":"Oda","_cmaps":{"name":S,"state":S}},
    {"_type":"SELECT","name":"Status","values":["Any","Ongoing","Completed"],"state":"2","_cmaps":{"name":S,"state":"java.lang.Integer"}},
    {"_type":"SORT","name":"Sort","values":["Popular","Latest"],"state":{"index":1,"ascending":true},"_cmaps":{"name":S}},
    {"_type":"GROUP","name":"Language","_cmaps":{"name":S},"state":[
      {"_type":"CHECKBOX","name":"Japanese","state":"false","_cmaps":{"name":S,"state":"java.lang.Boolean"}},
      {"_type":"CHECKBOX","name":"Korean","state":"true","_cmaps":{"name":S,"state":"java.lang.Boolean"}}]}
  ])
  ```
  Also, a Sort with `state: None` serializes `"state": null`.

  `saved_json_round_trips`: take `let saved = list.saved_json()`, call `list.reset()`, then `assert_eq!(list.apply_saved_json(&saved).unwrap(), 0)`, and the filters equal the set ones again. `apply_saved_json("")` and `apply_saved_json("[]")` both return `Ok(0)` and leave the defaults.

  `applies_what_komikku_writes`: apply a hand-written Komikku array. Index 6 has `"state": null` for Sort, and the Group has a `null` child at index 0. Expected: the Group's child 0 is untouched, and the other values are applied. Native JSON values (`true`, `2`) are also accepted where Komikku writes strings.

  `unknown_and_changed_filters_are_skipped_and_counted`: apply an array where:
  - index 2 is `CHECKBOX` named `"Finished"`, which is renamed here, with `"true"`. Skipped and counted.
  - index 3 is `AUTOCOMPLETE` with `"state":["x"]`. Skipped and counted.
  - index 5 is `SELECT` `"Status"` with `"state":"7"`. Out of range: skipped and counted.
  - the Group's child 0 is `TRISTATE` `"Japanese"` with `"state":"0"`. Wrong kind, but no value: skipped, **not** counted.
  - one extra entry past the end is `TEXT` `"Extra"` with `"state":"x"`. Counted.

  The function returns `Ok(4)`, and every matching entry is applied.

  `unreadable_json_is_an_error`: `apply_saved_json("{}")` and `apply_saved_json("not json")` both return `Err`.

- [ ] **Step 2: Run** `cargo test -p inkreel-runner saved_filters`. Expected: compile failure, because `saved_json` and `apply_saved_json` aren't defined.

- [ ] **Step 3: Implement both methods** in `saved_filters.rs`. Parse with `serde_json::from_str::<Vec<Value>>`, zip by index, and recurse into Groups.
  - A saved entry matches when its `_type` is this filter's kind and its `name` equals the filter's name.
  - HEADER and SEPARATOR entries are ignored and never counted.
  - "Has a value" means: CHECKBOX true, TRISTATE ≠ 0, TEXT not empty, SELECT ≠ 0, SORT not null, any other `state` that isn't null, `""`, `"0"`, `"false"` or `[]`, or, for a GROUP that doesn't match, the sum over its children.

- [ ] **Step 4: Run** `cargo test -p inkreel-runner`. Expected: all pass, including the existing `filter_changes_are_only_what_differs`.

- [ ] **Step 5: Commit** `crates/runner/src/saved_filters.rs crates/runner/src/lib.rs` with "Runner: Komikku saved-search filter JSON".

### Task 2: Backup field 600 in tachibk

**Files:**
- Modify: `crates/tachibk/src/lib.rs`: the `Backup` struct, a new message, and a test in its `mod tests`
- Modify: `crates/tachibk/examples/demo_backup.rs`: add one saved search, used by Task 5's end-to-end run

**Interfaces:**
- Produces:
  ```rust
  #[derive(Clone, PartialEq, Message)]
  pub struct BackupSavedSearch {
      #[prost(string, tag = "1")] pub name: String,
      #[prost(string, tag = "2")] pub query: String,
      #[prost(string, tag = "3")] pub filter_list: String,
      #[prost(int64, tag = "4")] pub source: i64,
  }
  // in Backup:
  #[prost(message, repeated, tag = "600")] pub saved_searches: Vec<BackupSavedSearch>,
  ```

- [ ] **Step 1: Write the failing test** `saved_searches_are_field_600`. Encode a `Backup` holding only `saved_searches: vec![BackupSavedSearch { name: "Romance".into(), query: "love".into(), filter_list: "[]".into(), source: 42 }]` with prost's `encode_to_vec()`. Assert that the bytes start with `[0xC2, 0x25]`, the key for field 600 with wire type 2, and that decoding gives back the same `Backup`.
- [ ] **Step 2: Run** `cargo test -p tachibk saved_searches`. Expected: a compile failure, because there's no `saved_searches` field and no `BackupSavedSearch`.
- [ ] **Step 3: Add the message and the field** as in Interfaces. Fix any `Backup { .. }` literal that now fails to compile; most use `..Default::default()`.
- [ ] **Step 4: Run** `cargo test -p tachibk`. Expected: pass.
- [ ] **Step 5: Demo backup.** Push one saved search for `MANGADEX_EN` into the backup `demo_backup.rs` writes:
  - name `"Demo moon"`
  - query `"moon"`
  - `filter_list` = `[{"_type":"CHECKBOX","name":"Gone filter","state":"true","_cmaps":{"name":"java.lang.String","state":"java.lang.Boolean"}}]`

  This entry deliberately no longer matches anything, so Task 5 can see the changed-filters message. Run `cargo run -p tachibk --example demo_backup -- <scratchpad>/demo.tachibk`. Expected: it writes the file.
- [ ] **Step 6: Commit** `crates/tachibk/src/lib.rs crates/tachibk/examples/demo_backup.rs` with "Backup: saved searches (field 600)".

### Task 3: Saved-search storage per Profile

**Files:**
- Create: `crates/core/src/saved_search.rs` (the type, `impl ProfileStore` and tests)
- Modify: `crates/core/src/lib.rs` (`pub mod saved_search;`)
- Modify: `crates/core/src/schema.rs`, inside `PROFILE`:
  ```sql
  CREATE TABLE IF NOT EXISTS saved_search (
      id           INTEGER PRIMARY KEY,
      source       INTEGER NOT NULL,
      name         TEXT NOT NULL COLLATE NOCASE,
      query        TEXT NOT NULL DEFAULT '',
      filters_json TEXT NOT NULL DEFAULT '[]',
      UNIQUE (source, name)
  );
  ```

**Interfaces:**
- Produces, in `inkreel_core::saved_search`:
  ```rust
  #[derive(Clone, Debug, PartialEq)]
  pub struct SavedSearch { pub id: i64, pub source: i64, pub name: String, pub query: String, pub filters_json: String }
  impl ProfileStore {
      /// This Source's saved searches, in the order they were first saved.
      pub fn saved_searches(&self, source: i64) -> Result<Vec<SavedSearch>>;
      pub fn saved_search_exists(&self, source: i64, name: &str) -> Result<bool>;
      /// Saves, or replaces the query and filters of the one with this name (keeping its place).
      pub fn save_search(&self, source: i64, name: &str, query: &str, filters_json: &str) -> Result<i64>;
      /// `Ok(false)` when another saved search on the same Source has that name.
      pub fn rename_saved_search(&self, id: i64, name: &str) -> Result<bool>;
      pub fn delete_saved_search(&self, id: i64) -> Result<()>;
  }
  ```

- [ ] **Step 1: Write the failing tests**, using the `store()` helper pattern from `local.rs` tests:
  - `saves_lists_and_replaces_per_source`: save A and B on Source 1 and C on Source 2. `saved_searches(1)` names are `["A","B"]`. Saving `"a"` on Source 1 with a new query keeps the list `["A","B"]`, and A's query is replaced. `saved_search_exists(1, "b")` is true. `saved_searches(2)` is `["C"]`.
  - `rename_refuses_a_name_taken_on_the_same_source`: with A and B on Source 1 and A on Source 2:
    - renaming B to `"a"` returns `Ok(false)`;
    - renaming B to `"b2"` returns `Ok(true)`;
    - renaming Source 1's A to `"A"` (its own name) returns `Ok(true)`.
  - `delete_removes_only_that_one`.
- [ ] **Step 2: Run** `cargo test -p inkreel-core saved_search`. Expected: a compile failure, because the module doesn't exist.
- [ ] **Step 3: Implement.** `save_search` uses `INSERT … ON CONFLICT(source, name) DO UPDATE SET query = excluded.query, filters_json = excluded.filters_json`. Names are trimmed before they're stored.
- [ ] **Step 4: Run** `cargo test -p inkreel-core`. Expected: all pass.
- [ ] **Step 5: Commit** `crates/core/src/saved_search.rs crates/core/src/lib.rs crates/core/src/schema.rs` with "Core: saved searches per Profile".

### Task 4: Saved searches in Restore and Create Backup

**Files:**
- Modify: `crates/core/src/backup.rs`: `RestoreReport`, `restore`, `create`, and tests
- Modify: `app/src/screens/profiles.rs`: `restore_summary`, plus a new `#[cfg(test)] mod tests`

**Interfaces:**
- Consumes: `Backup.saved_searches`, `BackupSavedSearch` (Task 2) and the `saved_search` table (Task 3)
- Produces: `RestoreReport { pub saved_searches_added: usize, .. }`

- [ ] **Step 1: Write the failing tests** in `backup.rs` tests:
  - `restore_adds_saved_searches_once`: the Profile already has `("Romance", Source 42)`. The Backup holds:
    - `("romance", 42)` with other filters, which is skipped;
    - `("Isekai", 42)`;
    - `("Isekai", 7)`;
    - one with a blank name, which is ignored;
    - one with an empty `filter_list`, which is stored as `"[]"`.

    The report's `saved_searches_added` is 3, and Romance keeps its own filters. A second identical restore reports 0.
  - `create_includes_every_saved_search`: three saved searches over two Sources, one of them not in the `source` table, all end up in `create(&store)?.saved_searches` in save order.
  - `saved_search_json_passes_through_unchanged`: restore a Komikku entry with `AUTOCOMPLETE` JSON, then create. `filter_list` is byte-for-byte equal.

  And in `profiles.rs`: `restore_summary_counts_saved_searches`. With `saved_searches_added: 2`, the summary contains `"2 saved searches"`. With 0, it doesn't mention them.
- [ ] **Step 2: Run** `cargo test -p inkreel-core backup` and `cargo test -p inkreel restore_summary`. Expected: compile failures, because the field doesn't exist.
- [ ] **Step 3: Implement.**
  - **Restore:** after the repos loop, `INSERT OR IGNORE INTO saved_search (source, name, query, filters_json)` for each entry with a non-blank name. Use `"[]"` for a blank `filter_list`, and add the count of inserted rows.
  - **Create:** `SELECT source, name, query, filters_json FROM saved_search ORDER BY id` into `backup.saved_searches`.
  - **`restore_summary`:** pushes `"{n} saved searches"` when n > 0.
- [ ] **Step 4: Run** `cargo test --workspace --locked`. Expected: all pass.
- [ ] **Step 5: Commit** `crates/core/src/backup.rs app/src/screens/profiles.rs` with "Backup: restore and create saved searches".

### Task 5: Saved searches in Browse's Filters panel

**Files:**
- Modify: `app/src/screens/browse.rs`: state, messages, update and view
- Modify: `app/src/autopilot.rs`: new commands and their lines in the doc comment
- Modify: `docs/PROGRESS.md`:
  - mark "Saved searches in Browse" done under Planned next;
  - mark the "Saved filter presets in Browse" gap row as done;
  - add the new autopilot commands where the test recipe lists them, if they're listed there.

**Interfaces:**
- Consumes: `FilterList::saved_json` and `apply_saved_json` (Task 1), and the `ProfileStore` saved-search methods plus `SavedSearch` (Task 3). Store calls are synchronous, as `set_setting` is in Browse today.
- Produces:
  - New `State` fields:
    - `saved: Vec<SavedSearch>`
    - `naming: Option<(Option<i64>, String)>`: the name box, where `None` means a new save and `Some(id)` means a rename.
    - `confirm: Option<SavedConfirm>`
    - `saved_menu: Option<i64>`
    - `active_saved: Option<String>`
    - `saved_note: Option<String>`
  - `enum SavedConfirm { Replace(String), Delete(i64) }`.
  - New `Msg` variants:
    - `SaveSearch`, `SavedName(String)`, `SubmitSavedName`, `CancelSaved`
    - `ConfirmSaved`, `RunSaved(i64)`, `SavedMenu(i64)`
    - `RenameSaved(i64)`, `AskDeleteSaved(i64)`
  - New autopilot commands:
    - `save-search <name>`: Save, type the name, submit, and accept a Replace confirm.
    - `saved-search <name>`: click that chip.
    - `saved-rename <name>=<new>`
    - `saved-delete <name>`: open its menu, Delete, confirm.
    - `saved-name-open`: press Save and leave the name box open.
    - `log-saved`: logs the line `autopilot: saved=[…] query=… active=<n> label=… note=…`.

- [ ] **Step 1: Write the end-to-end script and add the autopilot commands first**, using the commands under Produces. Each one goes through the same `Msg`s the UI sends, as the existing `filter` and `category` commands do. The script lives in the scratchpad, with `<S>` as the scratchpad run folder:
  ```
  create Tester <S>/demo.tachibk
  waitfor question
  phone-settings no
  waitfor runner
  nav extensions
  wait 5
  install MangaDex
  waitfor checks
  nav browse
  source MangaDex
  waitfor browse
  filters
  log-saved                                   # saved=["Demo moon"]
  saved-search Demo moon
  waitfor browse
  log-saved                                   # query=moon label=Demo moon note=1 saved filter no longer exists on this Source
  shot <S>/shots/1-demo.png
  expand Original language
  filter Original language/<Korean child as labelled>=on
  log-saved                                   # label=Search results (changed after running) note=None
  save-search Korean
  filter-reset
  saved-search Korean
  waitfor browse
  log-saved                                   # saved=["Demo moon","Korean"] active=1 label=Korean
  shot <S>/shots/2-korean.png
  save-search korean                          # replace via confirm: still 2 saved
  saved-rename Korean=Korean only
  saved-delete Demo moon
  log-saved                                   # saved=["Korean only"]
  shot <S>/shots/3-after.png
  saved-name-open
  nav browse
  source <another installed Source, or MangaDex again>
  log-saved                                   # name box closed (naming=None), this Source's own list
  quit
  ```
  Run it in the virtual display (Global Constraints). Expected now: `log-saved` and the Save path find nothing, so the log lines don't match the comments.
- [ ] **Step 2: Implement the state, the messages and the update** in `browse.rs`:
  - **`PickSource`:** loads `saved` from the store and clears `naming`, `confirm`, `saved_menu`, `active_saved` and `saved_note`. `Sources` clears them too.
  - **`SubmitSavedName`:** trims the name. A blank name does nothing.
    - **Rename:** `rename_saved_search`. On `false`, toast `There's already a saved search called "{name}"`.
    - **New save:** when `saved_search_exists`, set `confirm = Replace(name)`. Otherwise call `save_search(source, name, query.trim(), filters.saved_json())`, then reload `saved`.
  - **`RunSaved(id)`:**
    - Run `apply_saved_json` on the loaded filters, and set `query`, `listing = Search` and `active_saved = Some(name)`.
    - On `Ok(n > 0)`, `saved_note` is the message from Global Constraints. On `Err`, it's "This saved search's filters couldn't be read", with no filters applied.
    - Then `fetch(state, s, 1)`.
  - **Changes after running:** `SetFilter`, `ResetFilters`, `Query`, `Listing` and `Search` set `active_saved = None` and `saved_note = None`.
- [ ] **Step 3: Implement the view** in `filter_panel` and `listing`:
  - **Header:** Save goes between Reset and Apply, disabled when the Save rule is false.
  - **Saved row:** under the header, when `saved` isn't empty. Each chip is a `mouse_area(button)` whose `on_press` is `RunSaved` and whose `on_right_press` is `SavedMenu`.
  - **Chip menu:** an open menu shows Rename and Delete inline under the row.
  - **Name box and confirms:** when `naming` is set, a name box with Save and Cancel replaces the row. It follows Settings' category rename (`app/src/screens/settings.rs` `RenameCategory`) and is focused on open. Confirms are one line each: `Replace "{name}"?` / `Delete "{name}"?` with the action and Cancel.
  - **Note:** `saved_note` appears in muted text under the row.
  - **Results tab:** shows `active_saved` when it's set.
- [ ] **Step 4: Run** `cargo build --workspace --locked`, `cargo test --workspace --locked` and `cargo clippy --workspace` (the warning count must not rise above 17), then the Step 1 script in the virtual display. Expected:
  - Every `log-saved` line matches its comment.
  - Shots 1–3 show the chips, the Demo moon note, and Korean results with the Korean label on the tab.
  - `journalctl --user` over the run window shows no kwallet, ksecret, portal or coredump lines.
- [ ] **Step 5: Update `docs/PROGRESS.md`** as listed under Files, then commit `app/src/screens/browse.rs app/src/autopilot.rs docs/PROGRESS.md` with "Browse: saved searches in the Filters panel".
