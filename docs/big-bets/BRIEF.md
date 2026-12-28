# 8. Private sync that never loses your place

## Goal
Read on one computer and carry on exactly where you stopped on another. No account and no server: it uses any shared folder or a direct connection, and nobody but the reader can open the data. It also works with a phone running Komikku.

## Worth
About $500,000 of engineering: two specialists for a year at $250,000 each. Mihon's request for sync is still open, and so is SyncYomi's for encryption, since February 2024.

## What we already know (23 December 2026)
- Komikku's merge keeps the local copy when versions tie, so two devices that each change the same chapter once offline never agree. In a simplified model of that rule, 72.6% of 100,000 random, edit-heavy schedules still disagreed after everyone had synced three times. A newest-edit rule left none. Those schedules are far busier than real use, and the app itself wasn't run.
- Loro, Automerge and iroh are ready-made parts. No comic reader was found using them.
- `docs/PROGRESS.md` has the fields Komikku's file needs and its open sync bugs. Sync was put on hold on 20 December, so confirm with the owner that it is back on.

## How it is measured
- Millions of simulated schedules with crashes, wrong clocks, half-written and out-of-date files: every device ends up the same, and no newer change is lost.
- Two real copies of Inkreel, and a real Komikku build in an Android emulator, over WebDAV, with a library of 10,000 manga.
- The shared files give nothing away to someone who has them all, hidden Profiles included. Publish the design for review.
- Time and data for a normal sync.

## Where it lives
`crates/core/src/backup.rs:39` only ever adds, so sync needs its own merge. `crates/tachibk` drops the version fields today. Each Profile syncs separately (ADR 0003).

## Hardest part
The bridge to Komikku. Its file isn't encrypted and its tie rule stays, so the full promise holds between copies of Inkreel; say so plainly in the app. Offer Komikku the fix, after asking the owner.

## Ground rules for every Inkreel job
- Read `README.md`, `GLOSSARY.md`, `docs/PROGRESS.md` and `docs/adr/` first. If a `library-search` branch is on GitHub, start from it; otherwise start from `main`.
- Inkreel is Apache-2.0: no GPL or AGPL code or models, and no weights limited to non-commercial use (ADR 0004). Record the licence of every model and dataset.
- The app stays light, offline and private. Large models are optional downloads, checked by SHA-256 the way PDFium is. Never change a reader's own files. Never reveal that a hidden Profile exists (ADR 0003).
- For a reader's own files, openly licensed works and rights holders. Nothing that spreads pirated work or breaks copy protection.
- Work on a branch, keep the existing tests passing, and drive the real app with `app/src/autopilot.rs` (screenshots included) before calling anything done.
- Report scores exactly as measured, with what they were compared against. Made-up data is for finding bugs, never the score.
