# Local Library covers + Inkreel logo Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Pick-able folder covers with a plain default, per-file covers in a List/Grid folder page, and the new emblem as the app logo everywhere.

**Architecture:** A new `local_series_cover` table in `profile.db` (series → fingerprint) with three `ProfileStore` methods in `crates/core/src/local.rs`; `app/src/screens/local.rs` renders the placeholder / chosen cover and the List/Grid page; icon PNGs are generated once from the source image into `assets/` and wired into `main.rs`, the top bar and `assemble.sh`.

**Tech Stack:** Rust, rusqlite, iced 0.14, ImageMagick (`magick`) for one-off icon generation.

**Spec:** `docs/superpowers/specs/2026-12-04-local-covers-and-logo-design.md`

## Global Constraints
- Inkreel never edits, moves or deletes the user's files.
- Cover choice is keyed by content fingerprint (`LocalItem::fingerprint`), never by path or id.
- View mode setting key: `local_view` with values `list` / `grid`; default `list`.
- Test windows only in the nested `kwin_wayland --virtual` display (docs/PROGRESS.md recipe).

## Review Focus
- Chosen cover file is removed or missing → folder falls back to the placeholder, no crash, no stale image.
- Chosen file is renamed/moved (same fingerprint, new id) → cover kept.
- Two items with the same fingerprint (duplicate copies) in one series → cover still resolves (first match).
- Setting a cover then "Reset to default cover" → placeholder again, row deleted.
- Removing the whole root → leftover cover row is harmless (resolves to nothing).

Home's "On your computer" row shows individual files (`home.rs::local_card`), not folders, so it needs no change (spec line corrected).

---

### Task 1: Store the folder cover

**Files:** Modify `crates/core/src/schema.rs` (after `local_hidden`), `crates/core/src/local.rs` (impl + tests)

**Interfaces — Produces:**
- `ProfileStore::local_series_covers(&self) -> Result<HashMap<String, String>>` (series → fingerprint)
- `ProfileStore::set_local_series_cover(&self, series: &str, fingerprint: Option<&str>) -> Result<()>` (`None` deletes)
- free fn `local::series_cover<'a>(items: &[&'a LocalItem], fp: Option<&str>) -> Option<&'a LocalItem>` — first item with that fingerprint that is not `missing`.

- [ ] Test `series_cover_kept_by_content`: add a root with two files, set cover to the 2nd's fingerprint, rename that file on disk + `sync_local_root` → `series_cover` over the reloaded items returns the renamed item; `set_local_series_cover(series, None)` → map has no entry; marking it missing (delete file + sync) → `series_cover` returns `None`.
- [ ] Run `cargo test -p inkreel-core series_cover` → fails (no fn).
- [ ] Table `local_series_cover(series TEXT PRIMARY KEY, fingerprint TEXT NOT NULL)`; implement the three items.
- [ ] Test passes; commit.

### Task 2: Folder page List/Grid + cover controls

**Files:** Modify `app/src/screens/local.rs`

**Interfaces — Consumes:** Task 1. **Produces:** `Msg::SetCover(String /*series*/, Option<String> /*fingerprint*/)`, `Msg::View(View)`, `enum View { List, Grid }`, `State { covers: HashMap<String,String>, view: View }` loaded in `State::reload`.

- [ ] `series_grid` and the folder header use `series_cover(...)`; if `None`, a `folder_placeholder(name)` (SURFACE_HI rounded box with a folder tab shape and the name centred) instead of `cover_view`.
- [ ] Folder page: List/Grid chips in the header (saved via `set_setting("local_view", ..)`), "Reset to default cover" when a cover is set. List row = 60×90 cover + existing info + "Use as folder cover" (hidden for the current cover, shows "Folder cover" label instead) + Remove. Grid = `grid(...).fluid(150)` cards: cover (with progress bar like Home), title, status line, small "Use as cover" ghost button; click cover = Read. Every cover wrapped in a keyed `sensor` → `WantCover(CoverKey::Local(id))`.
- [ ] `cargo build -p inkreel`, clippy clean; screenshot both views + a chosen cover in the virtual display with a fixture folder of 3 PDFs/CBZs; commit.

### Task 3: Logo

**Files:** Create `assets/inkreel-logo.png` (source), `assets/icons/inkreel-{16,24,32,48,64,128,256,512}.png`, `assets/make-icons.sh`; replace `assets/inkreel-256.png`; delete `assets/inkreel.svg`; modify `app/src/main.rs:47`, `app/src/app.rs` (top-bar `mark`), `packaging/appimage/assemble.sh:108-112`.

- [ ] `make-icons.sh`: trim to content + ~4% margin on the cream background, square, rounded corners (radius ≈ 18%), resize to each size with `magick`.
- [ ] Window icon stays `inkreel-256.png` (now the emblem). Top-bar `mark` = `image(Handle::from_bytes(include_bytes!("../../assets/icons/inkreel-64.png")))` at 30×30 instead of the gradient box.
- [ ] `assemble.sh`: install every size to `hicolor/<n>x<n>/apps/$app_id.png`, drop the scalable SVG line; `.DirIcon` unchanged.
- [ ] Build, screenshot the top bar in the virtual display; `bash -n assemble.sh`; commit. Update docs/PROGRESS.md.
