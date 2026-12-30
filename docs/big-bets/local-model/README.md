# Inkreel local translator kit (job 01-local)

A small Japanese->English model that runs on the reader's computer, the data to tune it for manga, and the scores so far.
No model weights and no page pictures are in this archive.

## Use
**For translating manga you have legally obtained, for personal reading. Don't share translated pages without the
rights holder's permission.** Keep this note on anything published from this kit: model cards, download pages and
Inkreel's model download screen. Background in `tools/inkreel-translate/README.md` ("Use").

## What is here
- results.md — every measured number (117 held-out lines of vol. 2), what was compared with what.
- STATUS.md — full log, licences of every model and dataset looked at.
- data/pairs_bj_v*.jsonl — Japanese/official-English line pairs from "Give My Regards to Black Jack" (SHUHO SATO; free to translate
  and adapt, https://densho810.com/free/; credit the author wherever these appear). Machine-aligned and machine-read: about 1 in 8
  has a reading slip. NEVER add volume 2 PDF pages 11-42: they are the test.
- data/series_memory.json — names, terms and titles (Mr./Ms./Dr.) for the series. data/heldout.jsonl + data/official_ref.py — the test lines.
- data/out_*.json — every model's output on the test lines.
- scripts/ — see below. Tatoeba pairs are not included (25 MB download): `python scripts/build_tatoeba.py` after fetching the three
  export files named at the top of that script into data/tatoeba/ (CC BY 2.0 FR, credit tatoeba.org).

## TOKENISER WARNING (read this first)
CAT-Translate uses a SentencePiece *Unigram* vocabulary. Two common tools split its text wrongly and quietly ruin results:
1. The public GGUF files mark the tokenizer as "llama"; llama.cpp's built-in tokenizer then splits "following" into
   ' f','o','ll','o','wing'. Serious errors more than doubled (19 -> 42 per 100 lines) in our test.
2. transformers 5.27.1's LlamaTokenizer splits the same vocabulary character by character; first training loss was 8.9 instead of 0.6.
Every script here tokenises with the model's own `tokenizer.model` through the `sentencepiece` package and passes token ids.
Check on any new machine: `sp.encode("Translate the following", out_type=str) == ['Translat','e','▁the','▁follow','ing']`
(finetune.py asserts this). When you convert a tuned model to GGUF, keep tokenising outside llama.cpp as scripts/catlib.py does.

## Models (not included)
- cyberagent/CAT-Translate-1.4b (MIT) — recommended. cyberagent/CAT-Translate-0.8b (MIT) — half the size, a little worse.
- GGUF used for scoring: mradermacher/CAT-Translate-{0.8b,1.4b}-GGUF, file *.Q4_K_M.gguf -> models/cat08-q4.gguf, models/cat14-q4.gguf.
- models/cat08/ = full download of cyberagent/CAT-Translate-0.8b (tokenizer.model is needed by every script).

## Exact commands on the GPU machine
    python -m venv venv && venv/bin/pip install torch transformers peft sentencepiece sacrebleu huggingface_hub
    # 1 data: all Black Jack pairs x3 (with previous lines and names) + 30,000 Tatoeba pairs -> data/train.jsonl
    venv/bin/python scripts/build_tatoeba.py && venv/bin/python scripts/build_train.py 30000
    # 2 untuned score through the same code path (prints chrF vs official and vs Claude)
    venv/bin/python scripts/finetune.py --base cyberagent/CAT-Translate-1.4b --eval data/heldout.jsonl --memory data/series_memory.json --bf16 --eval-out runs/base14.json
    # 3 tune (LoRA rank 16 on attention + MLP, loss on the English only; about 1-2 h on one 24 GB card)
    venv/bin/python scripts/finetune.py --base cyberagent/CAT-Translate-1.4b --train data/train.jsonl --out runs/cat14-manga \
        --memory data/series_memory.json --epochs 2 --batch 16 --lr 2e-4 --rank 16 --max-len 320 --bf16
    # 4 tuned score
    venv/bin/python scripts/finetune.py --base cyberagent/CAT-Translate-1.4b --adapter runs/cat14-manga --eval data/heldout.jsonl --memory data/series_memory.json --bf16 --eval-out runs/tuned14.json
    # 5 merge, then llama.cpp: convert_hf_to_gguf.py runs/cat14-manga-merged --outtype f16 ; llama-quantize ... Q4_K_M
    venv/bin/python scripts/finetune.py --base cyberagent/CAT-Translate-1.4b --adapter runs/cat14-manga --merge runs/cat14-manga-merged
Notes: step 2/4 score line by line (previous lines are not given at scoring time yet); train.jsonl does carry previous lines for
the Black Jack pairs, so after tuning also try scoring with them (remove the `prev=[]` line in the --eval branch). --merge was
never run here. Judge serious errors by eye afterwards (ideally blind, by a Japanese reader): chrF against one reference is weak.

## More pairs (CPU only, about 40 minutes a volume on 2 free threads, 1.6 GB of disk while it runs)
    sh scripts/build_volume.sh N          # N = 3..13; needs job 1's reader models (INKREEL_TRANSLATE_ASSETS, see the script) and pdfimages
Volume 2: the builder skips PDF pages 11-42 by itself.

## Use in Inkreel's helper (job 1)
    python inkreel_translate.py translate <volume> --work W --memory M --backend local \
      --translator "venv/bin/python scripts/translator.py --gguf models/cat14-q4.gguf --threads 2 --titles data/series_memory.json"
