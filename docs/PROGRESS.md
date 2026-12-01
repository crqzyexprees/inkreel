# Inkreel — build progress

Last updated: 2026-12-01. Goal: a working beta (see `GLOSSARY.md` and `docs/adr/` for the design).

## Done ✅

**Workspace** (`Cargo.toml`, Rust 2024, Apache-2.0)

| Crate | What it does | Status |
|---|---|---|
| `crates/tachibk` | Mihon `.tachibk` read/write (prost), Mihon's quirks handled: `favorite` defaults to true and is always written, required zero fields always written, categories unpacked, preferences kept as raw bytes | 4 tests pass, including a byte-identical round trip of the real backup |
| `crates/core` | Profiles (`app.db`, argon2 PIN, rename/delete), per-Profile SQLite (`profiles/<id>/profile.db`), Library/chapters/categories/history/tracking/repos/settings, **Restore** (add-only merge; read on either side = read; Reading Time uses MAX so a repeat restore doesn't double it; Repos returned for confirmation, never auto-added), **Backup create** (only this Profile; keeps non-library manga with history; dense category orders, so no "Default" category) | 5 tests pass. The real-backup test shows all 13 non-library manga, Reading Time, Reading Modes, categories and prefs survive (Suwayomi lost these) |
| `crates/runner` | Finds Java and the Suwayomi jar (downloads the pinned **v2.4.2373** with a SHA-256 check), starts it tuned (SerialGC, 320 MB heap, AppCDS, `kcefEnabled=false`, `globalUpdateInterval=0`, auth none, 127.0.0.1, random port), clean SIGTERM stop. Typed GraphQL client: sources, browse (popular/latest/search), find/introduce/resolve manga by (source, url), fetch manga+chapters ("No chapters found" → empty list; Suwayomi's 1=oldest sourceOrder converted to Mihon's 0=newest), chapter pages, thumbnails, repos, extensions install/uninstall/update | `examples/smoke.rs` verified for real: ready in 2.8 s, 1,723 extensions, MangaDex installed, browse, chapters, a 1.5 MB page fetched |
| `app` (iced 0.14) | Profile picker (PIN, new Profile, new from phone Backup), Library (category tabs, search, sorts, lazy covers, unread badges), manga page, **reader** (5 Mihon modes, laptop controls, zoom, fullscreen, memory window, ≤4096 px slices, 500 MB page cache, offline re-reading, progress + Reading Time), Browse, Extensions (per-Profile repos incl. Keiyoushi `index.pb`, install/uninstall/update/Update all, **"Your Library needs N Extensions" + Install all** from the Repo index), Stats, Settings, Library Update (skips manga whose Source isn't installed), runner idle stop, Repo confirm banner, **Downloads** (per chapter / next 5 unread / all unread / all; CBZ with ComicInfo.xml at `downloads/<Source>/<Manga>/<Chapter>.cbz`; `.part` then rename; queue with cancel; reuses cached pages; reader reads CBZ offline; delete-after-read toggle; counts in Settings + Stats) | **Verified end to end 2026-12-01** with the real backup (screenshots via autopilot) |
| `app/src/autopilot.rs` | Dev-only scripted driver + in-app screenshots (`INKREEL_AUTOPILOT=<script>`); commands listed at the top of the file | Working |

**Local Library** (verified e2e 2026-12-01): `Local` tab; add files / folders (rfd), series = containing folder, covers from first page, CBZ/ZIP + image folders open in the normal reader (series items act as chapters), progress + per-series Reading Mode, rescans added folders whenever the tab opens, moved/renamed files keep progress (content fingerprint), "File missing — Locate…" (only accepts same content), Remove never touches files and is remembered, local Reading Time kept by fingerprint and shown separately in Stats. **PDF and EPUB comics** (verified e2e 2026-12-01, synthetic fixtures): `app/src/books/` is one `Book` type (CBZ, folder, PDF, EPUB) used by the reader and covers. PDF = PDFium via `pdfium-render` 0.9.6, loaded at runtime from `INKREEL_PDFIUM`, next to the exe, `../lib` (AppImage), else downloaded once (8 MB) from pinned bblanchon/pdfium-binaries **chromium/8125** with a SHA-256 check into `<data>/pdfium/`; rendered straight to the page width (sharp on zoom), password PDFs get a clear message. EPUB comics = spine order, pictures from `<img>`/SVG `<image>`; an EPUB counts as a novel unless ≥70% of spine docs are picture pages (or it's `pre-paginated`), and novels show "novel reader is coming soon". Also fixed: `zip` had no deflate support, so real-world compressed CBZs wouldn't open. **CBR/CB7/CBT** (2026-12-01, ADR 0006): libarchive via `compress-tools`; first open unpacks pictures to `<data>/cache/archives/` (2 GB cap, LRU), covers decompress only to the first picture; ZIP-in-disguise CBRs open as CBZ. Verified: RAR5 decode (compress-tools' `tree.rar` fixture), CB7 (solid 7z) + CBT e2e in the app. No real image CBR tested yet (no RAR creator on this machine). Build needs `libarchive-devel`.

**UI refresh** (2026-12-01, user asked for a modern look with animations): own theme + widget styles in `app/src/ui.rs` (dark, coral "ink" accent, rounded surfaces; screens use `ui::primary/secondary/ghost/chip/text_input/select`, not iced's stock styles). Motion in `app/src/fx.rs`: sliding tab highlight, screens fade/lift in, covers fade in on load and zoom on hover, toast slides up; a frame subscription runs only while something moves. **Home** (`screens/home.rs`) is where a Profile opens and where the Inkreel wordmark leads: Continue reading (resume straight into the next chapter), New chapters, On your computer (Local). Verified by screenshots with the demo backup.

**Reader comfort** (2026-12-01, user request): in Webtoon / Continuous vertical, holding ↓/↑ glides continuously (eases up to ~1.6 screens/s, stops on release or focus loss), taps nudge smoothly, Page Down/Space glide a screen. Pages **fill the window width** by default (no side bands, like Tachimanga) with a "Fill width" chip in the reader bar (Profile setting `reader_fill_width`). Paged modes still fit the whole page.

**Reading progress & bookmarks** (2026-12-01, user request):
- **Page bookmarks.** Use B or the Bookmark chip in the reader. They're stored in `page_bookmark` and are Inkreel-only: Mihon Backups have no page bookmarks.
- **Manga page.**
  - A "Bookmarks" row: click one to open at that page, × to remove it.
  - A "N of M chapters read" bar plus where you are in the current chapter.
  - A per-chapter "Page X of Y" bar for chapters you've started.
- **Home "Continue reading" cards** show a chapter-level bar (orange) above the manga-level one.
- **Page counts** are learned when a chapter opens (`chapter_pages`) or from Downloads.
- **Page rail in the reader.** It replaces the scrollbar on the right in every mode. It fills with colour as you read, can be dragged or clicked to move, and has gold bookmark marks and a "page / total" bubble while you use it.
- **Top-bar slider.** Width % (25–100) in the scrolling modes, with Fill = 100%, saved per Profile in `reader_page_width`. Zoom % (50–300) in the paged modes, with Fit = 100%. Ctrl +/−/0 and Ctrl+wheel do the same.
- **Bug fixed.** The toast overlay and the screen fade changed the widget tree's shape when they ended, which reset the reader's scroll position (for example, it jumped to the top when a toast went away). Both now keep a constant shape.

**Search all sources & Migrate** (2026-12-01, user requests):
- **Search all sources.** A box at the top of Browse searches every installed Source in the chosen language, 5 at a time (`screens/search.rs`). Each Source is a row of covers that fills in as results arrive, matches first, and you open a manga from there.
- **Migrate** (a manga's page → Migrate): searches the other Sources for the title, you pick the match, then choose **Migrate** (swap in the Library) or **Copy** (keep both).
  - `ProfileStore::migrate_manga` matches chapters by number, like Mihon: everything ≤ the highest chapter read is marked read. Bookmarks, the page reached, page bookmarks and history go to the same-numbered chapter; categories, Trackers, reading mode and date added carry over.
  - The toast counts chapters marked read and read chapters with no match.
- **Known issue.** Comic Asura's *search* results never get covers: the runner request hangs, though its Popular list loads fine. Cover loads now give up after 45 s.

**Profiles** (2026-12-01, user requests):
- **Picker.** It only picks: a "+ Add profile" tile asks start fresh / from a phone Backup.
- **Back.** Clicking your avatar in the top bar opens the picker with your Profile kept open underneath (`App::profiles_return`); "← Back to <name>" or picking yourself returns to where you were.
- **Editing** lives inside the Profile: Settings → Your profile has picture (square 256 px PNG at `profiles/<id>/avatar-<ms>.png`), name, colour, PIN, hidden, and delete.
- **Hidden Profiles** (`profile.hidden`, which needs a PIN) are left off the picker.
  - Ctrl+Shift+N on the picker asks for a PIN only (`Profiles::unlock_hidden`). Every hidden Profile's hash is checked, or a dummy when there are none, so the answer and the timing say nothing about how many exist.
  - Hidden Profiles may share a PIN, and that PIN then offers a choice. Refusing a duplicate PIN would let anyone with a Profile test PINs without hitting the lock.
  - Leaving a hidden Profile closes it: there is no Back button for the next person.
- **PIN lock.** Every PIN check is behind `pin_guard`: after 3 wrong tries, PIN entry locks for 30 s, doubling up to 1 h. A success resets it, and so does an hour with no wrong tries.
- **Limit.** This is hidden, not encrypted.

**Reader, round 3** (2026-12-01, user requests):
- **Chapter rail.** A blue rail on the left, captioned CHAPTERS; the page rail on the right is captioned PAGES. Drag it to a chapter and let go to open it; a bubble shows "Chapter 5 (6 / 202) · let go to open". The Prev/Next buttons are gone (← / → and the end-of-strip button remain).
- **Full screen like a video player.** Use the "Full screen" chip or F. The bar floats and hides with the rails after 2.5 s without mouse movement, and comes back when the mouse moves.
- **iced gotcha.** Moving the page view up (when the bar's spacer collapses) makes iced forget the scroll offset. The bar is therefore always an overlay with a constant-type spacer under it, and `hold_place()` / `resized()` steer back to the same place in the chapter (`restore`).

**Browse & Extensions** (same day):
- **Browse.** One row per Source name, with its icon: MangaDex shows once, with EN / All chips. A language dropdown filters the list; it's shared with Extensions and saved as `source_lang` (default English, "" = all).
- **Icons.** Loaded through `CoverKey::Icon(hash)` (`covers::load_icon`; cached raw, keeping transparency).
- **Extensions.** "Installed (n)" comes first, with Update all and per-row Update. "Available to install" follows, filtered by language; the Repos card is at the bottom.

**Closing**: the window closes at once. The runner gets SIGTERM and finishes its own clean shutdown afterwards: the handle is leaked so `kill_on_drop` doesn't cut it short, and Linux also has PDEATHSIG. Previously the window sat on "No profile open" for up to 5 s, so people clicked close twice.

**Closing fix**: closing no longer waits for a runner that is downloading or starting (it used to hang until the ~100 MB engine download finished); on Linux Java gets `PR_SET_PDEATHSIG` so it can never outlive Inkreel. Verified: close during download → exits, `.part` kept; close during Java boot → exits in ~3 s, no Java left.

**App update check**: `app/src/app_update.rs` asks GitHub Releases on launch (banner + "Download page", Settings toggle). Dormant until `RELEASES_REPO` is set.

## Next step (resume here) ▶️

Repo: **https://github.com/crqzyexprees/inkreel** (public, created 2026-12-01; CI builds + tests on Ubuntu 24.04). `RELEASES_REPO` is set, so the update check is live once a Release exists.

Waiting on the user for:
- Nothing blocking. (CBR decided 2026-12-01: libarchive, ADR 0006.)

Can build without input: EPUB novels (foliate-js + wry pop-out), AppImage packaging (jlink runtime; bundle `libpdfium.so` + its licence next to the binary).

Known quirks seen in e2e:
- Twice, screenshots came out stale (an earlier frame, header text missing); not reproducible on rerun. The app itself wasn't hung (all threads idle). 2026-12-01: reproduced once with *all* text missing in a shot taken right after `create <name> <backup>` — so it likely happens while the UI thread is busy (the Backup restore seems to run on it). Next lead: move the restore off the UI thread, then recheck.
- Autopilot: `create <name>` fails if that Profile already exists, so later steps go nowhere — use a fresh `INKREEL_DATA_DIR` per run. Long waits now log what they're waiting on every 5 s.

## Left to build (agreed v1 scope)

- **Local Library formats**: all comic formats done; EPUB novels remain (below).
- **EPUB novel reader** (ADR 0005): foliate-js (pinned commit) in the system webview via `wry`; publisher styling by default with user overrides (size/theme/margins; font toggle); vertical text + ruby. Linux: native Wayland pop-out window by default, XWayland embedded as an option. Paged or scroll, table of contents, remembers position.
- **Packaging**: Linux AppImage (uses the system WebKitGTK), Windows EXE installer (maybe MSI), trimmed Java runtime (jlink), ~250 MB size accepted.
- **After v1**: a slim extension runner to replace Suwayomi (smaller, faster).

Name: **Inkreel** (chosen 2026-12-01; "ink" = manga/comics, "reel" = anime/film). The working name Mangadesk collided with darylhjd/mangadesk, and "Anidesk" with theDesConnet/AniDesk + AnyDesk. The repo folder was renamed to `~/Documents/projects/Inkreel` on 2026-12-01.

## Parked (the user's "put a pin in it")

**All Trackers — parked 2026-12-01, don't build yet.** When resumed: manga Trackers (all Mihon ones, per Profile, reading auto-updates progress), anime lists, and movie Trackers Simkl + Trakt + TMDB with view and edit of watchlist/watched/ratings. Letterboxd skipped (no open API). Each needs OAuth client ids the user registers.

Sync, Windows/macOS beyond the installer plan, encryption, opening several Profiles at once, Tracker-tab manga sync, Trackers for local files, local items (name+link) in Backups, two-page spread, splitting wide double pages, novel highlights/notes/TTS, 

## Useful dev facts

- Tests against the real backup: `INKREEL_TEST_BACKUP=<your Mihon backup>.tachibk cargo test`
- Runner smoke: `INKREEL_SUWAYOMI_JAR=<jar> cargo run -p inkreel-runner --example smoke -- <dir> [source url title]`
- Env overrides: `INKREEL_DATA_DIR`, `INKREEL_JAVA`, `INKREEL_SUWAYOMI_JAR`, `INKREEL_PDFIUM`, `INKREEL_AUTOPILOT`.
- PDFium network test: `cargo test -p inkreel -- --ignored pdf`. `ICED_PRESENT_MODE` / `ICED_BACKEND` env vars pick iced's renderer settings.
- Demo data without anyone's history: `cargo run -p tachibk --example demo_backup -- demo.tachibk http://127.0.0.1:8765`, covers via `python3 -I dev/demo-covers.py <dir>` + `python3 -m http.server 8765` in that dir. Autopilot `open` only works from the Library screen.
- `dev/tachibk.py` + `dev/compare.py`: Python backup decoder and diff (`python3 -I dev/compare.py a.tachibk b.tachibk`).
- Mihon Reading Mode flags: `viewer_flags & 7` → 1 LTR, 2 RTL, 3 vertical, 4 webtoon, 5 continuous.
- Machine: Fedora 45, KDE Wayland, Java 25, Rust 1.99.1, WebKitGTK 2.54 (4.1 + 6.0) installed.
