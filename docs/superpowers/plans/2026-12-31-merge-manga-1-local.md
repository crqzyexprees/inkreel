# Merged manga, part 1: on this computer — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Merge a manga with the same manga on other Sources into one Library entry with one chapter list, on one computer: make, read, update, change, undo.

**Architecture:** Komikku's model. A merged manga is a `manga` row with `source = 6969` and the first manga's `url`; table `merged` holds one reference per Source plus one to itself (where the duplicates mode lives). Its chapters are its Sources' own `chapter` rows, gathered in `crates/core/src/merge.rs`. The existing per-manga reads (`chapters_shown`, Library counts, downloads, page counts, bookmarks) become merge-aware in core, so screens change little. Each `ChapterInfo` keeps its own `manga_id`, which is how the app finds the Source to read from.

**Tech Stack:** Rust; rusqlite (`crates/core`); iced 0.14 (`app`).

**Spec:** `docs/superpowers/specs/2026-12-31-merge-manga-design.md`

**Parts** (one plan each, each leaves a working app): **1 this plan**; 2 Backups (field 600 both ways); 3 Sync between computers; 4 Sync with the phone (re-issuing). Until part 2 lands, a Backup made here leaves merged manga out rather than writing them without references (Task 2, last step).

## Global Constraints

- Merged Source id **6969**. Duplicates modes stored as Komikku's numbers: 0 every copy, 1 by priority, 2 most chapters, 3 highest chapter. A merge made here starts at **1**.
- References as Komikku makes them: the original `info=1, updates=1, priority=0, downloads=1`; an added Source the same with `info=0`; itself `manga_source=6969, updates=0, priority=-1, downloads=0`, mode on this row.
- By priority: Sources in ascending priority (ties: reference id); a chapter with a recognised number (`chapter_number > 0`) is skipped when a Source **before it** already gave that number; unrecognised numbers always kept.
- Hiding, opening-redirect and the missing Merge button apply only while the merged manga is in the Library.
- A picked Source that isn't in the Library is put in it, in the original's categories.
- Reading stays on each Source's own chapters. No chapter may count twice in a badge unless the mode is 0.
- Words in the UI: "Merged", "Sources", "Unmerge", "Info". Never "reference" or "member".
- Tests first; `cargo test --workspace` stays green; no warnings.
- Windows that open for checks run only in the nested virtual display (`dev/` scripts), never on the real monitors.

## Review Focus

1. A Source that is in two merged manga (can arrive from the phone later): which page opens, and nothing crashes or double-hides.
2. A merged manga whose Source's manga row was deleted (reference with `manga_id` NULL): the list shows the rest; the Sources panel names what's missing.
3. Changing the order or mode after reading: chapters read on a now-hidden copy stay read in the list and the badge.
4. Chapters without a number on two Sources: all shown, none lost, reader next/previous still walks the list in order.
5. Unmerge and Remove when the Source's own Library state differs (in / out): nothing vanishes from the Library, nothing is deleted but the merged manga.

---

### Task 1: The `merged` table and the core of merging

**Files:** Create `crates/core/src/merge.rs`; modify `crates/core/src/schema.rs`, `crates/core/src/lib.rs` (`pub mod merge;`, re-exports).

**Interfaces — Produces:**
```rust
pub const MERGED_SOURCE: i64 = 6969;
#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum Duplicates { All = 0, ByPriority = 1, MostChapters = 2, HighestChapter = 3 }   // from_i64: unknown → All
pub struct MergeSource { pub ref_id: i64, pub manga_id: Option<i64>, pub source: i64, pub url: String, pub title: String,
                         pub info: bool, pub updates: bool, pub priority: i64, pub downloads: bool, pub in_library: bool, pub chapters: i64 }
pub enum Merged { New(i64), Added(i64), Already(i64) }           // the merged manga's id
impl ProfileStore {
    pub fn merge_manga(&self, into: i64, other: i64) -> Result<Merged>;   // into: a plain manga or a merged one
    pub fn merge_sources(&self, merged: i64) -> Result<Vec<MergeSource>>; // priority order, itself left out
    pub fn merged_for(&self, manga_id: i64) -> Result<Option<i64>>;       // the oldest merged manga in the Library it's a Source of
    pub fn is_merged(&self, manga_id: i64) -> Result<bool>;               // its source is 6969
    pub fn duplicates(&self, merged: i64) -> Result<Duplicates>;
    pub fn set_duplicates(&self, merged: i64, mode: Duplicates) -> Result<()>;
    pub fn move_merge_source(&self, ref_id: i64, up: bool) -> Result<()>; // rewrites priorities 0..n in the new order
    pub fn set_merge_info(&self, ref_id: i64) -> Result<()>;              // exactly one Info Source; copies its details to the merged row
    pub fn set_merge_updates(&self, ref_id: i64, on: bool) -> Result<()>;
    pub fn remove_merge_source(&self, ref_id: i64) -> Result<bool>;       // false: it's the last one
    pub fn unmerge(&self, merged: i64) -> Result<()>;
}
```
Schema (`merged`): `id, info_manga, get_chapter_updates, chapter_sort_mode, chapter_priority, download_chapters, merge_id REFERENCES manga(id) ON DELETE CASCADE, merge_url, manga_id REFERENCES manga(id) ON DELETE SET NULL, manga_url, manga_source`, unique `(merge_id, manga_source, manga_url)`, index on `manga_id`.

- [ ] **Step 1: failing tests** in `merge.rs` (`store()` helper as in `feed.rs` tests; manga via `upsert_manga`):
  - `merging_two_manga_makes_a_merged_one_like_komikkus`: A (in Library, category "c") + B (not in Library) → `Merged::New(m)`; row `m`: source 6969, A's url/title, favorite, category "c"; three references with the Global Constraints' values; mode 1; B now in the Library in "c"; A unchanged.
  - `merging_into_a_merged_manga_adds_a_source_once`: `merge_manga(m, c)` → `Added(m)`; again → `Already(m)`; `merge_manga(a, a)` and merging a 6969 manga as `other` are errors.
  - `a_source_of_another_merged_manga_is_refused`: C already a Source of m2 → `Err` whose text contains the other's title.
  - `an_old_merged_manga_out_of_the_library_is_replaced_and_one_in_it_is_reused`: (Komikku's rule on an existing `(6969, A.url)` row).
  - `as_edits_reading_mode_and_sort_come_along`: A has a `manga_edit` title, `viewer_flags`, `chapter_flags` → merged row has the same.
  - `order_info_updates_and_removal`: `move_merge_source`, `set_merge_info` (one info; merged row takes B's title/cover/author/description), `set_merge_updates`; `remove_merge_source` on the Info Source makes the next one Info; the last one returns `false`.
  - `unmerge_puts_the_manga_back`: Sources in the Library show again (`merged_for` → None), merged row gone; when no Source is in the Library the Info Source is added with the merged manga's categories.
  - `merged_for_only_counts_merged_manga_in_the_library_and_picks_the_oldest`.
- [ ] **Step 2:** run `cargo test -p inkreel-core merge::` → FAIL (no module).
- [ ] **Step 3:** implement. `merge_manga` in one `write_tx`. Copy `manga_edit` row and custom cover file (see `edit.rs`) to the merged manga.
- [ ] **Step 4:** run → PASS. **Step 5:** commit "Merged manga: table and merging".

### Task 2: One chapter list, and counts that follow it

**Files:** modify `crates/core/src/merge.rs`, `crates/core/src/library.rs`, `crates/core/src/backup.rs` (create only).

**Interfaces — Produces:**
```rust
pub fn gather(lists: Vec<(i64 /*priority*/, i64 /*ref id*/, Vec<ChapterInfo>)>, mode: Duplicates) -> Gathered;
pub struct Gathered { pub shown: Vec<ChapterInfo>, pub copies: HashMap<i64 /*shown chapter id*/, Vec<ChapterInfo>> } // hidden copies of each shown one
impl ProfileStore {
    pub fn gathered(&self, merged: i64) -> Result<Gathered>;      // each Source's hidden scanlators, then the merged manga's, then duplicates
    pub fn chapter_owners(&self, manga_id: i64) -> Result<Vec<i64>>; // a merged manga's Sources' manga ids, else [manga_id]
    pub fn library_all(&self) -> Result<Vec<LibraryEntry>>;       // what library() returned before
}
```
Changed behaviour: `chapters_shown(merged)` = `gathered().shown` ordered by chapter number descending (unnumbered by upload date among them), each chapter's `read`/`bookmark` **or-ed with its copies'** and `last_page_read` its own; `set_chapters_read` and `set_bookmark`… stay per id, new `set_chapters_read_with_copies(merged, ids, read)`; `downloaded_chapters`, `chapter_page_counts`, `manga_page_bookmarks`, `excluded_scanlators`' scanlator list go through `chapter_owners`; `library()` leaves out Sources of a merged manga in the Library unless setting `library_show_merged_sources` = "1", and a merged entry's `total/unread/downloaded/bookmarked/started/last_read` come from its gathered list; `manga(id)` likewise for a merged id; `history`, `recent`, `reading_time_by_manga` report a Source's rows under its merged manga (one line per merged manga, newest).

- [ ] **Step 1: failing tests**:
  - `by_priority_skips_a_number_an_earlier_source_gave`: A {1,2,3 and two "3" by different scanlators}, B {3,4, unnumbered x} → shown: A's 1,2,3,3 + B's 4,x; copies[A.3] has B.3; swapping priority shows B's 3 once and A's 1,2.
  - `the_other_modes`: All → everything; MostChapters → only A's; HighestChapter → only B's; unknown number → All.
  - `read_on_a_hidden_copy_counts_as_read`: B.3 read → shown A.3 `read`; unread count excludes it; `set_chapters_read_with_copies(m, [A.3], false)` clears both.
  - `the_library_shows_the_merged_manga_and_hides_its_sources`: `library()` has m and not A/B; counts match the gathered list; with the setting "1" all three; merged manga out of the Library → A and B back.
  - `history_and_reading_time_come_under_the_merged_manga`.
  - `downloads_and_page_counts_cover_every_source`.
  - `a_reference_without_its_manga_is_skipped` (Review Focus 2).
  - `backups_leave_merged_manga_out_until_references_are_written` (`backup::create` has no `source == 6969` manga; its Sources are written as plain manga).
- [ ] **Step 2:** run → FAIL. **Step 3:** implement. **Step 4:** `cargo test -p inkreel-core` → PASS. **Step 5:** commit "Merged manga: one chapter list, Library counts".

### Task 3: The merged manga's page, and getting to it

**Files:** modify `app/src/screens/manga.rs`, `app/src/screens/library.rs` (`open_manga`), `app/src/screens/settings.rs`, `app/src/app.rs`; create `app/src/screens/merge.rs` (the Sources panel and its messages).

**Interfaces — Produces:** `manga::State::merge: Option<merge::Panel>` (`Some` for a merged manga: `sources: Vec<MergeSource>`, `mode: Duplicates`, `open: bool`, `confirm: Option<Confirm>`); `Message::Merge(merge::Msg)`; `merge::Msg { Toggle, Mode(Duplicates), Up(i64), Down(i64), Info(i64), Updates(i64, bool), OpenSource(i64), AskRemove(i64), AskUnmerge, Cancel, Confirmed, Add, Picked(RunnerManga), MergeConfirmed }`.

- `open_manga(id, back)`: when `merged_for(id)` is `Some(m)` and the caller didn't ask for the Source's own page, open `m` (`open_manga_own(id, back)` opens the Source's own page: used by the panel's "Open").
- Page of a merged manga: header line "Merged: *Source*, *Source*"; each chapter row carries its Source's name; **Sources ▾** button and panel (rows: ↑ ↓, "Info" mark/button, "Check for new chapters" checkbox, "Open", "Remove"; Duplicates pick list; "Add a Source"; "Unmerge"); no Migrate, no "Open in browser" (they're on a Source's own page); mark read/unread and "mark previous" use `set_chapters_read_with_copies`.
- Refresh on a merged manga: every Source with updates on, through the existing per-manga refresh code (one `Refreshed(id, …)` per Source, the page keeps `loading` until all answered and lists which failed); the Info Source's details are copied to the merged row afterwards (`set_merge_info` does it).
- "In Library ✓" off on a merged manga: `set_favorite(m, false)`; Sources show again.
- Settings → Library: "Show a merged manga's Sources in the Library too" (`library_show_merged_sources`).

- [ ] **Step 1: failing tests** (with `App::for_test()`): `opening_a_source_opens_its_merged_manga`, `the_panel_reorders_and_the_list_follows`, `removing_the_last_source_is_refused_and_unmerge_asks_first`, `a_refresh_of_a_merged_manga_waits_for_every_source` (drive with `Refreshed(id, …)` messages; a failing Source is named, the others' chapters arrive).
- [ ] **Step 2:** run → FAIL. **Step 3:** implement. **Step 4:** `cargo test -p inkreel` → PASS. **Step 5:** commit "Merged manga: its page and the Sources panel".

### Task 4: Merging from a manga's page

**Files:** modify `app/src/screens/manga.rs`, `app/src/screens/browse.rs` (`GlobalBack` gets `merging: Option<i64>`), `app/src/screens/merge.rs`.

- **Merge** button on a plain manga's page (not Local, not a Source of a merged manga in the Library) and "Add a Source" in the panel → `search_all_from(source_title)` with `merging = Some(manga id)`; the results view shows "Pick the same manga on another Source to merge it with *Title*."; the manga itself and Sources already merged are marked "Already merged" and don't respond.
- Clicking a result in that mode asks "Merge *Result title* (*Source*) into *Title*?" (Merge / Cancel); yes → the result is saved as a manga (`upsert_manga`, as `open_found` does), `merge_manga(target, it)`, back to the manga's page, which is now the merged manga's, and its Refresh starts.
- [ ] **Step 1: failing tests**: `picking_a_result_asks_and_then_merges`, `the_manga_itself_cannot_be_picked`, `cancel_leaves_everything_as_it_was`.
- [ ] **Steps 2–5** as above; commit "Merged manga: merging from a manga's page".

### Task 5: Reading, Library Update and Downloads across Sources

**Files:** modify `app/src/screens/reader.rs`, `app/src/update.rs`, `app/src/downloads.rs`, `app/src/screens/history.rs`, `app/src/screens/home.rs`, `app/src/screens/stats.rs`, `app/src/screens/update_failures.rs`, `crates/core/src/watch.rs`, `crates/core/src/migrate.rs`.

- Reader: pages are fetched, cached and downloaded for the **chapter's** manga (`chapter.manga_id` → its Source and url), not the page's; next/previous follow the page's (gathered) list; finishing a chapter writes that chapter only.
- Library Update: targets = Library manga that aren't 6969, plus every Source with updates on of a merged manga in the Library, each manga once; a Source's own `status` decides "finished"; new-chapter counts and failures are reported under the merged manga (`update_failure` rows stay per Source; the list shows them under the merged title, naming the Source); 6969 is never a missing Extension (`needed`, `unchecked_missing_extension`, install offers).
- Downloads: per chapter with the chapter's own Source and manga title for the folder; "delete downloads" for a merged manga covers every Source.
- History / Home / Stats / Failing to update open and name the merged manga.
- Migrate a Source of a merged manga: the reference moves to the new manga (same priority, info, updates); the new manga is put in the Library only if the old one was.
- [ ] **Step 1: failing tests**: `update_targets_cover_a_merged_mangas_sources_once`, `a_merged_manga_is_never_a_missing_extension`, `migrating_a_source_moves_its_place_in_the_merge` (core), `the_reader_takes_the_source_from_the_chapter` (the function that picks source/url for a chapter).
- [ ] **Steps 2–5**; commit "Merged manga: reading, updates and downloads".

### Task 6: Seeing it work, and the docs

- Autopilot: `merge pick <n>` / `merge yes`, `merge panel|up <n>|down <n>|info <n>|remove <n>|mode <0-3>|unmerge|log`.
- Virtual display, small engine, two real Sources (MangaDex + one more from the Keiyoushi repo): merge from a manga's page; the merged page; reorder; mode change; read a chapter from each Source; Library shows one entry; Library Update; remove a Source; unmerge; both themes. Screenshots looked at.
- `GLOSSARY.md` (Merged manga, Info Source), `README.md` (feature line; "Backups and Sync of merges come next"), `docs/PROGRESS.md`.
- [ ] `cargo test --workspace` → all pass. Commit "Merged manga: docs".
