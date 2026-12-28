# Job 01-local — a small local model for manga translation (JA->EN) — STATUS

State dir: big-bets/jobs/01-local/ (no Inkreel code, no commits). Results table: results.md.
Machine during the run: 4 cores shared, load average 22-34. Every model ran on ONE thread, two evaluations side by side
(= 2 threads in total). Wall times are therefore inflated; the table also gives CPU-seconds per line.

## Candidates and licences (each read at the source on 2026-12-23: HF model card / LICENSE file / HF API tags)
Can ship in an Apache-2.0 app:
- cyberagent/CAT-Translate-0.8b — MIT (LICENSE file; base sarashina2.2-0.5b MIT). JA<->EN only. Q4_K_M GGUF 528 MB (mradermacher), safetensors 1.59 GB.
- cyberagent/CAT-Translate-1.4b — MIT. Q4_K_M 931 MB, Q8 1.50 GB. (3.3b and 7b exist, MIT, too big for the brief.)
- Qwen/Qwen3-1.7B — Apache-2.0. Q4_K_M 1.11 GB (unsloth). General model. Qwen3-4B Apache-2.0 (~2.5 GB Q4, over the size limit).
- Helsinki-NLP/opus-mt-ja-en — Apache-2.0 (card). 303 MB. NOT SCORED: weights exist only as an old-format pickle
  (pytorch_model.bin) that PyTorch 2.16 refuses to load safely; I did not override that.
- facebook/m2m100_418M — MIT, 1.9 GB fp32 (not scored). google/madlad400-3b-mt — Apache-2.0, q4 GGUF 1.65 GB (not scored, 3B T5: slow).
- sbintuitions/sarashina2.2-1b/3b-instruct — MIT (general Japanese models, CAT's base; not scored).
- microsoft/Phi-4-mini-instruct MIT, ibm-granite/granite-4.0-micro Apache-2.0, HuggingFaceTB/SmolLM3-3B Apache-2.0 (general; ~2-2.5 GB at Q4; not scored).
Cannot ship (licence): facebook/nllb-200-* CC-BY-NC; Qwen2.5-3B "qwen-research"; google/translategemma-4b-it and gemma-3 (Gemma terms,
use restrictions); LiquidAI/LFM2-350M-ENJP-MT (LFM Open License 1.0: commercial use only under $10M revenue); tencent/HY-MT1.5-1.8B
(Tencent HY Community License: does not apply in EU/UK/South Korea); pfnet/plamo-2-translate (PLaMo community licence);
staka/fugumt-ja-en CC-BY-SA 4.0 (share-alike weights: avoid); SakuraLLM (CC-BY-NC-SA, JA->ZH).

## Important finding: tokenizer
CAT-Translate uses a SentencePiece *Unigram* vocabulary. The public GGUF files label it "llama" (merge-by-score), so llama.cpp
splits text differently from training ("following" -> ' f','o','ll','o','wing'). With that tokenisation the 0.8b model left Japanese
untranslated, echoed the prompt or refused on many lines. scripts/eval_gguf_spm.py tokenises with the model's own tokenizer.model
and feeds token ids to llama.cpp: that is the number to trust ("spm" rows). transformers 5.27.1's LlamaTokenizer also mis-tokenises
this model (character by character) -> scripts/finetune.py must be run with a transformers version whose tokenizer matches
`sentencepiece` (check: tok.tokenize("Translate the following") == ['Translat','e','▁the','▁follow','ing']). See "Needs the owner".

## Held-out set
data/heldout.jsonl: 117 lines from job 1's 20 held-out pages (vol 2 PDF pages 11-30): Japanese as job 1's reader read it
(jobs/01/heldout_run/w/pages), job 1's English (Claude Fable 5.2 by hand, after its second pass), official English.
The official English was typed by me (Claude) from jobs/01/heldout_locked/en_official at reduced size: data/official_ref.py.
Sound effects, the 2 signs and lines job 1 left empty are excluded. Nothing from volume 2 is in any training file.

## Fine-tuning data
- data/pairs_tatoeba.jsonl — 231,628 JA-EN sentence pairs from Tatoeba (CC BY 2.0 FR; attribution "tatoeba.org"; commercial use of
  a trained model allowed). Short everyday sentences, no context. Built by scripts/build_tatoeba.py from the 2026-12-23 exports.
- data/pairs_bj_v1.jsonl — 19 pairs from Give My Regards to Black Jack vol. 1 (7 pages job 1 had already read: 6, 7, 12, 13, 14, 24, 25;
  41 text places -> 19 pairs kept = 46%). By eye about 15 of the 19 are clean (leftovers: "4o cents", "Pleased to meet" cut short,
  "its" for "it's"). Built by scripts/build_blackjack_pairs.py: Japanese places from job 1's reader, English scan registered onto the
  Japanese page (affine ECC), English read out of the same bubble with RapidOCR (PP-OCR models, Apache-2.0), filters (OCR confidence,
  length ratio, every word must exist in an English word list), sentence case and names restored, previous 3 lines attached.
  NOT run on the other volumes: reading a page costs ~19 s on this loaded machine and the 2 threads were needed for scoring.
  Estimate, not measured: 13 volumes x 209 pages, minus vol. 2 pp. 11-42, at ~6 places a page and 46% kept = about 7,000 pairs.
- data/train.jsonl — 30,057 records = Black Jack pairs x3 (with previous lines + names list) + 30,000 Tatoeba pairs. scripts/build_train.py.
- Also usable (checked, not downloaded): cyberagent/CAT-Translate-Dataset (ODC-BY, synthetic, what CAT was trained on).
- Rejected: BSD business dialogue (CC BY-NC-SA, README read); JParaCrawl (NTT research-only licence); OpenMantra (non-commercial);
  OpenSubtitles (licence "unknown"); NilanE/ParallelFiction-Ja_En (tagged Apache-2.0 but made of fan translations of
  copyrighted novels); TED (CC BY-NC-ND); Manga109-s (Japanese only, no redistribution); JESC (CC BY-SA claimed, crawled fan
  subtitles: licence not verified, provenance doubtful).

## Fine-tuning: NOT done on CPU
scripts/finetune.py (LoRA r=16 on all attention + MLP projections, loss on the English only) was smoke-tested only:
`finetune.py --base models/cat08 --train data/train.jsonl --out runs/smoke --max-train 6 --epochs 1 --batch 2 --threads 1 --max-len 128 --lr 1e-4`
-> 3 steps, loss 0.575 -> 1.625, about 8 s a step (4 s a pair) on one contended thread. A few hundred pairs would have taken the whole
round's CPU and there are only 19 in-domain pairs so far, so no tuned score exists. runs/smoke is NOT a model to use.
--eval and --merge paths of finetune.py were not run.

## Needs the owner (GPU box)
1. Build the pairs for all volumes except vol. 2 pp. 11-42 (download each volume in both languages from densho810.com/free,
   `pdfimages -j`, name pages ja-NNN.jpg / en-NNN.jpg):
   `INKREEL_TRANSLATE_ASSETS=<jobs/01/assets> python scripts/build_blackjack_pairs.py --ja DIR --en DIR --volume N --out data/pairs_bj_vN.jsonl --read-cache data/bjN/cache --helper <worktree>/tools/inkreel-translate/inkreel_translate.py --vocab data/en_vocab.txt`
   (the --helper path = reading Japanese pages afresh was NOT exercised here; only the cached-pages path ran.) Read ~50 pairs by eye.
2. `python scripts/build_train.py 30000`
3. `python scripts/finetune.py --base cyberagent/CAT-Translate-1.4b --train data/train.jsonl --out runs/cat14-manga --epochs 2 --batch 16 --lr 2e-4 --rank 16 --max-len 320 --bf16`
4. `python scripts/finetune.py --base cyberagent/CAT-Translate-1.4b --adapter runs/cat14-manga --eval data/heldout.jsonl --bf16` and the same
   without --adapter for the untuned score through the same code path; then judge serious errors blind.
5. Merge, convert to GGUF with the tokenizer marked Unigram (or keep tokenising with tokenizer.model in the helper, as eval_gguf_spm.py does), quantise Q4_K_M.
Credit wherever pages or pairs appear: "Give My Regards to Black Jack" / SHUHO SATO; Tatoeba attribution.

## Measured
See results.md (table, commands, error breakdown). Best untuned: CAT-Translate-0.8b with its own tokenizer, chrF 35.1 vs official
(Claude/job 1: 43.6), 22 serious errors in 117 lines (Claude: 0-1). CAT-1.4b: 33.0, 22. Qwen3-1.7B: 29.9, 27.
The serious-error judge was me, not blind, text only. The official reference was typed by me from reduced pictures.

## Not done
Fine-tuning run and tuned scores; pairs from volumes other than 7 pages of vol. 1; speed on an idle machine with 2 threads;
untuned CAT with names + previous lines in the prompt (started, stopped unfinished); opus-mt, m2m100, madlad, sarashina, CAT-3.3b;
blind judging; a translator plug-in for job 1's `--backend local` (protocol: jobs/01 helper, class LocalTranslator).

## Files
scripts/: make_heldout.py, eval_gguf.py, eval_gguf_spm.py, eval_marian.py (fails: pickle), score.py, build_tatoeba.py,
build_blackjack_pairs.py, build_train.py, finetune.py. data/: heldout.jsonl, official_ref.py, out_*.json, pairs_*.jsonl, train.jsonl,
en_vocab.txt, tatoeba/. models/: cat08-q4.gguf, cat14-q4.gguf, qwen3-17-q4.gguf, cat08/ (full weights, MIT). venv/: torch 2.16 CPU,
transformers 5.27.1, peft 0.22.0, llama-cpp-python 0.3.38, sentencepiece, sacrebleu 2.6.0, rapidocr-onnxruntime 1.2.3.

# Round 2 (2026-12-23, 17:03-17:45 UTC)

## 1. Names and context for CAT-Translate (results.md, "Round 2")
- Names pre-pass + tidy post-pass (scripts/catlib.py): CAT-1.4b 22 -> 12 serious errors in 117 lines (10.3/100), chrF 35.0;
  CAT-0.8b 22 -> 14 (12.0/100), chrF 35.7. Same judge (me, not blind).
- A post-pass alone cannot enforce names (the model invents a different spelling each time); the enforcing is done on the Japanese.
- Names + previous lines inside the instruction: the untuned model translates the instruction. Stopped after 10 lines (9 wrong).
- Previous lines given as one passage: probe on 8 lines only, no gain for wrong-speaker lines, 6 of 8 fell back to the single line.
- Speaker is not in job 1's data, so it was not tested.
- data/series_memory.json has a "titles" field (Mr./Ms./Dr. per person) that job 1's memory lacks. Job 1 should add it and send it in
  the request; until then pass `--titles data/series_memory.json` to the translator.

## 2. Pairs (see "Pairs at stop" below for the count)
- Fresh-read path of build_blackjack_pairs.py tested and working (vol. 1; reads Japanese with a snapshot of job 1's helper,
  scripts/_helper_snapshot.py, copied 17:05 so that job 1's ongoing edits cannot break a long run).
- Resumable: finished pages are listed in <out>.done; Japanese readings are cached in data/bjN/cache (written atomically).
- scripts/build_all_volumes.sh downloads, unpacks and builds volume after volume (order 1 3 4 ... 13 2; vol. 2 PDF pp. 11-42 are
  skipped inside the builder). It now refuses to download when under 6 GB is free.
- DISK: at 17:24 the shared disk hit 0 MB free (other jobs' builds + my start of a second driver downloading vol. 13). I stopped
  both drivers, deleted my partial vol. 13 download, models/qwen3-17-q4.gguf (1.1 GB) and models/cat08/model.safetensors (1.6 GB;
  both re-downloadable, the second is needed again only for finetune.py --base models/cat08). One cache file was cut short and
  removed. Other jobs may have seen write errors around 17:24. No other volume was downloaded: only vol. 1 is being built.
- Two builder processes are still running on vol. 1 (1 thread each): pages 0-129 -> data/pairs_bj_v1.jsonl (driver's file) and
  pages 130-208 -> data/pairs_bj_v1b.jsonl. build_train.py removes duplicates if the driver later redoes 130-208.
  To resume everything later: `sh scripts/build_all_volumes.sh` (needs ~1.6 GB per volume while unpacking, ~0.75 GB kept).
- Quality by eye, 25 random pairs from vol. 1: 22 clean, 3 damaged by English reading ("patent" for patient, a line cut short,
  missing end mark). The official text localises money (8万円 -> "948 dollars"): decide whether to keep those pairs.

## 3. Translator plug-in
scripts/translator.py speaks job 1's format-1 JSON (one request per line in, {"lines": {id: English}} out; sound effects come from
the request's sfx table or "="). Checked (a) alone on a 7-line request (5 speech lines, 2 sound effects) and (b) through job 1's
helper on a scratch copy of 3 held-out pages (18 lines):
`python inkreel_translate.py translate <volume> --work W --memory M --pages 3-5 --backend local --translator "<venv>/bin/python <jobs/01-local>/scripts/translator.py --threads 2 --titles <jobs/01-local>/data/series_memory.json"`
It does not use the request's context, voices or notes, returns no new_names, and loads the 0.8b model unless --gguf is given.
Needs models/cat08/tokenizer.model (kept) and a CAT GGUF.

## Still not done
Fine-tuning (GPU, owner); pairs from volumes 2-13; blind judging; idle-machine speed; full-set run of passage-style context.

## Pairs at stop (17:42 UTC, builders still running)
Vol. 1: 144 of 209 pages done (6 could not be registered and were skipped), 363 pairs kept (driver file: "page 100 places 533 pairs 244"; second file: "page 172 places 230 pairs 119").
About 47% of text places survive the filters; about 88% of kept pairs were clean in the 25-pair check, so roughly 319 clean pairs.
data/train.jsonl was rebuilt at this point (Black Jack pairs x3 + 30,000 Tatoeba); rerun scripts/build_train.py when vol. 1 finishes.
Projection (still an estimate): vol. 1 should end near 450-500 pairs; 12.85 volumes at that rate = about 6,000.

# Round 3 (2026-12-23, 17:43-18:32 UTC)
- Pairs at 18:28: volume 1 COMPLETE: 562 pairs (209 pages, 8 pages could not be registered); volume 3: 187 pairs from 68 of 221 pages,
  builders still running (`sh scripts/build_volume.sh 3`, two halves, 1 thread each; it deletes data/bj3/pages when both halves finish).
  Volumes 2 and 4-13: not started (a volume takes ~40 min on 2 threads here; the tuning run took the threads for 22 minutes).
  By the 25-pair check about 88% of kept pairs are clean. Volume 1's page pictures were deleted (the PDFs live in work/translate/dl).
- New: scripts/build_volume.sh N (fetch, build, clean for one volume; refuses to download under 6 GB free). Go on with
  `for v in 3 4 5 6 7 8 9 10 11 12 13 2; do sh scripts/build_volume.sh $v; done`. scripts/build_all_volumes.sh is the older
  one-thread driver and does not clean up: prefer build_volume.sh.
- Tiny tuning run: done, see results.md "Round 3". chrF on the first 60 lines 36.1 -> 39.7, serious errors 3 -> 6 of 60.
  Adapter: runs/cat08-tiny (not for use). finetune.py gained --memory, --attn-only, --max-eval, --max-minutes, --eval-out;
  its --eval path is now exercised, --merge still is not.
- Archive: inkreel-local-translator.tar.gz (scripts, pairs, series memory, test lines and outputs, results.md, STATUS.md, README.md
  with the GPU commands and the tokeniser warning). Rebuild with `sh scripts/make_archive.sh` after more pairs exist.
- Memory: one of my scoring runs was killed by the machine at ~18:05 for lack of memory (two 3.3 GB PyTorch copies + other jobs).
