# Novel Reader "Book" Look Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a fourth choice, **Book**, to the novel reader's Theme row, and a new "Page turn" setting.
- **Book** gives paper with a faint grain, ink-brown justified text, two facing pages with a spine on a wide window, page edges, a running head and page numbers, all on a dark "desk".
- **Page turn** (Slide / Instant) applies to every theme.

**Architecture:**
- The saved settings type in `inkreel-core` gains `Theme::Book` and `page_turn`. The reader helper and the page exchange these as typed JSON, so the reader can't send `book` until core knows it.
- Everything visible is in the reader page (`crates/novel-reader/web/`): colours in `THEMES` and `bookCSS`, a `#book` wrapper around `foliate-view` sized and centred on the desk, and a spine overlay.
- The running head and page numbers go in foliate's per-column marginals, `renderer.heads` and `renderer.feet`.
- Slide uses foliate's `animated` attribute.

**Tech Stack:** Rust (serde, tao/wry) for settings and the test-only resize, plain JS/CSS in the WebKitGTK reader page, and vendored foliate-js (unchanged).

**Spec:** `docs/superpowers/specs/2026-12-21-novel-book-theme-design.md`

## Global Constraints

- **Book colours:** Theme value `book`, button label "Book". Paper about `#f3e9d2`, ink about `#2f2418`, links a muted brown, desk about `#2a2520`. The exact shades and shadow strengths are tuned on screenshots: "a book, not a gradient demo".
- **Grain:** CSS only, an inline SVG noise data URI. The page's CSP already allows `data:` for images and styles.
- **Text in Book:** paragraphs `text-align: justify` with `hyphens: auto`, using the book's language, and never for vertical text. The Font row keeps working as it does today: "Default" forces serif. With "The book's", Book adds only a low-priority `serif` default, so the book's own fonts win.
- **Two pages:** two facing pages appear when foliate's existing rule gives two columns: a landscape area wider than the margin preset's inline size. A spine shadow runs down the middle, with stacked-paper edges at the outer sides. One page gets an edge on the right.
- **Running head:** the chapter title, small and centred, in each page's top margin.
- **Page numbers:** in each page's outer bottom corner.
  - **No page list:** "n / total", counting the chapter's pages, two per screen in a spread.
  - **With a page list** (plan refinement of the spec): the printed label for where the screen starts goes on the first page, and the facing page shows none. Foliate gives one printed label per screen, not per column.
- **Page turn:** setting `page_turn` with values `slide` and `instant`, shown as a "Page turn" row in Text and layout. It applies to every theme in Pages layout. The default is Slide.
  - **Anti-goal:** turning pages must not feel slower than today.
- **Desk:** in Book, the top and bottom bars and the area around the book use the desk colour, with paper-coloured controls.
- **Scroll layout** in Book: paper and grain only. There is no desk margin, spine, edge or page number.
- **Never broken:** vertical text and ruby render as the publisher set them, and switching theme or resizing keeps the reading position.
- **No new dependencies;** `foliate-js` stays unmodified.
- **Testing:** test runs only in the invisible virtual display (recipe in `docs/PROGRESS.md`: `env -u WAYLAND_DISPLAY -u DISPLAY dbus-run-session --config-file=dev/test-session-bus.conf -- kwin_wayland --virtual --xwayland …`), with `INKREEL_NOVEL_DEV=1` and `INKREEL_AUTOPILOT=<script>`. Never use the real screens. After each run, check the user journal for kwallet, ksecret, portal or coredump lines.

## Review Focus

1. **Quick page turns with Slide on**, from key repeat or fast tapping. Expected: as many pages turn as with Instant for the same presses, so the 300 ms slide lock doesn't eat presses. Test in Task 4: the same burst in Slide and in Instant advances the same number of screens.
2. **Resizing the window across the one-page/two-page width.** Expected: the spread and spine appear or disappear, page numbers recount, and the reading position is kept. Test in Task 3: the test-only `size:` action widens the reader to 1600×1000 and narrows it back to 860×1000, checking `columns`, `spread` and the chapter in `cfi`.
3. **Switching from Book back to another theme.** Expected: the desk, spine, edges, running head and page numbers disappear, the full width is used again, and the grain is gone. Test in Task 3: switch to `light` last and check `spread=false`, `bookWidth` equal to the stage width, empty heads and `htmlBackground` without `data:`.
4. **A vertical-text chapter in Book.** Expected: not justified or hyphenated, and it renders vertically with ruby intact. Test in Task 2: the test EPUB's chapter 3 is `vertical-rl` with ruby, and its `bodyAlign` isn't `justify`. Task 3 adds a screenshot of it.
5. **Old saved settings without `page_turn`, or with a theme the app doesn't know.** Expected: old settings load with Slide; an unknown theme falls back to the defaults instead of breaking the reader. Tests in Task 1.

---

### Task 1: Settings know Book and Page turn

**Files:**
- Modify: `crates/core/src/novel.rs` (enums, `NovelSettings`, `Default`, tests)

**Interfaces:**
- Produces:
  - `Theme::Book`, serialized as `"book"`.
  - `#[serde(rename_all = "snake_case")] pub enum PageTurn { #[default] Slide, Instant }`, deriving the same traits as `Flow`.
  - The field `NovelSettings.page_turn: PageTurn`, serialized as `"page_turn": "slide" | "instant"`.

- [ ] **Step 1: Write the failing tests** in `novel.rs` `mod tests`:
  - `book_and_page_turn_round_trip`: build `NovelSettings { theme: Theme::Book, page_turn: PageTurn::Instant, ..Default::default() }`. Then `serde_json::to_value` contains `"theme": "book"` and `"page_turn": "instant"`, and `from_value` gives back an equal value.
  - `old_settings_still_load`: parsing `{"font_size":120,"theme":"sepia","margins":"wide","publisher_font":false,"flow":"paged"}` as `NovelSettings` is `Ok`, with `page_turn == PageTurn::Slide` and `theme == Theme::Sepia`.
  - `unknown_theme_falls_back_to_defaults`: on a store opened as in `position_follows_content_and_settings_round_trip`, `store.set_setting(SETTINGS_KEY, r#"{"theme":"neon"}"#)`, then `store.novel_settings() == NovelSettings::default()`.
- [ ] **Step 2: Run** `cargo test -p inkreel-core novel`. Expected: a compile failure, because `Theme::Book`, `PageTurn` and `page_turn` don't exist.
- [ ] **Step 3: Implement** as described under Interfaces. `Default` gains `page_turn: PageTurn::Slide`.
- [ ] **Step 4: Run** `cargo test --workspace --locked`. Expected: all pass. The reader helper compiles unchanged, because it passes `NovelSettings` through.
- [ ] **Step 5: Commit** `crates/core/src/novel.rs` with "Novel settings: Book theme and Page turn".

### Task 2: The Book paper look, plus a test EPUB and reader test info

**Files:**
- Create: `dev/make-test-epub.py`. It writes a small EPUB 3 with generated (not copyrighted) text.
- Modify: `crates/novel-reader/web/reader.html`: the Book button in the Theme row.
- Modify: `crates/novel-reader/web/reader.js`: `THEMES.book`, `bookCSS`, `applyChrome`, the `load` handler and `devAction` info.
- Modify: `crates/novel-reader/web/reader.css`: chrome in Book.

**Interfaces:**
- Consumes: Task 1's `"book"` theme value.
- Produces:
  - `THEMES.book = { bg, fg, link, ui, uiFg, line, desk }`. `applyChrome` also sets `--desk`, falling back to `t.ui`.
  - The `load` handler sets `html[data-ink-vertical]` when the computed `writing-mode` of `body` starts with `vertical`. It also sets `html.lang` from `view.book.metadata.language` when the document has none.
  - `devAction` info gains `bodyAlign` (the first `p`'s computed `text-align`), `hyphens` (its computed `hyphens` or `-webkit-hyphens`) and `htmlBackground` (the computed `background-image` of `html`).
- `dev/make-test-epub.py <out.epub> [--page-list]`, run with `python3 -I`:
  - EPUB 3 with `lang="en"` and title "Book Look Test".
  - Three chapters of about 30 generated paragraphs each. Chapter 2's title is 120 characters long.
  - Chapter 3 is vertical: `writing-mode: vertical-rl`, `xml:lang="ja"`, with Japanese filler text and one `<ruby>`.
  - `nav.xhtml` has the toc. With `--page-list` it also has a `page-list`, with `<span epub:type="pagebreak" id="pN" title="N"/>` every 6 paragraphs.
  - The app titles local files by file stem, so the files are named `book-look.epub` and `book-look-pages.epub`.

- [ ] **Step 1: Write the EPUB script and the failing end-to-end run.** Build `<S>/books/book-look.epub`, where `<S>` is a scratchpad folder. Then write the autopilot script `<S>/book2.txt`:
  ```
  create Reader
  nav local
  local-add <S>/books
  wait 3
  local-read book-look
  waitfor novel
  novel set:theme=book
  novel-shot <S>/shots/2-book.png
  novel toc-go:2
  novel panels-close
  novel-shot <S>/shots/2-vertical.png
  quit
  ```
  Run it in the virtual display and read the `novel reader:` log lines. Expected (RED): the info after `set:theme=book` shows `settings.theme` `"book"`, but `htmlBackground` is `none` and `bodyAlign` isn't `justify`.
- [ ] **Step 2: Implement the paper look.**
  - **`bookCSS` for Book:**
    - The "before" sheet adds `html { font-family: serif }`.
    - The "after" sheet:
      - the paper colour plus the grain on `html` (`background: <paper> url("data:image/svg+xml,…feTurbulence…")`);
      - the same text overrides Sepia and Dark use;
      - `html:not([data-ink-vertical]) p { text-align: justify !important; hyphens: auto !important; -webkit-hyphens: auto !important }`.
  - **Chrome:** in `reader.css`, `:root[data-theme="book"]` gives `#stage` the `--desk` background and `color-scheme: dark`. The bars use `--desk`, and panels and buttons use the paper `--ui`/`--ui-fg`.
  - **HTML:** add the Book button.
- [ ] **Step 3: Rebuild and rerun.** Run `cargo build -p inkreel-novel -p inkreel`; the web files are embedded at build time. Rerun `book2.txt`. Expected (GREEN):
  - After `set:theme=book`: `htmlBackground` contains `data:image/svg+xml`, `bodyAlign` is `justify` and `hyphens` is `auto`.
  - After `toc-go:2`: `writingMode` starts with `vertical` and `bodyAlign` isn't `justify`.
  - `2-book.png` shows paper, grain, dark bars and justified text.
  - `2-vertical.png` shows vertical text with ruby.
  - The journal is clean.
- [ ] **Step 4: Commit** `dev/make-test-epub.py`, `crates/novel-reader/web/reader.html`, `crates/novel-reader/web/reader.js` and `crates/novel-reader/web/reader.css` with "Novel reader: Book theme paper, ink and desk".

### Task 3: Book pages: spread, spine, edges, running head, page numbers

**Files:**
- Modify: `crates/novel-reader/web/reader.js`: the wrapper in `open()`, `layoutBook()`, `markPages()`, and `devAction` (`size:` and the new info fields).
- Modify: `crates/novel-reader/web/reader.css`: the `#book` wrapper, spine and edges.
- Modify: `crates/novel-reader/src/main.rs`: `PageMsg::DevResize { width: f64, height: f64 }`.

**Interfaces:**
- Consumes: Task 2's `--desk` and `data-theme="book"`.
- Produces:
  - **Wrapper:** in `open()`, `foliate-view` goes into `<div id="book">` inside `#stage`, which is full size by default.
  - **`function layoutBook()`:** called at the end of `applySettings()` and on `window` `resize`, at most once per animation frame.
    - **Book + paged:**
      - `inline = parseFloat(MARGINS[settings.margins].inline)`.
      - `columns = stage.clientWidth > stage.clientHeight && stage.clientWidth > inline ? 2 : 1`. That's foliate's own rule, applied to the stage.
      - `view.renderer.setAttribute('max-column-count', columns)`.
      - `#book` gets the class `pages`, and is centred with 24 px of desk above and below and at least 24 px at the sides.
      - Its width is `min(stage width − 48, columns × (inline + 96))` px.
    - **Otherwise:** `max-column-count` goes back to `2`, and `#book` is full size with no classes.
  - **`function markPages()`:** called from `onRelocate`, so it runs after every render, resize and turn.
    - It sets `#book.classList.toggle('spread', book && paged && renderer.heads?.length === 2)`. The spine follows what foliate actually drew. A tall window can make foliate fall back to one column even when two were asked for.
    - **`renderer.heads[i].textContent`:** the chapter label (`tocItem.label`) in Book and Pages, else `''`.
    - **`renderer.feet[i].textContent`**, in order:
      - Not Book, or Scroll: `''`.
      - Book with a `pageItem`: `pageItem.label` on `feet[0]`, `''` on the others.
      - Otherwise: `` `${(renderer.page - 1) * n + i + 1} / ${(renderer.pages - 2) * n}` `` with `n = feet.length`. Foliate has one blank screen before and after each section; see its own `fraction = (page - 1) / (pages - 2)`.
    - **Foot alignment:** `style.textAlign` is `start` on the first foot and `end` on the last, or `end` when there's one page. These are logical values, so RTL books mirror by themselves because foliate sets the footer's `direction`.
  - **Spine and edges (CSS):**
    - The spine is `#book.spread::after`, a centred vertical shadow with `pointer-events: none`.
    - The edges are `box-shadow` layers on `#book.pages`: left and right on a spread, right only on one page.
  - **`devAction`:**
    - `size:WxH` posts `{type: 'dev_resize', width: W, height: H}`. The helper handles it only when `dev` is on and the reader is its own window (not embedded), calling `window.set_inner_size(LogicalSize::new(w, h))` with `w` and `h` clamped to 360–4000.
    - Info gains `columns` (`renderer.heads?.length ?? 0`), `heads` and `feet` (their texts), `bookWidth` and `stageWidth` (client widths), and `spread` (boolean).

- [ ] **Step 1: Write the failing end-to-end run.** Build `<S>/books-pl/book-look-pages.epub` with `--page-list`. Then write `<S>/book3.txt`:
  ```
  create Reader
  nav local
  local-add <S>/books
  wait 3
  local-read book-look
  waitfor novel
  novel set:theme=book
  novel-shot <S>/shots/3-one-page.png
  novel size:1600x1000
  novel-shot <S>/shots/3-spread.png
  novel key:ArrowRight
  novel toc-go:1
  novel panels-close
  novel-shot <S>/shots/3-long-title.png
  novel toc-go:2
  novel panels-close
  novel-shot <S>/shots/3-vertical.png
  novel size:860x1000
  novel set:flow=scrolled
  novel-shot <S>/shots/3-scrolled.png
  novel set:flow=paged
  novel size:1600x1000
  novel set:theme=light
  novel-shot <S>/shots/3-light.png
  quit
  ```
  Write `<S>/book3-pl.txt` with the first block only (up to `3-spread.png`), adding `<S>/books-pl` and opening `book-look-pages`. Expected (RED): `size:` does nothing, so `stageWidth` stays about 860, and `heads`/`feet` are missing or empty.
- [ ] **Step 2: Implement** `DevResize`, the wrapper, `layoutBook()`, `markPages()` and the CSS, as under Interfaces.
- [ ] **Step 3: Rebuild and rerun both scripts.** Expected (GREEN):
  - **After `set:theme=book`** (860×1000): `columns=1`, `spread=false`, the head is the chapter title, `feet` is `["1 / N"]`, and the shot shows one page with a right edge on the desk.
  - **After `size:1600x1000`:**
    - `columns=2`, `spread=true`, `feet` is `["1 / M", "2 / M"]`, and the `cfi` is in the same chapter as before.
    - After `key:ArrowRight`, `feet` is `["3 / M", "4 / M"]`.
    - `3-spread.png` shows the spine and both outer edges.
  - **`3-long-title.png`:** the head is one line ending in an ellipsis.
  - **`3-vertical.png`:** vertical text with ruby, and a head present.
  - **After `size:860x1000`:** `columns=1` and `spread=false`.
  - **After `set:flow=scrolled`:** heads and feet empty and `spread=false`; the shot is paper and grain with no desk margin.
  - **After `set:theme=light`:**
    - `spread=false`, `bookWidth == stageWidth`, heads empty.
    - `htmlBackground` has no `data:`.
    - The `cfi` chapter matches the line before.
  - **`book3-pl.txt`:** `feet[0]` is a printed label such as `"1"`, and on the spread `feet[1]` is `""`.
  - **Journal** clean.
- [ ] **Step 4: Commit** `crates/novel-reader/web/reader.js`, `crates/novel-reader/web/reader.css` and `crates/novel-reader/src/main.rs` with "Novel reader: Book pages: spread, spine, edges, running head, page numbers".

### Task 4: Page turn setting, without losing quick presses

**Files:**
- Modify: `crates/novel-reader/web/reader.html`: a "Page turn" row, `<div class="seg" data-key="page_turn">` with buttons `slide` ("Slide") and `instant` ("Instant"), after the Layout row.
- Modify: `crates/novel-reader/web/reader.js`: `applySettings()`, the page-turn queue, and `devAction` (`keys:` and the `animated` info).
- Modify: `docs/PROGRESS.md`: the novel reader Done row gains the Book look and Page turn; Planned next notes "manga paper look / spreads later".

**Interfaces:**
- Consumes: Task 1's `page_turn`, and the existing `.seg[data-key]` wiring (string values, no change).
- Produces:
  - **In `applySettings()`:** `r.toggleAttribute('animated', settings.page_turn !== 'instant')`.
  - **Page-turn queue:** every turn from `key()`, `onWheel` and the `#left`/`#right` taps goes through `function turn(dir)`, with `dir` either `'next'`/`'prev'` or `'left'`/`'right'`.
    - While a slide is running (from the turn until the next `relocate`), one more turn is remembered. The latest wins.
    - On `relocate` it runs in a `setTimeout(0)`, with `animated` removed for that turn and put back after.
    - This matches today's pace, where foliate locks for 100 ms after an instant turn. With the slide, the lock is the 300 ms animation.
  - **`devAction`:**
    - `keys:K1,K2,…` sends each key through `key()` 60 ms apart.
    - Info gains `animated` (`r.hasAttribute('animated')`).

- [ ] **Step 1: Write the failing end-to-end run.** Write `<S>/book4.txt`, using Task 3's opening lines up to `waitfor novel`:
  ```
  novel toc-go:0
  novel panels-close
  novel set:page_turn=instant
  novel keys:ArrowRight,ArrowRight,ArrowRight
  novel toc-go:0
  novel panels-close
  novel set:page_turn=slide
  novel keys:ArrowRight,ArrowRight,ArrowRight
  novel set:theme=light
  novel settings
  novel-shot <S>/shots/4-settings.png
  quit
  ```
  Expected (RED):
  - The `keys:` action is unknown, so nothing turns.
  - `animated` is missing from every info line, and there's no Page turn row.
- [ ] **Step 2: Implement** as under Files and Interfaces.
- [ ] **Step 3: Rebuild and rerun.** Expected (GREEN):
  - The page reached after the Slide burst equals the one after the Instant burst: compare `fraction` and `cfi` from the two `keys:` lines. If Slide is behind, the queue is broken.
  - `animated=false` after `set:page_turn=instant`, and `true` after `slide` and after `set:theme=light`.
  - `4-settings.png` shows the Page turn row with Slide on.
  - The saved `novel_settings` in the test data's `profile.db` (read with `sqlite3 -readonly`) holds `"page_turn":"slide"`.
  - `cargo test --workspace --locked` passes, and `cargo clippy --workspace` adds no warnings (baseline 15).
- [ ] **Step 4: Commit** `crates/novel-reader/web/reader.html`, `crates/novel-reader/web/reader.js` and `docs/PROGRESS.md` with "Novel reader: Page turn (Slide / Instant)".
