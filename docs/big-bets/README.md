# Big-bets jobs: where everything stands

Six jobs were worked on in one Claude Code cloud session (23 to 28 December 2026). Each lives on its own
branch, cut from `library-search`. None is merged into `main`, and none reached its full goal.
This file is the same on every job branch. Next to it:

- `STATUS.md`: this branch's job. What works, every measured number and how it was measured, what doesn't work, what's next.
- `BRIEF.md`: the full goal the job was aiming at, and how it should be measured.
- `evidence/`: small scripts, logs and score files from the runs.

| Branch | Job | One-line state |
|---|---|---|
| `big-bets/job-01` | Manga translator (Japanese to English, lettered into the page) | Works on test pages. Claude's translation beat the official English in a blind check judged by another Claude (0 serious errors in 110 lines against 6). Sound effects weak (10 of 26). No whole-volume run. The small local model is not good enough yet (about 10 serious errors per 100 lines untuned); fine-tune pending on a GPU. See `local-model/` on that branch. |
| `big-bets/job-03` | Small extension engine replacing bundled Suwayomi | 24 MB against 183 MB. The real app browsed, searched and read MangaDex on it. Same results as the stock classes on 624 of 633 extensions tested. Behind `INKREEL_ENGINE=slim`; stock stays the default. Install, downloads, Library Update and restore untested on it. |
| `big-bets/job-04` | Windows and macOS | Ran on GitHub's real machines on 28 December (run 52400770285). Real Windows: 149 of 149 tests, 198 MB installer installs, updates over itself and uninstalls, app reads CBZ and PDF, engine starts and stops with real Java; novels do not open there yet. Real Apple-chip Mac: 148 of 148 tests, .app and 237 MB disk image, app driven including a novel. Intel Mac run never finished. Nothing is signed. |
| `big-bets/job-06` | Comics read aloud for blind readers | N reads a page, `.` and `,` step panels. Independent check on 8 fresh pages: order right 8 of 8; listener questions 8 of 8 on words, 2 of 8 on the picture, 1 of 8 on who speaks. About 90 s a page. No screen-reader support from iced. |
| `big-bets/job-07` | Smaller comic files | The new lines-plus-dots format failed its gate (12% bigger than AVIF). Fallback works: `inkreel repack` / `inkreel restore`, lossless JPEG to JPEG XL, 24% smaller on a 209-page volume, restore byte for byte, but pages open 28% slower. No UI. |
| `big-bets/job-08` | Private sync between copies of Inkreel | Settings, Sync: encrypted shared folder, syncs on Profile open and close. 1,000,000 simulated fault schedules: no divergence, no lost change. Komikku bridge exists but is off: never tested against real Komikku. |

Jobs 2 (audiobooks), 5 (pure-Rust Japanese book engine) and 9 (Japanese teacher) were never started.

## Decisions waiting on the owner

1. Job 7: is 24% smaller worth 28% slower page opening (button in the app, or stay command-line)? Stop the lines-plus-dots format?
2. Job 3: approve bundling a 41 MB trimmed Java runtime; confirm MangaDex filters work in v1.3.0; one timing run on an idle laptop.
3. Job 6: picture descriptions from a local model (weak today) or an opt-in paid service?
4. Job 8: review `docs/sync-design.md`; supply a real Komikku backup and a phone with a recent Komikku build; decide whether to offer Komikku the tie fix (nothing was sent).
5. Job 4: signing accounts (Apple; SignPath or Azure for Windows); whether to bundle a sans-serif font (the Mac shows a monospace face today); try the two unsigned installers on a real PC and Mac.
6. Job 1: run the fine-tune (`local-model/README.md`); find a human Japanese reader to judge quality.

## Not in git on purpose

This repository is public, so these were left out and sent to the owner as files instead:

- Pages, line pairs and held-out lines taken from the test manga, *Give My Regards to Black Jack* by Shuho Sato
  (free to adapt with credit, terms at https://densho810.com/free/, which ask for an email to the rights holder
  within a month of publishing anything made from it). The 5,176 training pairs are in `inkreel-local-translator.tar.gz`.
- Result pages with screenshots (private Claude artifacts), model weights, build outputs.

## Rules the jobs followed (keep following them)

- Apache-2.0 project: no GPL or AGPL linking, no non-commercial weights or voices. Outside programs (cjxl, spd-say) are run as separate programs.
- Measure on pages or data set aside before the work and never tuned on. Say which judgments were not blind.
- Nothing that helps spread pirated work.
- One branch per job; nothing merged into `main` without the owner.
