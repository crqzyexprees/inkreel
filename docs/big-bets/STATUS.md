# Job 01 — manga translator — STATUS (round 2 on top, round 1 below)

**Usage note (user, 2026-12-30).** "For translating manga you have legally obtained, for personal reading. Don't share
translated pages without the rights holder's permission." Shown in the reader (a bar under the top bar the first time
a translated copy opens in a Profile, until OK; and as the English button's tooltip), printed by the helper on every
run, and in both READMEs (`tools/inkreel-translate/README.md` "Use", `docs/big-bets/local-model/README.md`). The model
download screen doesn't exist yet: when it's built, the note goes above its Download button (`pages::TRANSLATION_NOTICE`).
The helper's `--out` is gone: a translated copy goes only into the Profile's folder. Translation stays Local Library only
(never a chapter from a Source). `--backend service` (opt-in) now takes any online model (user, 2026-12-30: "if we are going to give api why not give any
api"): `--api anthropic` (official SDK, fallbacks on) or `--api openai` (any chat-completions service or local server,
`--api-url`, `--model`, `--api-key-env`). Both checked against stand-in servers only; never run against a real API.

Branch `big-bets/job-01` (worktree `/home/user/repo/.claude/worktrees/agent-a54799707405d03f4`), not pushed.
Result page: `big-bets/jobs/01/page/index.html`.

## ROUND 2 (23 Dec, 16:04-16:5x UTC)

### For the local-model job (owner decision: local small model default, service opt-in)
- **Scoring file: `big-bets/jobs/01/heldout-vol2-lines-ja-ours-official.json`** — 123 held-out places (119 scorable): page, id, kind, box,
  `ja_ocr`, `ja_checked` (7 OCR errors corrected), `ours_en`, `official_en` (typed from the pictures by Claude; 7 rows flagged `pairing_unsure`).
  Made by `heldout_run/official_lines.py`. Do not tune on volume 2 if it is to stay held-out.
- **Plug-in point** (commit aca14cc): `--backend local` is the default. `--translator "<cmd>"` or `INKREEL_TRANSLATE_LOCAL`; the helper starts
  the program once, writes one JSON request per line to stdin, reads one JSON reply per line from stdout. Same request/reply for
  `manual` and `service`. Contract in `tools/inkreel-translate/README.md` ("Translator plug-in") and `examples/echo_translator.py`.
  Request: series, names, terms, voices, notes, sfx, context (up to 30 earlier ja/en pairs), page, lines[{id, kind, ja}].
  Reply: {"lines": {"<id>": "<English>"}}; "=" = leave as drawn. Tested only with the echo stand-in (dev vol 1 pages 6, 7, 13).

### 1. Tests
`CARGO_TARGET_DIR=$J/target cargo test --release -j2 -p inkreel` (only crate touched): **61 passed, 0 failed, 2 ignored**, including
`pages::tests::translation_is_found_by_fingerprint_and_stays_in_its_folder`. Build 13m50s. Log: `test.log`. (Debug test build abandoned: too slow here.)

### 2. Sound-effect finder (`faint_candidates` + OCR confidence, in `find_regions`)
Idea: keep the detector's half-believed boxes (score .08-.4) only if the OCR then reads short kana there with confidence >= .6.
Calibrated on dev vol 1 page 13 only (real .75-.95, rubbish .42-.53).
- Held-out 20 pages (`python faint_add.py heldout_locked/heldout-vol2-p11-30.cbz heldout_run/w`, log `heldout_run/faint.log`):
  13 places added: 11 real, 2 wrong (window, drip bag). Sound effects found 3 -> **10 of 26** (by-eye key; round 1's "about 25" recounted as 26).
  Tiny balloons: +3 "ハァ" on page 0 (6 -> 9 of ~14), +1 "ひくっ". Leftover balloons ~13 -> ~9 of ~131.
- Fresh 12 pages, vol 2 PDF pages 31-42 (`fresh_locked/`, never viewed before the finder was frozen;
  `python timed.py $PY read fresh_locked/fresh-vol2-p31-42.cbz --work fresh_run/w --threads 2`): **7 of 15** sound effects found
  (4 by the new path, 3 by the old path); 4 wrong places from the new path (clock numeral etc.), plus 2 neckties and 1 sign marked
  as sound effects by the OLD path (kana-only rule). 970 s wall, 385 s CPU, peak memory 1042 MB (81 s/page wall at load ~27).
- Post-hoc, NOT a measured result: confidence >= .7 would drop 5 of the 6 wrong places and none of the 15 right ones. Default set to .7
  in the code after the measurement; needs new pages to confirm.
- Automatic answer key (`key_sfx.py`, official-vs-Japanese pixel difference): FAILED. Separate scans; 158-251 "changed places" on 20 pages
  incl. textless pages. Not used.
- Held-out re-rendered with the frozen round-1 lines + 13 new hand lines: `heldout_run/data2`. Automatic facts: 132 places lettered
  (8 as sound effects), 4 overflow flags (rotated words in tiny balloons, look fine by eye on pages 0 and 16), 1 small, 0 px changed outside.
  Only pages 0 and 16 were looked at by eye this round.

### 3. Tiny balloons
Covered by the same finder: page 0 went 6 -> 9 of ~14; 6 earlier overflow flags cleared by using "Hah" (rotated). 5 still missed.

### 4. Whole volume
NOT FINISHED. `whole/blackjack-vol2-ja.cbz` (199 pages, 324 MB). `python3 timed.py $PY read whole/blackjack-vol2-ja.cbz --work whole/w --threads 2`
(+ two more copies with `--pages 70-129` and `130-198`), started 16:29:20, stopped by me 16:45: **23 of 199 pages**, mean 92.9 s/page
(max 242 s) at load 18-27 -> about 2 hours per volume at this pace (3 copies). Peak memory of the read step: 1042 MB (measured on the 12 fresh pages).
Mechanical end-to-end on those 23 pages with the echo stand-in (placeholder words, NOT a translation):
translate 1 s; render 38 s wall / 13 s CPU, peak 212 MB, 140 places lettered, 0 px changed outside; copy in `whole/data`. Book file unchanged.
Bug found and fixed: translate crashed on pages not yet read.
No Agent tool in this session: translation by subagents standing in for the service was NOT possible.

### 5. Blind judge
NOT RUN (no Agent tool). Pack ready: `blind/INSTRUCTIONS.txt` + `blind/pages/NN-{ja,A,B}.jpg` (18 pages, ours = round-2 render, official,
random order per page); key in `blind_key/key.json` (do not give to the judge).

### Still untested
Service backend (no API key); any real local model through the plug-in; whole volume; blind judging.

### Next
1. Coordinator: run the blind judge on `blind/`. 2. Plug the tuned local model in and score on the scoring file.
3. Confirm the .7 setting and a not-text filter on new pages; go after big brush-drawn effects (16 of 26 still missed).
4. Whole volume on a quiet machine.

---
# ROUND 1

## Done
- `tools/inkreel-translate/inkreel_translate.py`: CBZ/folder -> translated copy at
  `<Inkreel data>/profiles/<id>/translations/<book fingerprint>/en/` (+ manifest.json). Book opened read-only.
  Steps `read | translate | render | check | all`; series memory JSON (names, terms, voices, notes, sfx);
  second-pass check sheets (Japanese numbered | English) + automatic facts; sound-effect lettering (rotated, Bangers).
- Reader hook: `app/src/pages.rs` `Translation`, `app/src/screens/reader.rs` toggle (key T, "English ✓" chip),
  autopilot command `translation`. Unit test `translation_is_found_by_fingerprint_and_stays_in_its_folder`.
- Held-out set locked: vol 2 PDF pages 11-30 (`heldout_locked/`), never viewed before the pipeline ran; lines frozen
  (`heldout_run/frozen.sha256`, 15:47:43 UTC) before the official English was opened.

## Who translated
Claude Fable 5.2 in this session, by hand, standing in for an AI service (`--backend manual`).
`--backend claude` (Anthropic API) is written with plain urllib and was NEVER RUN (no key). No local model was run.
Cost estimate (not measured) for 209 pages, 2 passes with page pictures: ~1.8M tokens in, ~0.13M out ->
Opus 5.6 ~$10, Sonnet 5.6 ~$5, Haiku 5.5 ~$0.25 at list price; half in batches; thinking tokens extra.

## Measured (20 held-out pages, vol 2)
Commands (from big-bets/jobs/01, `PY="../../work/translate/venv/bin/python -u <worktree>/tools/inkreel-translate/inkreel_translate.py"`,
`INKREEL_TRANSLATE_ASSETS=$PWD/assets`, `V=heldout_locked/heldout-vol2-p11-30.cbz`):

    $PY read $V --work heldout_run/w --threads 2
    python3 heldout_run/first_pass.py                      # my English lines -> lines.json
    $PY translate $V --work heldout_run/w --memory memory/black-jack.json
    $PY render $V --work heldout_run/w --memory memory/black-jack.json --data heldout_run/data --engine "manual: Claude Fable 5.2 standing in"

- Time: read 18.7 s/page mean (373 s total, 2 threads, load 10-22); erase+letter 1.07 s/page. Translation time not timed.
- Places found: 123 (118 bubbles/captions lettered, 3 sound effects, 2 signs skipped on purpose).
- Serious meaning errors (judge = me, same model, NOT blind, saw Japanese picture + both English):
  first pass 1/121 (800 vs 860 yen, an OCR error) + 2 sound effects left as-is; after second pass 0/121.
  Official edition by same judge: 2 of ~130 (plus yen->dollar conversions, a choice not an error).
- Second pass: 3 fixes (860 yen; two heartbeat sound effects read as "しかし").
- Memory check: 3 flags, all false alarms (pronoun for a name).
- Leftover Japanese (by eye): ~13 of ~131 balloons (12 tiny "ハァ" on page 0, 1 "ひくっ"), ~22 of ~25 sound effects, 1 label.
- Sound effects found: 3 of ~25 (12%).
- Overflow: run 1 (commit 6286f80) 19 of 118 bubbles fell back to outside-shape lettering, >=5 visibly over the outline.
  Run 2 (commit 821a4f4, fix built on vol 1 dev pages 6,7,12,13,24: fallback 6 -> 0 of 33) with the same frozen lines:
  1 fallback, 3 overflow flags (tiny balloons, page 0), 1 small. Run-1 output kept in `heldout_run/data_run1`, `sheets_run1`.
  Only pages 0, 7, 16 of run 2 were looked at by eye.
- Art changed outside lettering: 0 px (both runs).

## Reader toggle
- `CARGO_TARGET_DIR=$J/target cargo build --release -j2 -p inkreel`: Finished in 25m 49s (source = 6286f80; later commit only removes an unused method, not rebuilt).
- Driven once: `INKREEL_DATA_DIR=$J/drive/data INKREEL_AUTOPILOT=$J/drive/script.txt WGPU_BACKEND=vulkan xvfb-run -a -s "-screen 0 1400x900x24" $J/target/release/inkreel`
  -> `drive/english.png` (English page, chip "English ✓") and `drive/japanese.png` (book's own page after `translation`). Exit 0.
- Unit test in pages.rs NOT run (`cargo test -p inkreel translation_is_found`); existing test suite NOT re-run. Do this first next round.

## Not done
Whole-volume run; memory use; blind judge; Koharu comparison; local translation model; API backend run;
sound-effect finding (the zoom pass found 0 of 5 known on vol 1, left off by default); Rust helper (this is a Python trial).

## Next
1. Sound effects: a detector that finds drawn sounds (the current one misses ~88%).
2. Run a whole volume; measure memory and time on an idle machine.
3. Run the API backend (official SDK) and one local model on the same 20 pages; blind judge.
4. Small balloons (page 0) and remaining detector misses.

## Needs the owner
- API key + decision service vs local-only.
- A Japanese reader to judge blind.
- If pages get published: email to the rights holder (densho810.com terms) within a month. Credit: "Give My Regards to Black Jack" / SHUHO SATO.
