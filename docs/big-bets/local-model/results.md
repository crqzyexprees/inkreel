# Small local JA->EN models on job 1's held-out pages — results (2026-12-23)

117 speech/caption lines, 20 pages of vol. 2 (PDF pp. 11-30) of "Give My Regards to Black Jack" / SHUHO SATO. Input = the Japanese
exactly as job 1's reader read it (so its reading errors are in every model's input; e.g. 860 yen arrives as 800).
chrF = sacrebleu corpus chrF2, lowercased, one reference (official English typed by eye by Claude). One reference and 117 lines:
differences under ~2 points mean nothing. Serious errors = meaning changed or lost (wrong person, wrong number, wrong name, opposite
sense, invented or dropped content, left in Japanese, refusal); judge = Claude Fable 5.2, NOT blind, text only, against job 1's
lines and the official ones. Pure noise lines and errors inherited from the reader are not counted.
Speed: the machine had load 22-34; each model ran on ONE thread. "CPU s/line" = process CPU time / 117 (load-independent);
wall s/line is what this loaded machine gave. An idle laptop with 2 threads was NOT measured; expect about the CPU figure or less.

| Model (all untuned) | Licence | Download | Peak RAM | CPU s/line (1 thread) | wall s/line here | chrF vs official | chrF vs job 1 (Claude) | serious errors /100 lines |
|---|---|---|---|---|---|---|---|---|
| Job 1 = Claude Fable 5.2 by hand, with picture + 2nd pass | service | - | - | - | - | 43.6 | - | 0 (0/121, job 1's own count; first pass 1/121) |
| Official edition | - | - | - | - | - | - | 43.6 | ~1.5 (2/~130, job 1's count) |
| CAT-Translate-0.8b Q4_K_M, own tokenizer, line only | MIT | 528 MB | 0.90 GB | 1.75 | 3.6 | 35.1 | 47.1 | 18.8 (22/117) |
| CAT-Translate-1.4b Q4_K_M, own tokenizer, line only | MIT | 931 MB | 1.51 GB | 3.17 | 8.4 | 33.0 | 46.9 | 18.8 (22/117) |
| **CAT-1.4b + names pre-pass and tidy post-pass (round 2)** | MIT | 931 MB | 1.53 GB | 2.20 | 4.2 | 35.0 | 49.0 | **10.3 (12/117)** |
| **CAT-0.8b + names pre-pass and tidy post-pass (round 2)** | MIT | 528 MB | 0.93 GB | 1.26 | 1.6 | 35.7 | 47.7 | **12.0 (14/117)** |
| CAT-0.8b, names list + previous lines written into the instruction (round 2) | MIT | 528 MB | - | - | 10.8 | stopped after 10 lines: 9 of 10 answers were the instruction itself, translated | | |
| CAT-Translate-0.8b Q4_K_M as the public GGUF tokenises (wrong) | MIT | 528 MB | 0.88 GB | 1.62 | 7.2 | 32.1 | 45.5 | 41.9 (49/117) |
| Qwen3-1.7B Q4_K_M, no thinking, names list + 3 previous lines | Apache-2.0 | 1.11 GB | 2.03 GB | 4.26 | 8.9 | 29.9 | 40.2 | 23.1 (27/117) |
| opus-mt-ja-en | Apache-2.0 | 303 MB | - | - | - | not scored (weights are an unsafe old pickle) | | |
| Fine-tuning: see "Round 3" below (one tiny CPU run, scored on the first 60 lines only) | | | | | | | | |

What the errors are (CAT-1.4b, 22): 10 wrong names or sex (永大 -> "Yongdai"/"Long Da"/"Nagadai", 赤城 -> "Akagiri", "Ms. Miyamura",
"Saburo the North"), 2 x 先生 -> "teacher", 2 wrong person (subject dropped in Japanese: "I need surgery" for "You need surgery"),
1 number (12:30 -> 1:30), 1 left in Japanese, 6 other. CAT-0.8b (22): 7 names, 2 先生 -> teacher/professor, 5 wrong person, 1 number,
2 invented clauses, 1 untranslated, 4 other. Both lose mostly what a names list and the previous lines would give: that is the case
for fine-tuning with context (CAT was trained on bare text; the untuned model with a names+context prompt was started but not finished
in time, so its effect is unmeasured). Qwen3 with the names list gets Eidai/Akagi right but mistranslates more, refused once and
leaked its reasoning once.
Gap to Claude on the same pages: chrF 35.1 vs 43.6 against the official text; about 19 serious errors per 100 lines vs 0-1.

Per-line outputs: data/out_*.json. Sheet: `venv/bin/python scripts/score.py cat08spm cat14spm qwen3 cat08`.
Commands: `NT=1 venv/bin/python scripts/eval_gguf_spm.py models/cat08-q4.gguf cat08spm cat` (same for cat14-q4.gguf / cat14spm),
`NT=1 venv/bin/python scripts/eval_gguf.py models/qwen3-17-q4.gguf qwen3 qwen`, `... eval_gguf.py models/cat08-q4.gguf cat08 cat`.
GGUF files: mradermacher/CAT-Translate-{0.8b,1.4b}-GGUF, unsloth/Qwen3-1.7B-GGUF (community conversions; ship our own conversion).

## Round 2 (2026-12-23, later; load 10-12, still one thread per model)
Names pre-pass = before translation, every name in the series memory is replaced in the Japanese by its agreed English form, with
the honorific turned into the right title (宮村さん -> "Mr. Miyamura", 赤城さん -> "Ms. Akagi", 斉藤先生 -> "Dr. Saito", 永大 -> "Eidai").
Tidy post-pass = strip quotation marks the model adds, turn any leftover "X-san" / wrong title into the agreed one. Code: scripts/catlib.py
(pre, post); memory used: data/series_memory.json = job 1's names + a new "titles" field (who is Mr./Ms./Dr.), which I wrote from
what vol. 1 and job 1's lines show; job 1's memory file has no such field yet.
- CAT-1.4b: 22 -> 12 serious errors (all 10 name/sex errors gone, no new ones). CAT-0.8b: 22 -> 14 (8 fixed; one line now has the
  right name but an invented clause). chrF +2.0 and +0.6, inside the noise of one reference. Same judge as before (me, not blind).
- A post-pass ALONE cannot enforce names: the model writes 永大 as "Yongdai", "Nagai", "Long Da", "the Eternal" - there is nothing to
  search for. That is why the names go in on the Japanese side.
- Context in the form the model card supports (one plain instruction + text): (a) names and previous lines inside the instruction:
  the model translates the instruction (9 of the first 10 lines), run stopped. (b) previous 3 lines + the line given as one passage,
  last output line kept (catlib.doc): probe on 8 hard lines only: 6 of 8 fell back to the single line because the model merged or
  dropped lines, and the two wrong-speaker lines ("I need surgery", "I'll go again") stayed wrong. Not run on all 117.
  Speaker is not known anywhere in job 1's data (regions carry no speaker), so "speaker where known" could not be tested.
- What is left (CAT-1.4b, 12): 3 wrong speaker/subject, 2 x 先生 -> "teacher" (a terms entry 先生=doctor would be series-specific),
  1 line left in Japanese, 1 number (12:30 -> 1:30), 5 wrong sense (自腹で, 苦しゅうないぞ, ビンビンだぜ, the white-coat line, "if I say no
  I'm the bad guy"). These are what fine-tuning with previous lines has to fix; no cheap pass will.
- Gap to Claude now: about 10-12 serious errors per 100 lines vs 0-1; chrF 35-36 vs 43.6.
Commands: `NT=1 venv/bin/python scripts/eval_ctx.py cat08names names`, `NT=1 venv/bin/python scripts/eval_ctx.py cat14names names models/cat14-q4.gguf`,
`ONLY=12,37,50,62,78,83,85,112 venv/bin/python scripts/eval_ctx.py probeD doc` (prints, saves nothing), `... eval_ctx.py cat08inst inst`.

## Round 3: one tiny tuning run (CPU, 18:04-18:26 UTC)
CAT-0.8b (full-precision weights, PyTorch), LoRA rank 8 on attention only (1.72M trainable weights), lr 1e-4, batch 4, lines up to
45 Japanese characters, line only (no previous lines), names pre-pass applied. Data: data/tune_small.jsonl = 685 Black Jack pairs
(vol. 1 + the first pages of vol. 3). Stopped by the clock after 59 steps = 236 pairs seen once (11 minutes, 2 threads); the
learning-rate schedule was planned for 171 steps, so it was cut short. Loss 4.34 -> about 1.4-1.8.
Scored on the FIRST 60 held-out lines only (a full pass is ~10 minutes per model in PyTorch on this CPU), tuned and untuned
through the same code, names pre-pass + tidy post-pass in both:

| CAT-0.8b, first 60 lines, PyTorch fp32 | chrF vs official | chrF vs job 1 (Claude) | serious errors (my count, not blind) |
|---|---|---|---|
| untuned | 36.1 | 45.2 | 3 of 60 |
| after the tiny run | 39.7 | 47.3 | 6 of 60 |
| (job 1 / Claude on the same 60 lines) | 45.5 | - | 0-1 |

Reading: 236 pairs already pull the wording toward the official edition (+3.6 chrF: shorter, more spoken lines, "Hey, Doctor"
instead of "Sensei"), but meaning did not improve: 3 new wrong-speaker or wrong-sense lines ("Why are you doing this?",
"I'll pay for it.", "You're already too far away from Mr. Miyamura"). 60 lines and counts of 3 vs 6 are too few to call it worse;
they are enough to say a line-only adapter does not fix who is speaking. The GPU run should train WITH previous lines
(data/train.jsonl has them) and be judged on serious errors, not chrF alone.
Commands: `venv/bin/python scripts/build_tune_small.py`;
`venv/bin/python scripts/finetune.py --base models/cat08 --train data/tune_small.jsonl --out runs/cat08-tiny --memory data/series_memory.json --epochs 1 --batch 4 --lr 1e-4 --rank 8 --attn-only --max-len 96 --threads 2 --max-minutes 11`;
`venv/bin/python scripts/finetune.py --base models/cat08 [--adapter runs/cat08-tiny] --eval data/heldout.jsonl --max-eval 60 --memory data/series_memory.json --threads 2 --eval-out data/torch_{base,tuned}60.json`.
An earlier full-117 untuned PyTorch pass was killed by the machine for lack of memory after 11 minutes (other jobs + training).
