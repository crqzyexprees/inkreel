# 1. A translator that turns a manga volume into finished English overnight

## Goal
Open a Japanese volume in Inkreel, press one button, and by morning read it in English that looks professionally lettered: Japanese removed, art and dot shading repaired, English fitted to every bubble, sound effects redrawn, names and voices the same from volume 1 to volume 30. Rights holders can export the result as layered, editable pages. Once English is finished work, add more languages from the same master.

## Worth
Translators earn about $1,000-1,300 a volume and letterers about $3 a page, so about $1,700 a volume, or $1.7M for every 1,000 volumes. Japan publishes about 16,000 new volumes a year; English publishers manage roughly 1,200.

## What we already know (trial, 23 December 2026)
- One two-page spread was fully translated and lettered. Finding, reading, erasing and lettering took about 15 seconds a page on 3 slow CPU threads, not counting translation. That suggests about an hour of compute for 209 pages; no full volume has been run.
- The detector (`ogkalu/comic-text-and-bubble-detector`, Apache-2.0) found 11 of 11 bubbles and narration boxes but 0 of 5 drawn sound effects. Those were done by hand, as were two narrations and the translation itself.
- Reading errors matter: one dropped character (金, "money") made a line wrong. The check has to look at the picture, not only at the recognised text.
- Dot shading was repaired by copying tiles in phase with the surrounding dots.

## How it is measured
- *Give My Regards to Black Jack* by Shuho Sato is free to translate and adapt, and all 13 volumes are offered in both Japanese and official English (https://densho810.com/free/). In the trial, 33 of 35 page pairs lined up after an affine alignment. Use some volumes for development and lock the rest away from the agents doing the work.
- On the locked volumes: serious meaning errors per 100 lines, name and voice consistency, text overflowing bubbles, Japanese left behind, sound effects found, art changed outside the lettering.
- A blind comparison, page by page, against the official English edition and against Koharu. The target is to be preferred to Koharu clearly and to the official edition at least as often as not, with no more serious errors than the official edition.
- Total time and memory for a whole volume on an ordinary laptop, start to finish.
- Give credit to the author wherever pages appear. The terms ask for an email within a month of publishing; that is the owner's step.

## Compare with
Koharu (Rust, now MIT/Apache) already does local translation, bubble fitting and layered export. Its documentation describes no series memory and no quality scores. Check whether parts of it can be reused before writing anything. manga-image-translator and BallonsTranslator are GPL and can't be used.

## Where it lives
`app/src/books/mod.rs:60` (one `Book` type for every format), `app/src/pages.rs:62` (page loading), `app/src/screens/reader.rs:451,1543,1587`. Keep translations beside Inkreel's data, never in the book. Heavy models belong in a separate helper program, as `inkreel-novel` is (ADR 0007).

## Hardest part
Meaning. In a published study the best machine translation still made more serious errors (160) than the official translation (107). Whole-series memory, and a second reader that checks each finished page against the original picture, are where this is won. Decide openly whether translation runs on the laptop or through an AI service, and show the cost of each.

## Ground rules for every Inkreel job
- Read `README.md`, `GLOSSARY.md`, `docs/PROGRESS.md` and `docs/adr/` first. If a `library-search` branch is on GitHub, start from it; otherwise start from `main`.
- Inkreel is Apache-2.0: no GPL or AGPL code or models, and no weights limited to non-commercial use (ADR 0004). Record the licence of every model and dataset.
- The app stays light, offline and private. Large models are optional downloads, checked by SHA-256 the way PDFium is. Never change a reader's own files. Never reveal that a hidden Profile exists (ADR 0003).
- For a reader's own files, openly licensed works and rights holders. Nothing that spreads pirated work or breaks copy protection.
- Work on a branch, keep the existing tests passing, and drive the real app with `app/src/autopilot.rs` (screenshots included) before calling anything done.
- Report scores exactly as measured, with what they were compared against. Made-up data is for finding bugs, never the score.
