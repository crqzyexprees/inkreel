# Library search and hidden categories: Implementation Plan

**Goal:** Search the Library by words, phrases, exclusions and fields, and hide categories.
**Spec:** `docs/superpowers/specs/2026-12-22-library-search-hidden-categories-design.md`
**Execution:** native, in this session, one fresh review at the end.

## Global Constraints
- All text through `ui::text()`; colours and radii from `ui::look()`. Test windows only in the virtual display.
- Profiles from 1.3 must open, also when two connections open the same one at once.
- `view` runs often: nothing may lowercase every description on each call.

## Review Focus
1. Titles with `:` `-` `,` `"` or a colon after a real field name, pasted or half typed.
2. `-tag: romance` (space after the colon) must not turn into *requiring* romance.
3. The open tab is a category that gets hidden, or was hidden since the last run.
4. A manga in both a hidden and a shown category; one in none.
5. A category deleted while hidden: its manga come back to All.

### Task 1: Core
`crates/tachibk/src/lib.rs`, `crates/core/src/{schema,library,backup}.rs`
- `BackupCategory.hidden: bool` (tag 900); `Category.hidden: bool`; `ProfileStore::set_category_hidden(&self, id: i64, hidden: bool) -> Result<()>`.
- [x] Tests: a database with the old `category` table opens (twice) and keeps its rows; hide, reload, show; Backup out and in; an existing category keeps its own setting on Restore.
- [x] Implement; commit.

### Task 2: Search
`app/src/library_search.rs` (new), `app/src/app.rs`, `app/src/screens/library.rs`
- `Query::parse(&str) -> Query`; `SearchText::new(&LibraryEntry) -> SearchText` (lowercased once, kept in `Session` until the Library reloads); `Query::matches(&self, &SearchText, source_name: &str) -> bool`; `Query::in_title(&self, &SearchText) -> bool`.
- [x] Tests: each row of the spec's table; Review Focus 1 and 2; title matches first.
- [x] Implement, with the "?" list; commit.

### Task 3: Hiding
`app/src/screens/{library,settings,manga}.rs`, `app/src/app.rs`, `app/src/autopilot.rs`
- `library::State.show_hidden: bool`; `State::settle(&mut self, &[Category])` drops a tab that's gone or hidden.
- [x] Tests: Review Focus 3–5 on the visible list.
- [x] Implement; autopilot `library-search`, `library-hidden on|off`, `category hide|show <name>`; commit.

### Task 4: Check and finish
- [x] Virtual display, both themes: every search in the table, hide, reveal, restart, Backup into a second Profile.
- [ ] README, GLOSSARY, PROGRESS. Fresh review; fixes; full tests and lint; commit.
