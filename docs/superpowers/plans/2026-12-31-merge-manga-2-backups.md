# Merged manga, part 2: Backups — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A merged manga goes into a Backup and comes out of one as Komikku's do, both ways.

**Architecture:** `tachibk::BackupManga` gains field 600 (`merged_manga_references`). `backup::create` writes every merged manga with all rows of `merged` for it, and every Source of one as a manga. `backup::restore` adds references after all manga are in, making a bare manga for a Source that isn't here.

**Tech Stack:** Rust; prost (`crates/tachibk`); rusqlite (`crates/core`).

**Spec:** `docs/superpowers/specs/2026-12-31-merge-manga-design.md` ("Backups (Komikku's format)", "Facts checked").

## Global Constraints

- `BackupMergedMangaReference`: 1 `isInfoManga` bool, 2 `getChapterUpdates` bool, 3 `chapterSortMode` int, 4 `chapterPriority` int, 5 `downloadChapters` bool, 6 `mergeUrl` string, 7 `mangaUrl` string, 8 `mangaSourceId` long. **All required**: each is on the wire even when false or 0 (Komikku refuses a reference with one missing).
- Create: a merged manga is written whether in the Library or not; so is each of its Sources. Its reference to itself (Source 6969, priority −1) is written.
- Restore only adds. A reference already here (same merged manga, Source id and address) keeps its settings. A Source that isn't here becomes a bare manga: out of the Library, the merged manga's title.
- A Backup made here must not make Komikku drop a merge it had.
- Tests first; `cargo test --workspace` green; no warnings.

## Review Focus

1. A Backup whose merged manga has no reference to itself (hand-made or cut): restored with every copy shown (mode 0), not broken.
2. A reference whose merged address matches no manga in the file: skipped, nothing made.
3. Restoring over a merge made here from the same manga: Sources union, settings here kept, mode here kept.
4. A Source row gone here (`manga_id` NULL) at create: the reference is still written; nothing crashes.
5. A Komikku Backup with the Source's manga out of its Library and absent from the file (seen on the real phone): the bare manga appears, hidden, and Refresh fills it.

---

### Task 1: Field 600

**Files:** Modify `crates/tachibk/src/lib.rs`.

**Interfaces:** Produces `tachibk::BackupMergedMangaReference { is_info_manga: bool, get_chapter_updates: bool, chapter_sort_mode: i32, chapter_priority: i32, download_chapters: bool, merge_url: String, manga_url: String, manga_source_id: i64 }` and `BackupManga::merged_manga_references: Vec<_>` (tag 600).

- [ ] Test `merged_references_are_field_600_with_every_field_written`: a manga with one all-default reference encodes field 600 (`[0x82, 0x25]` after other fields; decode it back equal) and the reference's bytes contain all eight tags; a real Komikku-shaped one round-trips.
- [ ] Run: `cargo test -p tachibk merged_references` — Expected: fails to compile (no such type).
- [ ] Add the message (prost `required`) and the field.
- [ ] Run again — Expected: PASS.

### Task 2: Create and Restore

**Files:** Modify `crates/core/src/backup.rs`, `crates/core/src/merge.rs` (replace test `backups_leave_merged_manga_out_until_references_are_written`), docs (`docs/PROGRESS.md`).

**Interfaces:** Consumes Task 1. Produces `RestoreReport::merged_added: usize` (merged manga that gained at least one Source).

- [ ] Tests in `crates/core/src/merge.rs`:
  - `a_backup_carries_a_merged_manga_as_komikku_writes_it`: `two()` with B out of the Library, mode set to 2 → the file has manga with Sources `[1, 2, 6969]`; the 6969 one has 3 references: `(info, updates, mode, priority, downloads, merge_url, manga_url, source)` = A `(true,true,0,0,true,"/1/A","/1/A",1)`, B `(false,true,0,0,true,"/1/A","/2/B",2)`, itself `(false,false,2,-1,false,"/1/A","/1/A",6969)`; it has no chapters of its own.
  - `a_backup_restores_a_merged_manga_into_an_empty_profile`: create → restore into a second store → `merge_sources` titles `["A","B"]`, `duplicates` = MostChapters, `gathered().shown` names equal the first store's, Library is one entry; `merged_added == 1`. Restoring again: `merged_added == 0`, same Sources.
  - `a_reference_to_a_manga_not_in_the_file_gets_a_bare_one`: drop B's manga from the Backup → restored merged manga has Sources A and a second with `manga_id` set, title "A", `in_library == false`, 0 chapters.
  - `restoring_over_a_merge_made_here_keeps_its_settings`: here A+B with B's updates off and mode 3; the Backup has A+B+C with mode 0 → after restore: Sources A, B, C; B's updates still off; mode still 3.
  - `a_merged_manga_without_its_own_reference_or_with_a_stray_one_restores`: Backup's 6969 manga has only A's reference, plus one reference whose `merge_url` is "/nowhere" → Sources `["A"]`, mode `All`, no manga made for the stray.
- [ ] Run: `cargo test -p inkreel-core merge::tests::a_backup` — Expected: FAIL.
- [ ] `create`: drop `AND source != 6969`; also select manga that are merged (`source = 6969`) or a Source of one (`id IN (SELECT manga_id FROM merged)`); fill `merged_manga_references` from `merged` for 6969 rows, ordered by id.
- [ ] `restore`: after the manga loop, for each Backup manga with Source 6969 and each reference whose `merge_url` equals that manga's address: find or make the Source's manga, `INSERT OR IGNORE` the reference; then make the reference to itself if missing (mode 0).
- [ ] Run: `cargo test --workspace` — Expected: all pass, no warnings.
- [ ] `docs/PROGRESS.md`: part 2 done. Commit.
