# Inkreel — build progress

Last updated: 2026-12-04 (Local folder covers + List/Grid, new Inkreel logo). Goal: v1 shipped; next: gaps, Windows (see `GLOSSARY.md` and `docs/adr/` for the design).

## Done ✅

**Workspace** (`Cargo.toml`, Rust 2024, Apache-2.0)

| Crate | What it does | Status |
|---|---|---|
| `crates/tachibk` | Mihon `.tachibk` read/write (prost), Mihon's quirks handled: `favorite` defaults to true and is always written, required zero fields always written, categories unpacked, preferences kept as raw bytes (source preferences also decodable into typed values) | 8 tests pass, including a byte-identical round trip of the real backup |
| `crates/core` | Profiles (`app.db`, argon2 PIN, rename/delete), per-Profile SQLite (`profiles/<id>/profile.db`), Library/chapters/categories/history/tracking/repos/settings, **Restore** (add-only merge; read on either side = read; Reading Time uses MAX so a repeat restore doesn't double it; Repos returned for confirmation, never auto-added), **Backup create** (only this Profile; keeps non-library manga with history; dense category orders, so no "Default" category) | 5 tests pass. The real-backup test shows all 13 non-library manga, Reading Time, Reading Modes, categories and prefs survive (Suwayomi lost these) |
| `crates/runner` | Finds Java and the Suwayomi jar (downloads the pinned **v2.4.2373** with a SHA-256 check), starts it tuned (SerialGC, 320 MB heap, AppCDS, built-in browser (CEF) on: one shared copy in `<data>/runtime/kcef` (243 MB download, 529 MB unpacked, fetched in the background on first start), linked into each Profile's runner dir, `globalUpdateInterval=0`, auth none, 127.0.0.1, random port), clean SIGTERM stop. Typed GraphQL client: sources, browse (popular/latest/search), find/introduce/resolve manga by (source, url), fetch manga+chapters ("No chapters found" → empty list; Suwayomi's 1=oldest sourceOrder converted to Mihon's 0=newest), chapter pages, thumbnails, repos, extensions install/uninstall/update | `examples/smoke.rs` verified for real: ready in 2.8 s, 1,723 extensions, MangaDex installed, browse, chapters, a 1.5 MB page fetched |
| `app` (iced 0.14) | Profile picker (PIN, new Profile, new from phone Backup), Library (category tabs, search, sorts, lazy covers, unread badges), manga page, **reader** (5 Mihon modes, laptop controls, zoom, fullscreen, memory window, ≤4096 px slices, 500 MB page cache, offline re-reading, progress + Reading Time), Browse, Extensions (per-Profile repos incl. Keiyoushi `index.pb`, install/uninstall/update/Update all, **"Your Library needs N Extensions" + Install all** from the Repo index), Stats, Settings, Library Update (skips manga whose Source isn't installed), runner idle stop, Repo confirm banner, **Downloads** (per chapter / next 5 unread / all unread / all; CBZ with ComicInfo.xml at `downloads/<Source>/<Manga>/<Chapter>.cbz`; `.part` then rename; queue with cancel; reuses cached pages; reader reads CBZ offline; delete-after-read toggle; counts in Settings + Stats) | **Verified end to end 2026-12-01** with the real backup (screenshots via autopilot) |
| `app/src/autopilot.rs` | Dev-only scripted driver + in-app screenshots (`INKREEL_AUTOPILOT=<script>`); commands listed at the top of the file | Working |

**Local Library** (verified e2e 2026-12-01): `Local` tab; add files / folders (rfd), series = containing folder, covers from first page, CBZ/ZIP + image folders open in the normal reader (series items act as chapters), progress + per-series Reading Mode, rescans added folders whenever the tab opens, moved/renamed files keep progress (content fingerprint), "File missing — Locate…" (only accepts same content), Remove never touches files and is remembered, local Reading Time kept by fingerprint and shown separately in Stats. **PDF and EPUB comics** (verified e2e 2026-12-01, synthetic fixtures): `app/src/books/` is one `Book` type (CBZ, folder, PDF, EPUB) used by the reader and covers. PDF = PDFium via `pdfium-render` 0.9.6, loaded at runtime from `INKREEL_PDFIUM`, next to the exe, `../lib` (AppImage), else downloaded once (8 MB) from pinned bblanchon/pdfium-binaries **chromium/8125** with a SHA-256 check into `<data>/pdfium/`; rendered straight to the page width (sharp on zoom), password PDFs get a clear message. EPUB comics = spine order, pictures from `<img>`/SVG `<image>`; an EPUB counts as a novel unless ≥70% of spine docs are picture pages (or it's `pre-paginated`), and novels open in the novel reader (below). Also fixed: `zip` had no deflate support, so real-world compressed CBZs wouldn't open. **CBR/CB7/CBT** (2026-12-01, ADR 0006): libarchive via `compress-tools`; first open unpacks pictures to `<data>/cache/archives/` (2 GB cap, LRU), covers decompress only to the first picture; ZIP-in-disguise CBRs open as CBZ. Verified: RAR5 decode (compress-tools' `tree.rar` fixture), CB7 (solid 7z) + CBT e2e in the app. Real image CBRs verified e2e 2026-12-01 with public-domain archive.org comics: RAR4 (Wow Comics 051), RAR5 (Babacan 1928, Karinca; with comment + recovery record), ZIP named .cbr (Exciting Comics 10): covers, reading, progress across a restart. Re-check with `INKREEL_TEST_ARCHIVES=a.cbr:b.cbr cargo test -p inkreel -- --ignored real_archives`; public-domain RAR comics: archive.org search `format:"Comic Book RAR" AND licenseurl:*publicdomain*`. Not tested: solid RAR, password CBRs. Build needs `libarchive-devel`.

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
- **Missing covers in Search all sources (fixed 2026-12-01).** Not a runner hang: cover sensors had no `.key()`, so when rows reordered as Sources answered, a card took over an already-shown card's widget state and never fired `WantCover`. Every cover sensor (search, browse, home, library, local) is now keyed by its `CoverKey`.
- **Rate-limited Sources.** Extensions rate-limit every request, covers included (Comic Asura: `rateLimit(1, 2.seconds)`; Suwayomi fetches thumbnails through `source.client`). `covers.rs` gives each Source 2 runner-cover turns, newest first, with a 30 s deadline from when the fetch starts; failed covers retry when shown after 60 s (`COVER_RETRY`). `RUST_LOG=inkreel::covers=debug` logs wait/fetch times.
- **Runner temp folder.** Each runner runs with `-Djava.io.tmpdir=<runner root>/tmp`, emptied at start: Suwayomi's `/tmp/Tachidesk` cover/page cache is named by its own manga id, so runners used to serve each other's covers. Search all sources also follows the "Show 18+" toggle.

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

**App update check**: `app/src/app_update.rs` asks GitHub Releases on launch (banner + "Download page", Settings toggle). Live since the v1.0.0 Release.

**EPUB novels** (verified e2e 2026-12-01, ADR 0007): EPUBs the comic detector calls novels open in `inkreel-novel`, a separate helper program (`crates/novel-reader`: tao + wry + foliate-js pinned at `78914aef`, served from the binary via `inkreel://app/`), so Inkreel never links WebKitGTK and still starts without it (a missing-WebKit page gives install commands).
- Linux default: its own native Wayland window, Inkreel stays usable. Settings → "Show EPUB novels inside the main window" runs Inkreel via XWayland from the next start; the helper embeds as an X11 child (`--embed <xid>`), keys forwarded.
- Reader: publisher styling plus overrides (size, light/sepia/dark, margins, book or default font, pages or scroll), contents panel, ←/→/PageUp/PageDown/Space/Esc, wheel paging; settings per Profile (`novel_settings`). Vertical text and ruby verified with Kusamakura.
- Position = EPUB CFI per content fingerprint (`local_novel`), saved on each page turn with Reading Time; Local shows "N% read", Home shows the bar; covers from the EPUB cover image.
- Security: CSP (no book scripts; only inkreel:/blob:/data:), dead HTTP proxy, navigation limited, six checked page messages, only http(s)/mailto links, opened in the system browser. Verified with a hostile EPUB: no script ran, zero network requests.
- Build: needs `webkit2gtk4.1-devel` / `libwebkit2gtk-4.1-dev`; `cargo build --workspace` builds the helper (plain `cargo run` doesn't). Packaging must ship `inkreel-novel` next to `inkreel`.
- Not verified: real keypresses in the pop-out (driven through the same `key()` the page uses), clicking an external link live, embedded mode with fractional scaling. Rough: text size only scales books that don't set px sizes; "finished" = 99.9% (back matter counts); pop-out has the generic Wayland icon. Not built: Windows embedding.
- Autopilot: `waitfor novel`, `novel <action>`, `novel-shot <png>` (WebKit snapshot), `novel-close`.

**Source settings** (2026-12-01): ⚙ on Browse Source rows, in a Source's toolbar and on installed Extensions opens `screens/source_settings.rs`: the Source's own settings (switch, checkbox, text, list, multi-select) through `Client::source_preferences` / `set_source_preference` (`crates/runner/src/source_config.rs`). Stored by the runner in `profiles/<id>/runner/settings/source_<id>.xml`, so per Profile and kept across restarts. Verified: MangaDex "Filter original languages = Korean" changed Popular, and still applied after `restart-runner`.

**Phone source settings from a Backup** (2026-12-01, user decision): after "Start from a phone Backup…" restores the Library, if the Backup has Source settings, the new Profile asks "Use your phone's source settings?" (N Sources, named from the Backup) before it opens: "Use phone settings" or "Keep Inkreel's defaults". Yes writes them for every Source in the Backup, installed or not, then a toast says "Phone settings copied for N Sources"; a write failure says so and the Profile still opens. Settings → Restore never applies or asks.
- Decode: `tachibk::SourcePreferences` (Mihon `BackupSourcePreferences { sourceKey, prefs }`; each value is kotlinx's polymorphic wrapper, class name `eu.kanade.tachiyomi.data.backup.models.<Int|Long|Float|String|Boolean|StringSet>PreferenceValue` + its `value`). Checked against two real phone backups (MangaDex prefs, a Keiyoushi `slug_map_v2`). `sourceKey` = `source_<id>` = Suwayomi's file name. Raw bytes still round-trip unchanged for Backup create.
- Write: `inkreel_runner::write_phone_source_settings` (`crates/runner/src/phone_settings.rs`). Format established from runner-written files and Suwayomi v2.4.2373's bytecode (`JavaSharedPreferences` → multiplatform-settings `PropertiesSettings`): a `java.util.Properties` `storeToXML` file, every value text (ints/longs decimal, floats as Java `Float.toString`, booleans `true`/`false`), string sets as `<key>.size` + `<key>.0…`. Merges over an existing file, temp file + rename. Runs before the new Profile's runner has ever started. Our XML loads in Java's `Properties.loadFromXML` (escapes, `\r`, unicode checked).
- Verified e2e with the demo backup (MangaDex: Korean originals, Low covers, Data saver): yes → MangaDex settings show the phone values, Popular gives the same Korean-only list as setting it by hand, and the runner stored `…jpg.256.jpg` cover URLs; no → defaults (20 normal results, original covers); a write failure shows the error toast and the Profile opens; Settings → Restore doesn't ask and leaves a setting changed in Inkreel alone. Autopilot: `waitfor question`, `phone-settings yes|no`, `restore <path>`, `settings-scroll end|top`.

**Browse filters** (2026-12-01): "Filters · N" side panel (header, separator, checkbox, include/exclude chips, text, select, sort, groups) with Reset (also re-asks the Source) and Apply, with or without a query. `search_filtered` sends only what differs from the defaults; the runner keeps no filter state. Popular/Latest ignore filters, like Mihon. Verified on MangaDex and Weeb Central.

**Categories: rename and reorder** (2026-12-02): Settings → Categories has ↑/↓ (greyed at the ends), Rename (inline box, focused; Enter or Save, Cancel) and Delete per row; the Library's tabs follow that order. `ProfileStore::rename_category` refuses a name another category has (toast "There's already a category called …"; case-only changes are fine), `move_category` rewrites `sort` densely, so Backups keep the order. Verified in the app with the demo backup (autopilot `category …`, `settings-scroll <fraction>` now also scrolls Settings).

**Open in browser** (2026-12-02): a manga's page has "Open in browser" (Mihon's WebView), which opens the Source's own page for it in the system browser. `Client::manga_web_url` reads Suwayomi's `realUrl`, which it only fills in after fetching details; if it's empty, it fetches them first. Only http(s) URLs are opened, and errors show as a toast. Disabled for Local. It doesn't help with Cloudflare, because the browser's cookies aren't shared with the runner. Verified e2e: MangaDex → `https://mangadex.org/title/<uuid>/<slug>`, using a stub `xdg-open` on PATH so no real browser opened (autopilot `web`).

**Library filters** (2026-12-02): a "Show" row under the category tabs has Unread, Started (any chapter read or opened), Downloaded, Bookmarked (Mihon chapter bookmark) and Completed (status). Each one cycles plain → ✓ only → ✕ not, like Browse filters, and "Clear" resets them. The filters are saved per Profile (`library_filter` = `unread=1,started=-1`) and kept in `Session.library_filters`, so they stay through screen changes and restarts. Category tab counts follow the filters but not the search. `LibraryEntry` gained `downloaded_chapters`, `bookmarked_chapters` and `started`. Verified e2e with the demo backup: ✓Unread → 14, plus ✕Started → 4 (matches SQL), and the same after a restart (autopilot `library-filter`).

**Chapter list sort & filters** (2026-12-02): a manga's chapter header has a sort dropdown (Source order, Chapter number, Upload date, Name with natural numbers) and a direction link (Newest/Oldest first, Highest/Lowest first, A–Z/Z–A). Its "Filter" panel has Unread / Downloaded / Bookmarked tri-state chips, a checkbox per scanlator when there are two or more, and Clear.
- **Stored in Mihon's own fields**, so the choice round-trips through Backups with the phone. `chapter_flags` uses Mihon's bits (`inkreel_core::chapter_view`: 0x1 asc, 0x2/0x4 unread/read, 0x8/0x10 downloaded, 0x20/0x40 bookmarked, 0x300 sort; other bits kept), and `excluded_scanlators` is the hidden list.
- **Hidden scanlators** leave the manga's chapter list everywhere, as in Mihon (`ProfileStore::chapters_shown`): the count, Continue, progress, the reader's chapter rail, Home, and the Library's unread/total/downloaded/bookmarked counts (SQL `json_each`). If one of their chapters is opened anyway (e.g. from a page bookmark), the reader puts it back in place for that visit instead of failing.
- **Verified e2e** with demo data given two scanlators: hiding one → 7 chapters, Continue = the next unread of the other group; ✓Bookmarked → only that group's bookmark; Name ascending → Chapter 1, 3, 5…; still set after a restart (`chapter_flags` = 0x301). Autopilot `chapters …`.
- **Not verified**: the hidden-chapter-from-bookmark path (needs a live Source); a real phone Backup carrying these flags.

**Smaller gaps fixed** (2026-12-01): Mihon chapter bookmarks shown (★, Bookmark/Unbookmark) and "Mark previous read" on a manga's page; "Show 18+" toggle (`show_nsfw`) for Extensions, Browse and Search all sources; the runner's "Local source" hidden from Browse.

**Autopilot screenshots fixed** (2026-12-01): stale / text-less shots were not Backup restore (it has always run in `spawn_blocking`). iced's `window::screenshot` re-renders the last drawn frame, whose text is only weakly referenced, so a capture after a UI rebuild but before the next redraw lost text. `shot` now waits for a frame drawn after the last change and after animations settle (≤1 s), retakes if anything changed, and saves off the UI thread. Before: toast text missing in 3 of 6 runs; after: 14 of 14 clean. `update` also warns (`slow update: <msg> took N ms`) for anything over 100 ms on the UI thread.

**Packaging: Linux AppImage v1.0** (2026-12-01, user asked for "an appimage called v 1.0"): workspace version is **1.0.0** (so the update check compares against a `v1.0.0` Release tag); `packaging/appimage/build.sh` → `dist/Inkreel-v1.0-x86_64.AppImage` (**230 MB / 219 MiB**, zstd squashfs, static type-2 runtime, so no libfuse2 needed) + `.sha256`.
- **Built in an Ubuntu 22.04 container** (podman or docker, `packaging/appimage/Containerfile`, Rust 1.99.1): needs **glibc 2.35** (newest `GLIBC_` symbol of any shipped ELF, printed by the build). `build.sh --check` runs `check-libs.sh` in a plain `ubuntu:22.04`: bare, everything resolves except the desktop libraries we deliberately don't ship (WebKitGTK/GTK for `inkreel-novel`, X11/ALSA for Java's unused AWT/sound libs); after installing those, every ELF resolves.
- **Contents**: `usr/bin/inkreel` (RUNPATH `$ORIGIN/../lib`) + `inkreel-novel`; `usr/lib/` libpdfium.so (chromium/8125), libdav1d.so.7 (1.5.5, built from source: 22.04's is too old for dav1d-sys), libarchive.so.13 (3.8.11 from source without xml2/crypto/acl, so no libxml2/ICU/nettle; zlib/xz/zstd/lz4 come from the system), libbz2.so.1.0 (Fedora only has libbz2.so.1); `usr/lib/inkreel/` the Suwayomi v2.4.2373 jar (183 MB, SHA-256 checked at build) + a jlink'd **Temurin 25.0.5.1+2** runtime (25 modules, `--generate-cds-archive`, ~140 MB unpacked; modules list + reasons in `pins.sh`); desktop file, AppStream metainfo, 256 px PNG + SVG icon (`assets/`, the in-app "i" mark), `usr/share/licenses/inkreel/` (THIRD-PARTY-NOTICES.md with source links, Suwayomi MPL-2.0, OpenJDK LICENSE/ADDITIONAL_LICENSE_INFO/ASSEMBLY_EXCEPTION + `runtime/legal/`, PDFium + its third-party notices, libarchive, dav1d, bzip2, foliate-js, zip.js, and every Rust crate's licence files with `CRATES.txt`; two crates are MPL-2.0: mp4parse, option-ext). WebKitGTK/GTK/glib/glibc are not bundled.
- **Lookups**: `Runtime::locate` now prefers `<exe>/runtime/bin/java` or `<exe>/../lib/inkreel/runtime/bin/java` over PATH, and `<exe>/../lib/inkreel/<jar>` over the download (env overrides still win; dev runs unchanged). PDFium (`<exe>/../lib`) and `inkreel-novel` (next to the exe) already worked. The window's Wayland app_id is now `io.github.crqzyexprees.inkreel` (= desktop file name; KDE then shows the icon) and it has a window icon for X11.
- **AppCDS across mounts**: the mount path changes every launch, but JDK 25 checks the jar by size/mtime, not path: second launch reused `runner.jsa` unchanged (runner ready in ~2 s).
- **Verified 2026-12-01** with the AppImage itself, fresh `INKREEL_DATA_DIR`, PATH without Java, no other `INKREEL_*`: runner ran `/tmp/.mount_*/usr/lib/inkreel/runtime/bin/java … -jar /tmp/.mount_*/usr/lib/inkreel/Suwayomi-Server-v2.4.2373.jar`; nothing downloaded (data dir has no jar, no `pdfium/`); Keiyoushi repo → MangaDex installed → Browse with covers → a MangaDex chapter's pages; CBZ, PDF (bundled PDFium) and CBT (bundled libarchive) opened; Pride and Prejudice opened in `inkreel-novel`; no ClassNotFound/UnsatisfiedLink in `runner.log`.
- **Not verified**: running on another distro's desktop (only ldd in Ubuntu 22.04 and a GUI run on this Fedora), Sources other than MangaDex with the trimmed runtime (a Source that needs a module we dropped would show NoClassDefFoundError in `runner.log`; add it to `JLINK_MODULES`), the GitHub workflow itself (never run: no tag pushed), the novel pop-out's icon (still generic). The AppStream `<release date>` is fixed at 2026-12-01: bump it with the version.
- **CI**: `.github/workflows/appimage.yml` runs `build.sh --check` (docker) on a `v*` tag push or by hand, fails if the tag doesn't match the Cargo version, and uploads the AppImage + `.sha256` as a workflow artifact. It doesn't create a Release.

**Reliability + everyday-use pass** (2026-12-03, from the user's improvements list; committed as 7dcfdaf…25927b5):
- *Backend*: `busy_timeout(5 s)` on profile.db and app.db; indexes `chapter(manga_id, read)`, `history(manga_id, last_read)`, `history(last_read)`. Page/cover/icon cache files are written atomically (`pages::write_atomic`: temp `.part` + rename); a cached page that fails to decode is deleted so Retry refetches. Shared `LazyLock<reqwest::Client>`s for covers and icons; Repo index fetch has a 30 s timeout. `Client::introduce` gives up after 60 s. `Client::get_bytes` retries 429/502/503/504 and connection/body errors twice (500 ms, 1500 ms), which covers reader pages and Downloads. `covers/browse/` trimmed to 150 MB on Profile open; Browse covers dropped from memory when leaving Browse.
- *Library Update*: one worker per Source, up to 4 Sources at once, one manga at a time within a Source (rate limits); cancellable (nav bar "Cancel", Library button becomes "Cancel check"); failures shown as an error toast ("Library Update: X new chapters, Y failed (titles)").
- *Downloads*: pages go into the page cache as they arrive (a failed/paused chapter resumes there), the CBZ is streamed from those files one page at a time, and the cached copies are removed once the CBZ exists. New **Downloads view** (click the nav bar's download status): current chapter with progress + Cancel, queue with Remove, failed with error + Retry / Retry all / Clear failed, Pause/Resume (pause puts the running chapter back at the front).
- *Reader*: continuous-vertical page tracking now counts the 12 px gaps (`page_index_at`). Paged zoom re-decodes the pages around the current one at `decode_width × zoom` (≤ 4096 px), only when the image has more pixels, keeping the old picture until the sharp one arrives; zoomed pages pan by dragging (grab cursor) and a page turn starts at the reading side. Within 3 pages of a streamed chapter's end, the next chapter's page list is fetched and its first 3 pages cached; "Next chapter" then opens without "Loading chapter…".
- *Navigation*: Library (category/sort/search) and Browse (Source, listing, results, filters, search-all) are kept on `Session` across tab switches, also when left from inside a manga page; Browse results that arrive while away are kept. New **History** tab (Mihon-like: one line per manga, newest first, grouped Today / Yesterday / weekday / date in local time; Resume opens the unfinished chapter or the next one; Remove sets `last_read = 0` so Reading Time stays in Stats). Home's "Continue reading" links to it. Alt+Left / mouse Back = the screen's Back (Manga, Source settings, Migrate, Downloads, reader); Ctrl+F focuses Library / Browse search. Tabs are 96 px so 7 fit where 6 did.
- *Verified* in the virtual display with a release build (fresh data dir, MangaDex): Browse kept across Library↔Browse, zoom 220 % sharp, Ch.2 shown 1 s after turning past Ch.1's last page, 6 chapters downloaded with no `.part` files left, History and Downloads views, **no `slow update` warnings**. New autopilot commands: `nav history|downloads`, `zoom <pct>`.
- *Follow-ups*: preloading skips Local Library series and downloaded chapters (both open quickly already); first zoom-in of a page starts at its left edge even in right-to-left mode (only page turns snap to the reading side).

**Download queue, update failures, kept Library view** (2026-12-03, from the user's decisions list):
- *Decided, no code change*: History stays one entry per manga (like Mihon); next-chapter preload stays always on, no setting.
- *Download queue* (glossary term; the view and nav status now say "Download queue"): saved in `profile.db` table `download_queue` (chapter, position, error) after every change, running chapter first, plus `download_queue_paused`. On Profile open `Session::load_download_queue` rebuilds it (drops chapters downloaded or gone meanwhile) and it starts unless paused. Another Profile opening drops the session, which aborts the running chapter (its pages stay in the page cache); only one runner runs (ADR 0003).
- *Library Update failures*: table `update_failure` (manga, since, count in a row, latest reason; `inkreel_core::watch`). Recorded per failing manga, cleared on a successful update (Library Update, or the manga page's refresh/Retry). Deleted when the manga stops being checked: removed from the Library (`set_favorite(false)`), migrated away, or finished (Completed/Cancelled via `upsert_manga`); `forget_unchecked_update_failures` also runs at each update start. A finished manga's failure is *not* kept (user confirmed 2026-12-04).
- *Showing them*: a red line at the top of the Library ("N manga are failing to update") opens **Failing to update** (`screens/update_failures.rs`: reason, source, "Failing since … · N failed updates in a row", Retry failed); the update toast has "See why" for the same list (toasts can now carry one button and then stay 12 s). A red "!" on failing manga's Library covers (not Home/History). The manga page shows a "Failing to update" card with reason + Retry (= refresh from the Source).
- *Missing Extensions*: not failures. A yellow Library line "N manga weren't checked: their Extensions aren't installed" opens Extensions (the "Your Library needs" card is at its top). Counted only once the runner has listed Sources (`Session::sources_loaded`). When an install finishes (handled on any screen now, not only Extensions), the Library manga of its new Sources are checked at once (`start_library_update_for`; queued if an update is running).
- *Library category and sort* saved per Profile (`library_category`, `library_sort`), loaded the first time the Library opens; a deleted category falls back to All. Search isn't saved; Browse stays session-only.
- *Verified* in the virtual display (release build, fresh data dir, demo backup, MangaDex): 18 unchecked → MangaDex installed → all 18 checked at once and recorded as failing; list, cover marks, manga card, toast with "See why"; counts went 1→2 (relaunch)→3→4 (reopen)→5 (Retry failed); a real manga seeded with a fake failure was cleared by the launch update; 6 queued chapters resumed after a restart, a pause survived a restart and a switch to Profile B and back (B's queue empty), Resume carried on; Unread sort + Favourites category kept across restarts. New autopilot commands: `library-sort`, `library-category`, `failures`, `retry-failed`, `waitfor checks`, `downloads pause|resume`, `log-state`.
- *Not verified*: switching Profiles from the picker while a chapter is mid-download (same drop path as closing; the autopilot `profile` command doesn't stop the old runner, the picker does).

**Local folder covers, List/Grid, new logo** (2026-12-04, user request; spec `docs/superpowers/specs/2026-12-04-local-covers-and-logo-design.md`):
- *Folder covers*: a Local series (folder) no longer takes its first file's cover. The default is a plain folder placeholder with the name. "Use as folder cover" on any file picks it, and "Reset to default cover" goes back. Kept in `profile.db` table `local_series_cover` (series → content fingerprint), so renames/moves keep it; a missing file falls back to the placeholder (`local::series_cover`). A renamed folder keeps its cover (`follow_renamed_folders` at the end of each scan: a cover whose folder has nothing left on disk moves to the folder its file is in now, if that one has no cover; a cover file moved into another folder doesn't take it over). Removing the cover file or the folder deletes the row. Every copy of the cover file is labelled "Folder cover".
- *Folder page*: List / Grid chips (saved per Profile as `local_view`). List rows and Grid cards both show each file's own cover (+ progress bar while part-read). Autopilot: `local-view`, `local-cover <title>|-`, `local-series -`.
- *Logo*: the user's emblem (`assets/inkreel-logo.png`) → `assets/make-icons.sh` → `assets/icons/inkreel-{16…512}.png` (rounded square, cream background) and `assets/inkreel-256.png` (window icon). Top-bar mark is now the emblem; the old gradient "i" and `inkreel.svg` are gone; the AppImage installs every PNG size into hicolor. The installed laptop copy got the new hicolor PNGs (old SVG removed so it doesn't win); the in-app mark/window icon there update with the next AppImage.
- *Verified* in the virtual display with fixture PDFs: placeholder → List → Grid → Vol 3 as cover (series grid + header) → reset; top bar logo.

**Testing without the user's screens**: the user needs both monitors, so every app run goes in an invisible virtual KDE display: `dbus-run-session -- kwin_wayland --virtual --no-lockscreen --no-global-shortcuts --socket <name> --width 1800 --height 1125 --exit-with-session <script>`; inside it `spectacle -b -n -f -o shot.png` captures the whole virtual display (incl. the novel pop-out). Redirect its output to a file: piping into `tail` hangs (portal daemons keep stdout open). It renders through GLES, not Vulkan.

New autopilot commands (2026-12-01): `search-all`, `source-settings`, `pref`, `back`, `filters`, `expand`, `filter`, `filter-apply`, `filter-reset`, `waitfor browse|settings|novel`, `log-results`, `restart-runner`, `ext-settings`, `nsfw`, `chapter-bookmark`, `mark-previous`, plus the novel ones above. Live runner test: `INKREEL_TEST_RUNNER=http://127.0.0.1:<port> cargo test -p inkreel-runner -- --ignored live`.

## Next step (resume here) ▶️

Repo: **https://github.com/crqzyexprees/inkreel** (public, created 2026-12-01; CI builds + tests on Ubuntu 24.04, ~2 min since apt skips recommends and caches the .debs).

**v1.2.0 released 2026-12-04**: https://github.com/crqzyexprees/inkreel/releases/tag/v1.2.0 (tag on the "Version 1.2.0" commit; `Inkreel-v1.2-x86_64.AppImage`, 221 MB, + `.sha256`). Local folder covers + List/Grid, new logo. Smoke-tested the AppImage in the virtual display (fresh data dir: Local folder with PDFs via bundled PDFium, cover pick, new top-bar logo). Installed on the laptop as `~/Applications/Inkreel.AppImage` (replaced).

**v1.1.0 released 2026-12-04**: https://github.com/crqzyexprees/inkreel/releases/tag/v1.1.0 (tag on `ee1b626`; `Inkreel-v1.1-x86_64.AppImage`, 220 MB, + `.sha256`, built locally in ~4.5 min with the container cached). Smoke-tested the AppImage itself in the virtual display: fresh data dir, bundled Java (only `runner.jsa` written), Keiyoushi repo → MangaDex installed → Browse, Library, Failing to update, Download queue. Installed on the user's laptop as `~/Applications/Inkreel.AppImage` with `~/.local/share/applications/io.github.crqzyexprees.inkreel.desktop` and hicolor icons; to update, replace that file.

**v1.0.0 released 2026-12-01**: https://github.com/crqzyexprees/inkreel/releases/tag/v1.0.0 (tag on `9abee8a`; assets `Inkreel-v1.0-x86_64.AppImage` + `.sha256`, built locally with `packaging/appimage/build.sh`). App id `io.github.crqzyexprees.inkreel` (user confirmed). The update check is live: the next Release with a higher tag shows the banner. For the next release: bump the workspace version, the AppStream `<release>` date in `packaging/appimage/`, tag `vX.Y.Z` (the AppImage workflow checks the tag matches Cargo and uploads the AppImage as an artifact; verified on v1.0.0: ~10 min), then create the Release.

Waiting on the user for:
- Nothing blocking.

Can build without input: the small gaps below, then the Windows installer.

Known quirks seen in e2e:
- Autopilot: `create <name>` fails if that Profile already exists, so later steps go nowhere — use a fresh `INKREEL_DATA_DIR` per run. Long waits now log what they're waiting on every 5 s.

## Left to build (agreed v1 scope)

- **Local Library formats**: all done, EPUB novels included.
- **Packaging**: Linux AppImage done (above). Left: Windows EXE installer (maybe MSI) with the same jlink runtime.
- **After v1**: a slim extension runner to replace Suwayomi (smaller, faster). Research summary: `docs/research/slim-extension-runner.md`.

### Gaps found 2026-12-01 (not built yet)

Found while building Source settings and Browse filters, by comparing against Mihon and the glossary. Sizes are estimates.

| Gap | Size | Notes |
|---|---|---|
| Source settings in Backup create | half a day | Backup create still writes the phone's raw copy of the source prefs, not settings changed in Inkreel (read `runner/settings/source_<id>.xml` back into `BackupSourcePreferences`; types are lost in the file, so the Source's preference screen or the phone's copy would have to supply them). The other direction is done: a new Profile from a phone Backup offers the phone's settings (above) |
| Cloudflare-protected Sources fail | ~1 day now, or via the slim runner | the runner's built-in browser is on since 2026-12-20 (fixes Extensions that open a WebView), but Suwayomi's Cloudflare handling still only calls an external FlareSolverr |
| Saved filter presets in Browse | half a day | |
| Trust prompt before installing an unofficial Extension | half a day, debatable | Mihon has one; Suwayomi installs anything |
| Browse filters forgotten after leaving a Source | — | Mihon doesn't keep them either |

Name: **Inkreel** (chosen 2026-12-01; "ink" = manga/comics, "reel" = anime/film). The working name Mangadesk collided with darylhjd/mangadesk, and "Anidesk" with theDesConnet/AniDesk + AnyDesk. The repo folder was renamed to `~/Documents/projects/Inkreel` on 2026-12-01.

## Planned next (2026-12-20): Sync with Komikku, then Komikku features

The user is moving their phone from Mihon to **Komikku** (Mihon has no sync) so the phone and Inkreel stay in step. Nothing here is designed yet: each item gets its own design before code.

**1. Sync — on hold (user, 2026-12-20: "wait").** Way to connect not chosen yet: Komikku's WebDAV file (recommended: works with Komikku today, no server to run), SyncYomi v1, or SyncYomi v2; see notes. Also wait for a Komikku build after 2026-12-19 (see below).
- Change tracking: a `version` and last-modified time per manga, chapter and category, bumped on every meaningful change (Mihon/Komikku do it with SQL triggers). `manga.favorite_modified_at` already exists.
- Removal records: deleted categories and Tracker unlinks must reach other devices (SyncYomi v2 calls them tombstones).
- Backup fields sync needs, which `tachibk` drops today (numbers from SyncYomi's `backup.proto`): BackupManga `last_modified_at`=106, `version`=109; BackupChapter `last_modified_at`=11, `version`=12; BackupCategory `version`=601, `uid`=602, `last_modified_at`=603; Backup `saved_searches`=600, `deletions`=11000, `items`=11001.
- The sync connection, and a sync merge separate from Restore: the newer change wins, so unread and Library removals carry over. Komikku's client merge (`SyncService.mergeSyncData`): manga by higher `version` (tie keeps local), Library state by newer `favorite_modified_at`, chapters by higher `version`.
- Sync settings per Profile (address, key), Sync now, last sync time or error.
- Komikku-only data in the synced Backup is kept untouched, even what Inkreel can't show yet.

Found 2026-12-20:
- Komikku v1.14.2 (latest) speaks only SyncYomi v1: whole library down, merge on the device, whole library up with `If-Match`. Request for v2: komikku#1884, open since 2026-09, no maintainer reply. SyncYomi (v1.9.1) marks v1 deprecated and plans to remove it in 2.0. TachiyomiSY already has v2 in preview.
- Komikku WebDAV sync (since v1.13.6): one file `<url>/<folder>/backup.proto`, GET with `If-None-Match`, the same merge, PUT with `If-Match`. Open bugs: #2042 (Apache mod_deflate ETag makes every upload fail silently), #1948 (source settings reverted).
- Komikku bug: library entries restored from a Backup never sync (`favorite_modified_at` NULL). Fixed in komikku#2110 on 2026-12-19, **not in v1.14.2 or preview r10821**: restoring a Backup into Komikku and syncing needs a build after that.
- Open Komikku SyncYomi bugs: #1828 (pulls not applied on big libraries; works with history/tracking off), #1832 (categories empty on a new device), #1306 (out of memory).

**2. Komikku features** (user asked 2026-12-20; one design each; not waiting on Sync)
- Saved searches in Browse (the "Saved filter presets" gap below; they travel in Backup field 600, so they'd sync)
- Feed tab: latest from several Sources or saved searches
- Merge one manga from several Sources into one entry
- Suggestions (similar titles) on a manga's page
- Edit manga info locally (title, description, cover)
- Library search with exclude and exact-phrase operators; hidden categories
- Reader: automatic webtoon detection; background colour matched to the page

## Parked (the user's "put a pin in it")

**All Trackers — parked 2026-12-01, don't build yet.** When resumed: manga Trackers (all Mihon ones, per Profile, reading auto-updates progress), anime lists, and movie Trackers Simkl + Trakt + TMDB with view and edit of watchlist/watched/ratings. Letterboxd skipped (no open API). Each needs OAuth client ids the user registers.

Windows/macOS beyond the installer plan, encryption, opening several Profiles at once, Tracker-tab manga sync, Trackers for local files, local items (name+link) in Backups, two-page spread, splitting wide double pages, novel highlights/notes/TTS, 

## Useful dev facts

- Tests against the real backup: `INKREEL_TEST_BACKUP=<your Mihon backup>.tachibk cargo test`
- Runner smoke: `INKREEL_SUWAYOMI_JAR=<jar> cargo run -p inkreel-runner --example smoke -- <dir> [source url title]`
- Env overrides: `INKREEL_DATA_DIR`, `INKREEL_JAVA`, `INKREEL_SUWAYOMI_JAR`, `INKREEL_PDFIUM`, `INKREEL_AUTOPILOT`.
- PDFium network test: `cargo test -p inkreel -- --ignored pdf`. `ICED_PRESENT_MODE` / `ICED_BACKEND` env vars pick iced's renderer settings.
- Demo data without anyone's history: `cargo run -p tachibk --example demo_backup -- demo.tachibk http://127.0.0.1:8765`, covers via `python3 -I dev/demo-covers.py <dir>` + `python3 -m http.server 8765` in that dir. Autopilot `open` only works from the Library screen.
- `dev/tachibk.py` + `dev/compare.py`: Python backup decoder and diff (`python3 -I dev/compare.py a.tachibk b.tachibk`).
- Mihon Reading Mode flags: `viewer_flags & 7` → 1 LTR, 2 RTL, 3 vertical, 4 webtoon, 5 continuous.
- Machine: Fedora 45, KDE Wayland, Java 25, Rust 1.99.1, WebKitGTK 2.54 (4.1 + 6.0) installed.
