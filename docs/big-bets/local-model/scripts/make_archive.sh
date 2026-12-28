#!/bin/sh
# inkreel-local-translator.tar.gz: scripts, pairs so far, series memory, test lines and outputs, results, README. No weights, no pictures.
cd "$(dirname "$0")/.." || exit 1
tar czf inkreel-local-translator.tar.gz --exclude='__pycache__' README.md results.md STATUS.md scripts \
  data/pairs_bj_v*.jsonl data/series_memory.json data/heldout.jsonl data/official_ref.py data/out_*.json data/tune_small.jsonl $(ls data/torch_*.json 2>/dev/null)
ls -la inkreel-local-translator.tar.gz; tar tzf inkreel-local-translator.tar.gz | grep -c -i -E "\.(gguf|safetensors|jpg|png|onnx)$"
