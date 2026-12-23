# Edit Manga Info Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [x]`) syntax for tracking.

**Goal:** Correct a manga's title, author, artist, status, tags, description and cover without touching what the Source says, and carry those edits through Migrate and Backups.

**Architecture:** A `manga_edit` table (NULL = not edited) is laid over `manga` wherever the core reads titles and details; `LibraryEntry` also carries the originals that lookups need. The app gets one new screen file for the form, and covers prefer the custom picture.

**Tech Stack:** Rust 2024, iced 0.14, rusqlite, prost. No new dependencies.

**Spec:** `docs/superpowers/specs/2026-12-22-edit-manga-info-design.md`

## Global Constraints
- Backup fields: 602 status (int32, 0 = none), 603 thumbnail URL, 800 title, 801 artist, 802 author, 804 description, 805 genre (repeated). Fields 1–9 keep the Source's values.
- Blank, or equal to the Source's value = not an edit.
- Runner lookups, Download targets, `ComicInfo.xml` and Migrate's first search use `source_title`. `update::checked` and `watch.rs` use the Source's status.
- App runs only in the virtual display (recipe in `docs/PROGRESS.md`).

## Review Focus
1. The Source renames the manga while the form is open; saving with the title untouched must not freeze the old name. (Task 3 `untouched_fields_are_never_edits`)
2. A failing or dead web cover from a phone Backup: the Source's cover shows, not a blank. (Task 2 `custom_cover_falls_back_to_the_source`)
3. Restoring the same Backup twice, or over a local edit: the local edit stays. (Task 1 `restore_adds_only_missing_edits`)
4. An edited status of Completed: chapters are still checked and a failure still shows. (Task 1 `edited_status_doesnt_stop_updates`)
5. A picture that isn't a picture: an error in the form, nothing saved. (Task 2 `not_a_picture_is_an_error`)

### Task 1: Core and Backup
**Files:** create `crates/core/src/edit.rs`; modify `schema.rs`, `library.rs`, `watch.rs`, `migrate.rs`, `backup.rs`, `lib.rs`; `crates/tachibk/src/lib.rs`.
**Produces:**
- `pub enum CustomCover { File, Url(String) }`; `pub struct MangaEdit { title, author, artist, description: Option<String>, genre: Option<Vec<String>>, status: Option<i32>, cover: Option<CustomCover> }` with `is_empty()`
- `ProfileStore::{source_details(id) -> Result<Option<MangaDetails>>, manga_edit(id) -> Result<MangaEdit>, set_manga_edit(id, &MangaEdit) -> Result<()>, custom_cover_path(id) -> PathBuf, save_custom_cover(id, &[u8]) -> Result<()>}`
- `LibraryEntry` gains `artist: Option<String>`, `source_title: String`, `source_status: i32`, `custom_cover: Option<CustomCover>`; `title`, `author`, `description`, `genre`, `status` are the edited values
- [x] Tests in `edit.rs`: edits lay over and survive `upsert_manga`; blank/equal normalise away and delete the row; Library, History, Reading Time and failures use the edited title and sort by it; `edited_status_doesnt_stop_updates`; removing a cover deletes its file. In `backup.rs`: edits round-trip in Komikku's fields while 1–9 stay the Source's; a picture file isn't written; `restore_adds_only_missing_edits`. In `migrate.rs`: Migrate moves edits and picture, Copy keeps both, the new manga's own edits win.
- [x] Run, see them fail; implement; run, see them pass; commit.

### Task 2: Covers and lookups
**Files:** modify `app/src/covers.rs`, `app.rs`, `update.rs`, `downloads.rs`, `screens/{manga,reader,migrate,library}.rs`.
**Produces:** `CoverRequest.custom: Option<(PathBuf, Option<String>)>`; `covers::custom_picture(CustomSource) -> Result<Vec<u8>, String>` (`CustomSource::{File(PathBuf), Url(String)}`), a shrunk JPEG.
- [x] Tests: `custom_cover_falls_back_to_the_source`, `not_a_picture_is_an_error`, Library search finds both titles, `checked` follows the Source's status.
- [x] Fail, implement, pass, commit.

### Task 3: The form
**Files:** create `app/src/screens/edit_info.rs`; modify `screens/{mod,manga}.rs`, `app.rs` (message, Back), `ui.rs` (multi-line box style), `autopilot.rs`.
**Produces:** `edit_info::State::{new(source: MangaDetails, edit: MangaEdit), changed() -> bool, to_edit() -> MangaEdit}`, `edit_info::Msg`, `edit_info::view`; `manga::Msg::EditInfo`; autopilot `edit-info open|save|cancel|discard|reset-all|<field>=<value>`.
- [x] Tests: `untouched_fields_are_never_edits`, ↺ and Reset all, adding tags by comma without duplicates, `changed`.
- [x] Fail, implement, pass, commit.

### Task 4: See it work, document, review
- [x] Virtual display, both themes: edit every field + a picture, save, Library/History show it, restart, reset. Backup out and into a second Profile.
- [x] README feature line, GLOSSARY entry, PROGRESS.
- [x] Fresh-eyes review of the branch; fix; tests; commit.
