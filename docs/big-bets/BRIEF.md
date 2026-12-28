# 6. Comics that blind readers can hear

## Goal
Inkreel reads a comic aloud properly: panels in order, who is speaking, what they say, and a short description of what is drawn, all worked out on the reader's computer. It works with the Orca screen reader and by keyboard alone. The same page data lets anyone find a scene by what is said or drawn. Publishers can export an accessible edition. The file format is open.

## Worth
By hand, about 5 minutes a page at $30 an hour is about $475 a volume, or about $500,000 for every 1,000 volumes. The body that maintains Europe's accessible-publishing tools wrote in 2022 that there were "no methods, tools or standard formats for accessible comics" (https://www.edrlab.org/?p=11436).

## What we already know
- Naming the speaker is the unsolved part. On the CoMix benchmark (2024), the Magi model found the right speaker 27.9% of the time and simply picking the nearest character did better, at 38.4%. On manga alone results are higher: 57.2% for Magi on CoMix's manga, and over 75% published on Manga109Dialog. Magi v3 is non-commercial.
- Reading the text is close to solved: CharSpot-small gets 92.4% of manga text boxes exactly right with 11 million parameters. Its weights are Apache-2.0, but some training data was non-commercial, so settle that before shipping it.
- Manga109-s (87 volumes) allows commercial use of trained models, with credit.

## How it is measured
- Panel order, speaker and character naming on whole titles the agents never see, from CoMix and Manga109-s. Goal: at least twice the best published speaker score on CoMix (38.4%), and better than the 75% on Manga109Dialog.
- 1,000 written scene searches: is the right page in the first five results?
- Descriptions checked against the picture for things that aren't there, and for spoilers.
- Every screen of Inkreel usable with Orca and a keyboard, checked by script. Then ask blind readers to try it, through the owner.

## Where it lives
A small data file per book, kept in Inkreel's own data. `app/src/books/mod.rs:84`, `crates/core/src/schema.rs:237`, `app/src/library_search.rs:42`; SQLite's full-text search is compiled in and unused. The main interface has no screen-reader support today.

## Hardest part
Following a character across chapters and art styles. Some training probably needs a graphics card; say early if so, and what it costs.

## Ground rules for every Inkreel job
- Read `README.md`, `GLOSSARY.md`, `docs/PROGRESS.md` and `docs/adr/` first. If a `library-search` branch is on GitHub, start from it; otherwise start from `main`.
- Inkreel is Apache-2.0: no GPL or AGPL code or models, and no weights limited to non-commercial use (ADR 0004). Record the licence of every model and dataset.
- The app stays light, offline and private. Large models are optional downloads, checked by SHA-256 the way PDFium is. Never change a reader's own files. Never reveal that a hidden Profile exists (ADR 0003).
- For a reader's own files, openly licensed works and rights holders. Nothing that spreads pirated work or breaks copy protection.
- Work on a branch, keep the existing tests passing, and drive the real app with `app/src/autopilot.rs` (screenshots included) before calling anything done.
- Report scores exactly as measured, with what they were compared against. Made-up data is for finding bugs, never the score.
