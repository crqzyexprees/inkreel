# Job 07 status (23 Dec 2026, round 1)
Branch `big-bets/job-07` in worktree /home/user/repo/.claude/worktrees/agent-a52ae3c49b526b76f.

## Result
GATE FAILED. Lines-plus-dot-recipe coder (dev/ldr-trial/ldr.py; state copy in jobs/07/py) on held-out real pages of
Give My Regards to Black Jack vol 1 (JA, 1414x2000 JPEG from 001bj.pdf, extracted with `pdfimages -all` to jobs/07/data/ja):
numbers in jobs/07/gate.json (made by `python3 py/mkpage.py` from py/held*.jsonl).
- Held-out set = pages 40,47,...,208 (25 planned). 12 finished before the run was stopped for CPU (machine load 20-33).
  Dev pages (tuned on): 20,24,28,33,60.
- Equal quality = same SSIM (skimage, full resolution, vs the source page) as the LDR output at inner AVIF q60.
- AVIF/LDR size ratio: see gate.json "ratio" (about 0.89 = LDR is bigger). Ceiling with free perfect dots ("oracle"): about 1.22.
- Commands: `cd jobs/07/py; python3 held.py 0 2 > held0.jsonl; python3 held.py 1 2 > held1.jsonl; python3 mkpage.py`

## Fallback (shipped on the branch)
app/src/books/repack.rs: `inkreel repack in.cbz out.cbz`, `inkreel restore in.cbz out.cbz`; JXL pages open in the reader
(app/src/pages.rs), "jxl" added to IMAGE_EXTS. Packing shells out to `cjxl` (libjxl-tools 0.7, BSD-3); verify and the way back
are pure Rust (jxl-oxide 0.12, MIT/Apache-2.0).
- Measured with libjxl tools on all 209 pages (py/cj.sh, log cj.log): 354,151,602 -> 270,023,835 bytes (23.8% smaller),
  209/209 bit-identical after djxl. 4m58s single thread on a loaded machine.
- End to end with the Inkreel binary: py/fallback.sh -> repack.json (see below for whether it ran).

## Next
- Button/background job in the app for chosen books; folders, CBR/CB7; cjxl as SHA-256-checked optional download; autopilot run with screenshots.
- Finish the other 13 held-out pages; try another title. LDR only worth revisiting with 600-1200 dpi masters.

## Needs the owner
- Stop LDR or supply high-resolution masters. - cjxl optional download vs built in.

## End-to-end run with the Inkreel binary (16:27 UTC) - DONE
`py/fallback.sh` -> repack.json: bj1.cbz 354,182,138 -> bj1.small.cbz 270,043,503 bytes (23.8% smaller); 209/209 pages converted and verified;
`restore` gave 209/209 pages byte-identical to the originals; sha256 of bj1.cbz unchanged. repack 232 s, restore 77 s (load ~30).
Not run: `cargo test -p inkreel` (the release build alone took 33 min on the shared machine), autopilot. Wart: restore prints "-31.2% smaller".
Result page: jobs/07/page/index.html

# Round 2 (23 Dec, ended 17:50 UTC) - fallback finished properly
- Fixed after the autopilot run showed "This chapter has no pages": `cbz_pages` (app/src/downloads.rs) now lists .jxl; covers use repack::load.
- Reader opens JXL via the rebuilt JPEG (faster than direct JXL decode: 207 vs 270 ms median, 209 pages, `inkreel page-time`).
- Restore message fixed. ADR docs/adr/0008-lossless-jpeg-xl-repacking.md holds the cjxl optional-download design (not built).
- Tests: `cargo test --release -j2 -p inkreel` 62 passed, 0 failed, 2 ignored; `cargo test --release -p inkreel-core local` 8 passed.
- Autopilot: jobs/07/ap/script.txt, shots in ap/shots (03-reader-page.png = repacked book open, "Page 1 of 209"). Binary used: jobs/07/inkreel-r2.
  `INKREEL_DATA_DIR=ap/data INKREEL_AUTOPILOT=ap/script.txt xvfb-run -a -s "-screen 0 1280x820x24" ./inkreel-r2`
- Page-open timing (time-pairs.log; 60 pages, 3 alternating runs, pages::decode at width 1400, load ~17 on 4 cores):
  JPEG medians 633/911/916 ms, JXL 1163/1236/1164 ms -> 1164 vs 911 = 28% slower. Goal "no slower than JPEG" NOT met. Redo on a quiet machine.
- Disk filled once during the test build (shared disk); removed data/jxl and bj1.back.cbz to recover (round-1 numbers are in repack.json, cj.log).
- Next: timing on a quiet machine; button/background job; cjxl download per ADR 0008; folders/CBR; finish the other 13 held-out pages only if LDR is ever revisited.
