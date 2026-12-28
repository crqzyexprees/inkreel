# 4. Inkreel for Windows and Mac

## Goal
The same app, with every feature, as a one-click install on Windows 10/11 and on Apple and Intel Macs, updating itself, built and tested automatically with every release.

## Worth
About 15 times more people can use it. Among calibre's 2.86M active installs, 74.7% are on Windows, 18.9% on Mac and 6.4% on everything else; manga readers may split a little differently.

## What we already know
- Windows is closest. Paths, PDFium and `java.exe` are already handled. Missing: novels inside the window (an HWND child, ADR 0007), an installer, a replacement for Linux's parent-death signal (a job object), a replacement for a symlink, libarchive and dav1d builds, and Windows CI. CI is Ubuntu only today.
- Mac: no PDFium download is defined for it, and it needs signing and notarising.
- The Windows installer is on the parked list in `docs/PROGRESS.md`. Confirm with the owner that it is back on.

## How it is measured
- The autopilot script `dev/autopilot-e2e.txt` runs end to end on real Windows and Mac machines in CI: create a Profile from a backup, browse, read a CBZ, CBR, PDF and EPUB novel, download, close, reopen at the same place. Compare its screenshots with Linux.
- A clean machine installs, runs, updates from an older version and uninstalls, leaving the reader's books alone. No engine process survives closing the app.
- Start time, memory and scrolling no worse than Linux.

## Where it lives
`crates/runner/src/runtime.rs:28,94`, `crates/runner/src/process.rs:108`, `app/src/books/pdf.rs:24`, `crates/novel-reader/src/main.rs`, `app/src/app_update.rs`, `packaging/`, `.github/workflows/`.

## Needs from the owner
Signing accounts in the owner's name: SignPath is free for accepted open-source projects or Azure is about $10 a month for Windows, and Apple's developer programme is about $99 a year. Build everything unsigned first.

## Hardest part
Embedding the novel view on both systems, and processes that must always stop with the app. Job 3 makes the download much smaller, but this doesn't have to wait for it.

## Ground rules for every Inkreel job
- Read `README.md`, `GLOSSARY.md`, `docs/PROGRESS.md` and `docs/adr/` first. If a `library-search` branch is on GitHub, start from it; otherwise start from `main`.
- Inkreel is Apache-2.0: no GPL or AGPL code or models, and no weights limited to non-commercial use (ADR 0004). Record the licence of every model and dataset.
- The app stays light, offline and private. Large models are optional downloads, checked by SHA-256 the way PDFium is. Never change a reader's own files. Never reveal that a hidden Profile exists (ADR 0003).
- For a reader's own files, openly licensed works and rights holders. Nothing that spreads pirated work or breaks copy protection.
- Work on a branch, keep the existing tests passing, and drive the real app with `app/src/autopilot.rs` (screenshots included) before calling anything done.
- Report scores exactly as measured, with what they were compared against. Made-up data is for finding bugs, never the score.
