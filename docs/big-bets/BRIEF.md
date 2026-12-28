# 3. A small extension engine to replace the 183 MB one

## Goal
Replace the bundled Suwayomi server with Inkreel's own engine for the same, unmodified Mihon extensions: about 24 MB instead of 183 MB, about 80 MB of memory instead of about 380 MB, and quicker to start. Then ship it as the default.

## Worth
Every start of the app, on every computer. The project's own research put this at about 32-49 developer days and parked it. The engine and its Java runtime are about 94% of the 221 MB download today.

## What we already know (trial, 23 December 2026; same machine, same JDK 21, machine busy)
| | Today's engine | Trial engine |
|---|---|---|
| Program size | 183 MB | 24 MB |
| Ready | 6.8-9.7 s | 0.9-1.2 s |
| Memory when idle | 356-426 MB | 77 MB |

- Those start times come from a busy shared server; the project's own notes give 1.5-2 s for today's engine on the owner's laptop. Compare again on an idle machine.
- The trial engine had MangaDex loaded and answered live browse and search calls; today's engine had no extension loaded, with its built-in browser off.
- With the network blocked, 1,729 of 1,733 extensions in the Keiyoushi index loaded and listed their sources and filters. The other four fail the same way with the full jar in the same host. Pages, images, settings and site checks were not tested.
- The index now carries a ready-made JVM jar beside each APK, so the dex-to-jar step is unnecessary for current extensions. `docs/research/slim-extension-runner.md` predates this.
- A Java runtime cut with jlink was 56 MB on disk (41 MB without the desktop module).

## How it is measured
- Feed both engines the same pages and compare every request and result field for field: browse, search, filters, details, chapters, pages, images, settings. Use pages generated to fit each extension, plus answers recorded once from authorised sources such as MangaDex. Target: identical on every extension that works today. The trial's comparison was shallow (300 of 300 matched, but only 21 parsed any items), so pages that fit are the point.
- Memory under 130 MB with 22 extensions loaded.
- Ship only the engine: no repository and no converted extensions.
- Size, start time and memory, measured on an idle machine against the shipped v1.3.0 AppImage.
- Profiles, settings files and backups made with the old engine still work.

## Where it lives
`crates/runner/src/api.rs:110-448` (no trait yet, so make one first), `crates/runner/src/process.rs:38`, `crates/runner/src/phone_settings.rs` (settings file format), `packaging/appimage/`. ADR 0001: extensions are never rewritten. ADR 0002: Rust owns all the data, the engine is stateless. Suwayomi files reused stay MPL-2.0 in their own module.

## Hardest part
The long tail: image unscrambling, the script engine, pages that open a browser view, and site checks that need a person. Send those to the system web view, as the research note proposes. A no-Java engine written in Rust was considered: extensions touch 3,378 library members and it would interpret code more slowly, so finish this first.

## Ground rules for every Inkreel job
- Read `README.md`, `GLOSSARY.md`, `docs/PROGRESS.md` and `docs/adr/` first. If a `library-search` branch is on GitHub, start from it; otherwise start from `main`.
- Inkreel is Apache-2.0: no GPL or AGPL code or models, and no weights limited to non-commercial use (ADR 0004). Record the licence of every model and dataset.
- The app stays light, offline and private. Large models are optional downloads, checked by SHA-256 the way PDFium is. Never change a reader's own files. Never reveal that a hidden Profile exists (ADR 0003).
- For a reader's own files, openly licensed works and rights holders. Nothing that spreads pirated work or breaks copy protection.
- Work on a branch, keep the existing tests passing, and drive the real app with `app/src/autopilot.rs` (screenshots included) before calling anything done.
- Report scores exactly as measured, with what they were compared against. Made-up data is for finding bugs, never the score.
