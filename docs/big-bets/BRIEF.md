# 7. A comic format that makes a library several times smaller

## Goal
Store a black-and-white page as what the artist made: clean lines plus the recipe for each area of dots. Pages become several times smaller than JPEG and stay sharp at any zoom. Inkreel converts a library in the background, keeps the originals until the reader says otherwise, and can turn any page back into an ordinary picture.

## Worth
About 4 times smaller than JPEG on real scans is the working estimate, so a 500 GB library becomes about 125 GB. Nobody has published a format that does this, as far as one search could find.

## What we already know (23 December 2026)
- On three synthetic pages, lines plus tone recipe took 246-283 KB a page: 6.7-8 times smaller than JPEG at quality 90, and 1.6-3.2 times smaller than AVIF, at 4 times the resolution. That is a best case, because the split was known instead of worked out. No real scan has been tested.
- Repacking JPEGs with JPEG XL, losing nothing, saves 23% today. It is the safe fallback and could ship first.

## How it is measured
- First, a gate: the openly licensed *Give My Regards to Black Jack* volumes (https://densho810.com/free/). If the gain over AVIF at equal quality is under 1.5 times, ship the lossless repacking and stop.
- Then: size at equal quality against JPEG, AVIF, WebP and JPEG XL on titles the agents never see; error in dot spacing and angle; blind side-by-side views at normal and 4 times zoom; time to open a page (goal: no slower than JPEG).
- Any page where the model isn't sure stays in a safe format. Nothing drawn may appear or vanish.

## Compare with
MangaJaNai upscales manga well but is non-commercial, so it can't ship in Inkreel. Manga109 is for academic use; Manga109-s allows trained models with credit.

## Where it lives
`app/src/books/archive.rs`, `app/src/pages.rs`, `app/src/downloads.rs`. Never change a reader's own files in place: write new ones, and only for books they choose.

## Hardest part
Real scans: skewed, blurred, with dots that already clash with the pixels, without inventing detail.

## Ground rules for every Inkreel job
- Read `README.md`, `GLOSSARY.md`, `docs/PROGRESS.md` and `docs/adr/` first. If a `library-search` branch is on GitHub, start from it; otherwise start from `main`.
- Inkreel is Apache-2.0: no GPL or AGPL code or models, and no weights limited to non-commercial use (ADR 0004). Record the licence of every model and dataset.
- The app stays light, offline and private. Large models are optional downloads, checked by SHA-256 the way PDFium is. Never change a reader's own files. Never reveal that a hidden Profile exists (ADR 0003).
- For a reader's own files, openly licensed works and rights holders. Nothing that spreads pirated work or breaks copy protection.
- Work on a branch, keep the existing tests passing, and drive the real app with `app/src/autopilot.rs` (screenshots included) before calling anything done.
- Report scores exactly as measured, with what they were compared against. Made-up data is for finding bugs, never the score.
