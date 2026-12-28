# Job 06 — comics that blind readers can hear — STATUS (round 2 on top, round 1 below)

Branch `big-bets/job-06`, not pushed. Last commit: 36da60b Job 6: independent blind-pack numbers recorded in STATUS and the result page (state lives outside the repo). Page: `big-bets/jobs/06/page/index.html` (`python3 gen_page.py`, text in `results.json`).

## INDEPENDENT CHECK (run by the coordinator after round 2; these replace the non-blind numbers below where they overlap)
8 new pages (1 4 6 7 9 11 15 18). Fresh marker wrote `blind/key.json` (9 lines flagged unsure); fresh listener wrote `answers.json`; coordinator graded.
`python3 score_blind.py blind/key.json blind_key/local_narration.json`:
- Order: all lines in order on **8/8** pages; line pairs **133/133**.
- Speaker: named 8/44, **right 3/44** (5 of the 8 names wrong).
- Panels: **47 found vs key 40 = over-split** (round-2 cutting cuts too much on new pages); count right on 3/8 pages.
- Listener: **11/24** right: words 8/8, picture 2/8, who is speaking 1/8; 9 "can't tell", 4 wrong (bus stop called a sidewalk, bowing called head in hands, two wrong speakers).

## ROUND 2 (23 Dec, 17:44-18:20 UTC)

1. **Speaker naming** (`tools/inkreel-narrate/inkreel_narrate.py --faces models/face/yunet.onnx --cast cast-blackjack.json --encoder <SmolVLM folder>`, `make_cast.py`):
   YuNet faces (MIT) -> nearest face to the balloon in the same panel -> name by nearest cast-sheet face (SmolVLM picture encoder, mean-centred).
   Cast sheet: 12 faces from pages 2,3,5,8,10 (`dev/cast_faces.json`). Test pages 14,17,19 with round 1's key (`python3 spk_dev.py`):
   **3 of 22 lines named, 3 right** (first try: 3 named, 1 right; the method was changed once after that, so NOT held out). Tails not used.
   On the 8 new pages: 8 of 45 speech lines named, 10 faces found; correctness unknown until the blind pack is run.
2. **Panels**: cuts at leaning / balloon-crossed borders, sliver removal. On the 8 round-1 pages (tuned on them): count right on 4/8 pages
   (46 vs key 47; round 1: 2/8, 41), same-panel pairs 210/216 (was 205), order still 6/8 pages, pairs 181/184. `python3 score.py dev/r2final/narration.json`.
3. **Independent check: pack prepared here, run by the coordinator (see top).** `blind/` = 8 new pages
   (indexes 1 4 6 7 9 11 15 18, `heldout2/PREREGISTERED.txt`, never viewed by this job) with numbered balloons, `lines.txt`,
   `INSTRUCTIONS_marker.txt`, `INSTRUCTIONS_listener.txt`, `spoken_local.txt`. `blind_key/` = helper output + README.
   Score: `python3 score_blind.py blind/key.json blind_key/local_narration.json`. Rebuild pack: `python3 make_blind.py`.
4. **Spoken screens** (`app/src/spoken.rs`): F8 on/off (or INKREEL_SPOKEN_SCREENS=1), Ctrl+1..7 tabs, Up/Down/Enter over the Local list
   (tabs list elsewhere), F1 repeat, screen name spoken on change, toasts sent to speech. Autopilot `spoken-key`.
   Driven: `drive2/script.txt` -> exit 0, `drive2/spoken.log` 14 utterances in order (F8, Ctrl+3, add book, Down, Enter, reader, 3 panel steps, Escape, Ctrl+7, Down, Down, Enter).
   Not covered: Profiles (name only, on purpose: ADR 0003), Library, Browse, Settings, dialogs, text fields. A toast can be cut off by the next announcement.
5. **Time**: new pages: 753 s wall / 673 s CPU for 8 pages, 47 panels (describe 721 s, faces 17 s) = 90 s/page, 15 s/panel wall
   (round 1: 111 s/page, 22 s/panel), CPU/panel unchanged (14 s). One panel profiled: picture+prompt 7.1 CPU-s (encoder alone ~5 s wall),
   12 words 5.6 CPU-s; processor 0.1 s. max_new_tokens 48->28 made no difference. Peak 5.25 GB in that run (model loaded twice); fixed after, 3316 MB on page 19 (dev/r2once).
   Not tried: quantised/llama.cpp build of the model, smaller picture, 256M model.
6. **Licences at upstream** (copies in `lic/`): speechd README: server GPLv2, spd-say GPLv2+, C client LGPL-2.1+, socket protocol meant to stop GPL carrying over;
   espeak-ng GPLv3+; SmolVLM-500M-Instruct Apache-2.0 (datasets The Cauldron, Docmatix not read); YuNet MIT (opencv_zoo).
7. Release build 12m24s. Tests: see end of this section.

### Next
Fix over-splitting of panels. Speaker: a detector for drawn faces/bodies (train on Manga109-s), tails, off-panel speakers. Speak SSIP to the
speechd socket directly. Spoken screens for Library/Browse/Settings/dialogs. llama.cpp build of the describer.

### Needs the owner
Decision on descriptions (local vs opt-in service); a blind tester + desktop with sound and Orca; Manga109-s request and maybe a rented GPU.

Tests: `cargo test --release -j2 -p inkreel` on the round-2 code -> 62 passed, 0 failed, 2 ignored (`test.log`). Spoken screens have no unit test, only the scripted run.

---
# ROUND 1 (17:05-17:45 UTC)

Branch `big-bets/job-06` (worktree /home/user/repo/.claude/worktrees/agent-ae9dae16ad5cfe87d), not pushed. Includes a merge of `big-bets/job-01`.
Last commit: 68fcaea Reader narration: keep app Cargo.toml serde; job 6 round 1 state. Result page: `big-bets/jobs/06/page/index.html` (made by `gen_page.py` from `results.json`).

## Done
- App: `app/src/speech.rs` (narration file reader + speaking through `spd-say` or `INKREEL_SPEAK`), reader keys N / . / , and the
  spoken words in large type at the foot of the page (`app/src/screens/reader.rs`), autopilot commands `narrate`, `narrate-next`, `narrate-prev`.
  Narration lives at `<profile>/narrations/<book fingerprint>/narration.json` (format in `tools/inkreel-narrate/README.md`).
- Helper `tools/inkreel-narrate/inkreel_narrate.py`: panels (white flood fill + cuts at thin ruled lines), reading order, lines into panels
  (lines come from job 1's read step), optional one-sentence descriptions by SmolVLM-500M-Instruct (Apache-2.0) on CPU. Speaker: not attempted.
- Release build: `CARGO_TARGET_DIR=$J/target cargo build --release -j2 -p inkreel` finished in 14m49s (first try died: disk full).
- Driven in the real app: `INKREEL_SPEAK=$J/drive/speak.sh INKREEL_DATA_DIR=$J/drive/data INKREEL_AUTOPILOT=$J/drive/script.txt WGPU_BACKEND=vulkan xvfb-run -a -s "-screen 0 1400x900x24" $J/target/release/inkreel`
  -> exit 0, 5 screenshots in `drive/`, 12 utterances in `drive/spoken.log` in the right order, incl. page turn forward and back.

## Measured (8 held-out pages: job 1's heldout-vol2-p11-30 indexes 2 3 5 8 10 14 17 19; see heldout/PREREGISTERED.txt)
Helper developed on 7 pages of vol 1 (`dev/`), frozen (sha in PREREGISTERED.txt) before held-out pages were viewed. One change after freezing and
before any held-out output existed: descriptions from one 512 px view instead of tiles (speed; the tiled run had not finished page 1 after 5 min).
Key = `heldout/ceiling/narration.json` (`heldout/ceiling/make.py`), written by Claude from the pictures before seeing the helper's output.
- `python3 score.py heldout/local/narration.json`: pages with all lines in order 6/8; line pairs 180/184; next line right 39/46;
  speaker named 0/54; panels 41 found vs 47 (count right on 2/8 pages); lines grouped into panels as in key 205/216 pairs.
- Descriptions (judge = Claude, not blind, `heldout/desc_judgement.json`): 15 right, 16 partly, 10 wrong of 41.
- Listener test (`heldout/listen/`): 24 questions by Claude; a fresh Claude session per condition got only the spoken text.
  Local: 11 right, 8 half, 5 none. Ceiling: 24/24. Graded by Claude, not blind; questions and ceiling text share an author.
- Time: panels+order 0.08 s/page; describe 887 s wall / 560 s CPU for 8 pages (111 s/page wall, 70 CPU-s), peak 3307 MB, 2 threads, load ~16.
- Words of the lines are job 1's English (not re-measured here).

## Not done / not verified
Speaker naming; Orca (iced 0.14 has no screen-reader support: 0 accesskit crates in Cargo.lock); CoMix/Manga109; scene search; export;
real `spd-say` audio (no sound device: `spd-say -w` hangs here); upstream licence texts (only Debian copyright files + HF licence tag read);
unit tests: `cargo test --release -j2 -p inkreel` -> 62 passed, 0 failed, 2 ignored (incl. the new speech::tests::narration_is_read_in_panel_order_with_speakers), log `test.log`.

## Next
1. Speaker: character/face boxes + balloon tails; try a permissively licensed detector, score on these pages then Manga109-s.
2. Make the app's own screens speak (AccessKit in iced, or self-voicing menus). 3. Better panels (shared borders).
4. Bigger or tuned local describer; second title; whole volume. 5. Independent key and blind grading.

## Needs the owner
Decision on descriptions (wait for local vs opt-in service); a blind tester; a desktop with sound + Orca; go-ahead for the screens work.
Note: installed system packages speech-dispatcher + espeak-ng in this container (apt) to make the sample recording.
