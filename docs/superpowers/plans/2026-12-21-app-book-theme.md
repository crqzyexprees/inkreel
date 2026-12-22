# App Book Theme Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Theme setting (Dark / Book) that restyles the whole iced app live, with Book = paper, ink, Literata, flat surfaces and a bookmark-red accent.

**Architecture:** `ui.rs` holds the current theme (an atomic) and a `Look` per theme (colours, radii, fonts); every former colour constant and font constant is read through `ui::look()`, text goes through `ui::text()`, and `App::theme()` builds iced's `Theme` from the current look. A new `appearance.rs` loads and saves the choice (per Profile, plus an app-wide value for the Profile picker that hidden Profiles never touch).

**Tech Stack:** Rust, iced 0.14, rusqlite via `inkreel-core` (`ProfileStore::setting`, `Profiles::app_setting`), the dev autopilot, kwin_wayland --virtual for screenshots.

**Spec:** `docs/superpowers/specs/2026-12-21-app-book-theme-design.md`

## Global Constraints

- Dark must look exactly as today: its `Look` holds today's values (BG `#0e0f13`, SURFACE `#16181e`, SURFACE_HI `#20222a`, BORDER `#2a2d36`, TEXT `#e7e8ee`, TEXT_DIM `#9599a8`, ACCENT `#ff5d7a`, ACCENT_SOFT accent at 16 %, SUCCESS/WARNING/DANGER today's, radius 10, cards 14, reader background `#0e0e12`, fonts = system default).
- Book values (spec table): background `#f3e9d2`, surface `#f8f1e1`, surface_hi `#eadcbf`, border `#d8c9a8`, text `#2f2418`, text_dim `#6b5a46`, accent `#9b3426`, accent_soft accent at 12 %, success `#3f6b3a`, warning `#8a500f`, danger `#a32a20`, top bar `#e8dbbd`, radius 4, cards 6, reader background = paper, shadows `rgba(60,40,20,.18)`; text on accent fills stays white.
- Text and text_dim keep ≥ 4.5:1 contrast on background, surface, surface_hi and the top bar, in both themes.
- Fonts: Literata 3.103 Regular/SemiBold/Bold from `googlefonts/literata` `fonts/ttf`, in `assets/fonts/` with `OFL.txt`; no new crate dependencies.
- Setting keys: per Profile `app_theme`, app-wide `last_theme`; values `"dark"`/`"book"`, anything else = Dark.
- A hidden Profile never writes `last_theme`; leaving a hidden Profile re-applies `last_theme`.
- No restart to switch. Covers and page images are never tinted.
- Every app run for testing happens in the invisible virtual display (`env -u WAYLAND_DISPLAY -u DISPLAY dbus-run-session --config-file=dev/test-session-bus.conf -- kwin_wayland --virtual --xwayland …`); check `journalctl --user` and `coredumpctl list --since` after runs; move any `hs_err_pid*.log` out of the repo.
- Clippy stays at today's 15 warnings; no rustfmt.

## Review Focus

- Default-styled widgets (pick-list menus, scrollbars, tooltips, checkboxes, progress bars) follow the chosen theme, not stay dark: they take their colours from `App::theme()`.
- Non-Latin titles (Japanese, Korean, Chinese) render in Book through font fallback, never as boxes.
- Fixed-width labels still fit in Literata, which is wider than the system sans: the 96 px top-bar tabs ("Extensions", "Downloads"), chips, fixed-width buttons.
- Text on coloured fills (badges, primary and danger buttons, selected chips, the toast) stays readable in Book.
- Switching theme with a Profile kept open underneath the picker ("Back") or from inside Settings restyles every screen at once, including the one returned to.

---

### Task 1: Theme core and colours through `ui::look()`

**Files:**
- Modify: `app/src/ui.rs` (theme kind, `Look`, current theme, styles read the look; remove the colour `pub const`s)
- Modify: every file using `ui::BG|SURFACE|SURFACE_HI|BORDER|TEXT|TEXT_DIM|ACCENT|ACCENT_SOFT|SUCCESS|WARNING|DANGER|RADIUS` (app.rs, screens/*.rs, novel.rs …)
- Test: `app/src/ui.rs` (`#[cfg(test)] mod tests`)

**Interfaces:**
- Produces:
  - `pub enum ThemeKind { Dark, Book }` (Copy, Eq, Debug, Default = Dark) with `pub const ALL: [ThemeKind; 2]`, `pub fn key(self) -> &'static str` (`"dark"`/`"book"`), `pub fn from_key(s: &str) -> ThemeKind` (unknown → Dark), `pub fn label(self) -> &'static str` (`"Dark"`/`"Book"`).
  - `pub fn set_theme(kind: ThemeKind)`, `pub fn theme_kind() -> ThemeKind` (process-wide `AtomicU8`).
  - `pub struct Look { pub bg, surface, surface_hi, border, text, text_dim, accent, accent_soft, success, warning, danger, bar, reader_bg, shadow: Color, pub radius: f32, pub card_radius: f32 }` and `pub fn look() -> &'static Look` (consts `DARK`, `BOOK`).
  - `pub fn theme() -> Theme` builds the iced custom theme from `look()` (name "Inkreel" / "Inkreel Book").

- [ ] **Step 0: Capture Dark baseline screenshots (before any code change)**

Build `cargo build -p inkreel -p inkreel-novel`; make the test EPUB (`dev/make-test-epub.py`), one with a Japanese file name (`縦書きテスト.epub`, same content) and a 4-page test CBZ (PIL-drawn pages) in a scratch folder. Autopilot script (fresh data dir, 1800×1125 virtual display): `shot` the picker; `create Reader`; Library; `nav local` + `local-add` the folder, `wait 3`, shot; open the CBZ series (`local-series`) and shot its page; `local-read` the CBZ, shot the reader, `escape`; `nav settings`, shot; `nav history`, shot; `nav stats`, shot; `quit`. Keep the PNGs as `baseline-*.png`.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn theme_keys_round_trip_and_unknown_is_dark() {
    for k in ThemeKind::ALL { assert_eq!(ThemeKind::from_key(k.key()), k); }
    assert_eq!(ThemeKind::from_key("neon"), ThemeKind::Dark);
    assert_eq!(ThemeKind::from_key(""), ThemeKind::Dark);
}

#[test]
fn dark_is_todays_look() {
    assert_eq!(DARK.bg, Color::from_rgb(0.055, 0.059, 0.075));
    assert_eq!(DARK.text_dim, Color::from_rgb(0.584, 0.600, 0.659));
    assert_eq!(DARK.accent, Color::from_rgb(1.0, 0.365, 0.478));
    assert_eq!((DARK.radius, DARK.card_radius), (10.0, 14.0));
}

#[test]
fn text_is_readable_in_every_theme() {
    // WCAG contrast ≥ 4.5 for text and text_dim on bg, surface, surface_hi and bar; white on accent and danger.
    for look in [&DARK, &BOOK] { /* contrast(fg, bg) helper in the test module */ }
}

#[test]
fn iced_theme_follows_the_look() {
    for k in ThemeKind::ALL {
        set_theme(k);
        assert_eq!(theme().palette().background, look().bg);
        assert_eq!(theme().palette().text, look().text);
    }
    set_theme(ThemeKind::Dark);
}
```

- [ ] **Step 2: Run them to verify they fail**

Run: `cargo test -p inkreel ui::tests`
Expected: compile errors (`ThemeKind`, `DARK`, `look` not found).

- [ ] **Step 3: Implement the core in `app/src/ui.rs` and move every use of the removed constants to `ui::look().<role>`**

Widget style functions read `look()` instead of constants (radius from `look().radius`, `surface()` from `look().card_radius`). Hard-coded chrome colours outside ui.rs that are not overlays on images move to the look (the manga reader's background `reader.rs` `from_rgb8(14,14,18)` → `look().reader_bg`); overlays drawn over images (reader pills/rails, home hero text, cover badges) stay as they are.

- [ ] **Step 4: Run tests, then the Dark screenshot comparison**

Run: `cargo test -p inkreel ui::tests` → PASS. Re-run the Step 0 script; compare each PNG with its baseline (PIL `ImageChops.difference(...).getbbox()`).
Expected: every pair identical (`getbbox()` is `None`); any difference is examined and explained in a ledger line.

- [ ] **Step 5: Commit**

```bash
git commit -m "UI: themes core; colours through ui::look() (Dark unchanged)" -- app/src
```

### Task 2: Fonts follow the theme (Literata for Book)

**Files:**
- Create: `assets/fonts/Literata-Regular.ttf`, `assets/fonts/Literata-SemiBold.ttf`, `assets/fonts/Literata-Bold.ttf`, `assets/fonts/OFL.txt`
- Modify: `app/src/ui.rs` (font fields on `Look`, `text()`), `app/src/main.rs` (load fonts), every file calling `text(` / `ui::BOLD` / `ui::SEMIBOLD` / `iced::Font::DEFAULT`, and every `text_input`/`pick_list`/`checkbox`/`toggler`
- Modify: `packaging/appimage/THIRD-PARTY-NOTICES.md` (Literata, OFL 1.1, source URL, version 3.103)
- Test: `app/src/ui.rs`

**Interfaces:**
- Consumes: `look()`, `set_theme`, `ThemeKind` (Task 1).
- Produces: `Look { pub font: Font, pub semibold: Font, pub bold: Font, .. }` (Dark: `Font::DEFAULT` and today's SEMIBOLD/BOLD; Book: `Family::Name("Literata")` at Normal/Semibold/Bold); `pub fn text<'a>(s: impl text::IntoFragment<'a>) -> Text<'a>` = iced `text(s).font(look().font)`.

- [ ] **Step 1: Write the failing test**

```rust
#[test]
fn book_uses_literata_and_dark_the_system_font() {
    assert_eq!(DARK.font, iced::Font::DEFAULT);
    assert_eq!(BOOK.font.family, iced::font::Family::Name("Literata"));
    assert_eq!(BOOK.bold.weight, iced::font::Weight::Bold);
    assert_eq!(BOOK.semibold.weight, iced::font::Weight::Semibold);
}
```

- [ ] **Step 2: Run it to verify it fails**

Run: `cargo test -p inkreel ui::tests::book_uses_literata`
Expected: compile error (no field `font`).

- [ ] **Step 3: Implement**

Copy the three TTFs and `OFL.txt` (sha256 Regular `0390890d…d208`, SemiBold `ee8f9413…6d6d`, Bold `b6af95b3…061f`) into `assets/fonts/`; load each with `.font(include_bytes!(…))` on the `iced::application` builder in `main.rs`. Calls of iced's `text(` outside `ui.rs` become `ui::text(`; `ui::BOLD`/`ui::SEMIBOLD`/`iced::Font::DEFAULT` become `ui::look().bold/.semibold/.font`; text fields, pick-lists, checkboxes and togglers get `.font(ui::look().font)`. Remove now-unused `text` imports.

- [ ] **Step 4: Run tests and the Dark comparison again**

Run: `cargo test -p inkreel ui::tests` → PASS; Step 0 script vs baselines → identical.

- [ ] **Step 5: Commit**

```bash
git add assets/fonts packaging/appimage/THIRD-PARTY-NOTICES.md
git commit -m "UI: fonts follow the theme; Literata bundled for Book" -- assets/fonts app/src packaging/appimage/THIRD-PARTY-NOTICES.md
```

### Task 3: The Theme setting (per Profile, picker, hidden Profiles)

**Files:**
- Create: `app/src/appearance.rs`
- Modify: `app/src/main.rs` (`mod appearance`), `app/src/app.rs` (`Message::SetTheme`, `App::new`, `open_profile`, `SwitchProfile` hidden path), `app/src/screens/settings.rs` (Appearance card), `app/src/autopilot.rs` (`theme` command)
- Test: `app/src/appearance.rs`

**Interfaces:**
- Consumes: `ThemeKind`, `set_theme` (Task 1).
- Produces: `pub const THEME_KEY: &str = "app_theme"`, `pub const LAST_THEME_KEY: &str = "last_theme"`, `pub fn profile_theme(store: &ProfileStore) -> ThemeKind`, `pub fn save_profile_theme(store: &ProfileStore, kind: ThemeKind) -> inkreel_core::Result<()>`, `pub fn picker_theme(profiles: &Profiles) -> ThemeKind`, `pub fn remember_for_picker(profiles: &Profiles, profile: &Profile, kind: ThemeKind)` (does nothing for a hidden Profile); `Message::SetTheme(ThemeKind)`; autopilot `theme dark|book`.

- [ ] **Step 1: Write the failing tests** (temp data dir, `Profiles::open`, two Profiles, one hidden via `set_hidden`)

```rust
#[test]
fn each_profile_keeps_its_theme() {
    save_profile_theme(&a_store, ThemeKind::Book).unwrap();
    assert_eq!(profile_theme(&a_store), ThemeKind::Book);
    assert_eq!(profile_theme(&b_store), ThemeKind::Dark);
}

#[test]
fn unreadable_theme_is_dark() {
    a_store.set_setting(THEME_KEY, "neon").unwrap();
    assert_eq!(profile_theme(&a_store), ThemeKind::Dark);
}

#[test]
fn picker_uses_the_last_visible_profiles_theme() {
    assert_eq!(picker_theme(&profiles), ThemeKind::Dark);
    remember_for_picker(&profiles, &visible, ThemeKind::Book);
    assert_eq!(picker_theme(&profiles), ThemeKind::Book);
}

#[test]
fn hidden_profile_never_reaches_the_picker() {
    remember_for_picker(&profiles, &visible, ThemeKind::Dark);
    remember_for_picker(&profiles, &hidden, ThemeKind::Book);
    assert_eq!(picker_theme(&profiles), ThemeKind::Dark);
}
```

- [ ] **Step 2: Run them to verify they fail**

Run: `cargo test -p inkreel appearance`
Expected: compile errors (module/functions missing).

- [ ] **Step 3: Implement `appearance.rs` and wire it**

`App::new` → `set_theme(picker_theme)`. `open_profile` → `set_theme(profile_theme(&store))` and `remember_for_picker`. `Message::SetTheme(k)` → save for the open Profile, `set_theme`, `remember_for_picker`. `SwitchProfile`'s hidden branch → `set_theme(picker_theme(&self.profiles))`. Settings: a first card "Appearance" with a "Theme" row of two `ui::chip(selected)` buttons labelled by `ThemeKind::label`, sending `Message::SetTheme`. Autopilot `theme <key>` → `Message::SetTheme(ThemeKind::from_key)`.

- [ ] **Step 4: Run the tests, then an app check**

Run: `cargo test -p inkreel appearance` → PASS. Autopilot (virtual display): `create A` → `nav settings` → shot (Appearance card, Dark selected) → `theme book` → shot (Book) → `quit`; second launch with the same data dir → `shot` picker (Book, from `last_theme`). Third script: open a hidden Profile, `theme book`, `switch` → shot picker; expected Dark (the visible Profile's), and still Dark after a relaunch.
Expected: screenshots as described; `last_theme` in the app settings never `"book"` after the hidden run.

- [ ] **Step 5: Commit**

```bash
git commit -m "Settings: Theme (Dark / Book), per Profile; hidden Profiles never reach the picker" -- app/src
```

### Task 4: Book details and every screen checked

**Files:**
- Modify: `app/src/app.rs` (top bar `look().bar` with a hairline; Book tab marker = 3 px accent underline instead of the pill; toast/modal shadows from `look().shadow`), `app/src/screens/library.rs` (Book cover border `look().border`, 1 px; shadow colour from the look), other screens as screenshots show
- Modify: `docs/PROGRESS.md` (Theme bullet; autopilot `theme`), `GLOSSARY.md` if it lists Settings terms
- Test: screenshots

**Interfaces:**
- Consumes: everything above.

- [ ] **Step 1: Book screenshots before the details (RED)**

The Step 0 script with `theme book` right after `create`, plus Extensions after `accept-repo` + MangaDex install, Browse MangaDex with `filters` open, and the Local tab showing `縦書きテスト`.
Expected (RED): the tab highlight is still the pink-style pill (accent fill), covers have no edge, the top bar is the page colour.

- [ ] **Step 2: Implement the details** (bar, underline marker, cover edge, shadows, reader paper), and fix every spot the screenshots show (light text on a light fill, a dark panel, clipped labels).

- [ ] **Step 3: Book screenshots again (GREEN)**

Expected: paper everywhere, ribbon underline under the active tab, covers in full colour with an edge, Japanese title rendered (no boxes), every tab label unclipped, badges and primary buttons readable, pick-list and scrollbars paper-coloured. Then the Dark comparison against the Step 0 baselines → identical.

- [ ] **Step 4: Full suite and lint**

Run: `cargo test --workspace` → all pass; `cargo clippy --workspace` → 5 + 10 warnings.

- [ ] **Step 5: Commit**

```bash
git commit -m "Book theme: cover board top bar, ribbon tab marker, cover edges, paper reader" -- app/src docs/PROGRESS.md
```
