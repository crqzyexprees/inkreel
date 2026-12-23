# inkreel-narrate (trial)

Makes the spoken edition of a comic: a small open JSON file the reader speaks from.
Nothing in the book is changed; everything runs on this computer.

    python inkreel_narrate.py <inkreel-translate work folder> <page pictures> \
        --out <Inkreel data>/profiles/<id>/narrations/<book fingerprint>/narration.json \
        [--describe <SmolVLM-500M-Instruct folder>] [--ltr] [--text en|ja] [--overlay <folder>]

In the reader: **N** reads the page (again to stop), **.** next panel, **,** previous panel;
stepping past the last panel turns the page. Speech goes to Speech Dispatcher (`spd-say`), the
service Orca uses, or to the program named in `INKREEL_SPEAK` (text on stdin).

## narration.json ("inkreel-narration", version 1)

    {"format": "inkreel-narration", "version": 1, "language": "en",
     "pages": {"<page index, 0-based>": {"panels": [          <- in reading order
        {"box": [x0, y0, x1, y1],                             <- optional, page pixels
         "description": "What the picture shows.",
         "lines": [{"speaker": "Saito" | null,
                    "kind": "speech" | "thought" | "caption" | "sound" | "sign",
                    "text": "…"}]}]}}}

Unknown keys are ignored. A page without an entry is announced as having nothing to read.

## What it does today

- Panels: page-white flood fill, then cuts at thin ruled lines (also ones that lean a little or
  are crossed by a balloon); order by rows, then right to left.
- Lines: taken from inkreel-translate's reading of the page, placed in their panel, read from
  the top corner where reading starts.
- Speaker (`--faces yunet.onnx --cast cast.json`): faces by YuNet (MIT, OpenCV zoo), the face
  nearest the balloon in the same panel, named by the nearest face on the series' cast sheet
  (`make_cast.py`: a dozen named faces). Balloon tails are not used yet. Where no face is found
  in the panel the line stays "Someone says"; that is most lines today.
- Description: optional, SmolVLM-500M-Instruct (Apache-2.0) on the CPU, one sentence per panel.

Needs: Python 3, opencv-python (with FaceDetectorYN), numpy, Pillow; for `--describe` and
`--cast` also torch and transformers.
