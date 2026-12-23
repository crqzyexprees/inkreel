#!/usr/bin/env python3
"""Make a series' cast sheet: a few named faces the helper compares every other face with.

    python make_cast.py faces.json <page pictures> --detector yunet.onnx --encoder <model folder> --out cast.json

faces.json: [{"image": "p-003.jpg", "box": [x0, y0, x1, y1], "name": "Saito"}, ...]
(the boxes can be copied from a narration.json made with --faces: each panel lists its faces).
"""
import argparse, json, sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).parent))
from inkreel_narrate import Faces

ap = argparse.ArgumentParser()
ap.add_argument('faces'); ap.add_argument('images'); ap.add_argument('--detector', required=True)
ap.add_argument('--encoder', required=True); ap.add_argument('--out', required=True)
a = ap.parse_args()
import cv2
f = Faces(a.detector, a.encoder, None)
import torch
torch.set_num_threads(2)
from transformers import AutoModelForImageTextToText
f.torch = torch
f.enc = AutoModelForImageTextToText.from_pretrained(a.encoder, dtype=torch.float32).eval().model.vision_model
cast = {}
for row in json.loads(Path(a.faces).read_text()):
    cast.setdefault(row['name'], []).append(f.embed(cv2.imread(str(Path(a.images, row['image']))), row['box']))
Path(a.out).write_text(json.dumps(cast))
print({k: len(v) for k, v in cast.items()})
