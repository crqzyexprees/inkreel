# inkreel-translate (trial helper)

Turns a Japanese volume (CBZ or image folder) into an English copy that Inkreel's reader shows
with the **English** button (or `T`). The book is only read; the copy is written to
`<Inkreel data>/profiles/<id>/translations/<book fingerprint>/en/` (`manifest.json` + one image per page).

    python inkreel_translate.py read      book.cbz --work work/
    python inkreel_translate.py translate book.cbz --work work/ --memory series.json   # writes work/lines.json to fill in
    python inkreel_translate.py render    book.cbz --work work/ --memory series.json
    python inkreel_translate.py check     book.cbz --work work/ --memory series.json   # second reader

`--backend manual` (default): a person or an assistant fills `lines.json` while looking at `work/sheets/`.
`--backend claude`: sends each numbered page picture, the OCR lines and the series memory to the Anthropic API
(needs `ANTHROPIC_API_KEY`; **written, never run** in this trial).

Needs Python 3 with `onnxruntime numpy opencv-python-headless pillow`, and in `assets/` (or `$INKREEL_TRANSLATE_ASSETS`):
`models/detector.onnx` (ogkalu/comic-text-and-bubble-detector, Apache-2.0), `models/ocr/*` (mayocream/manga-ocr-onnx,
Apache-2.0), `fonts/ComicNeue-Bold.ttf`, `ComicNeue-BoldItalic.ttf`, `Bangers-Regular.ttf` (SIL OFL 1.1).
Models are not in the repository (630 MB); they are meant to become optional downloads checked by SHA-256.
A Python trial, not the shipping form: ADR 0007's pattern (a separate Rust helper beside `inkreel`) is the target.
