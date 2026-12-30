# inkreel-translate (trial helper)

Turns a Japanese volume (CBZ or image folder) into an English copy that Inkreel's reader shows
with the **English** button (or `T`). The book is only read; the copy is written to
`<Inkreel data>/profiles/<id>/translations/<book fingerprint>/en/` (`manifest.json` + one image per page).

## Use

**For translating manga you have legally obtained, for personal reading. Don't share translated pages without the
rights holder's permission.**

- It works only on a book already on this computer (a CBZ or a folder of pictures). It never fetches, finds or shares
  manga.
- The translated copy goes only into the Profile's own folder, where Inkreel's reader shows it. There is no option to
  write it anywhere else, and no export.
- The helper prints this note each time it runs. Inkreel's reader shows it the first time a translated copy is opened
  in a Profile, and on the **English** button.
- Why this wording: the right to translate a work belongs to its rights holder (Berne Convention, Article 8). Japan's
  Copyright Act allows translating for private use a work you may copy for private use (Articles 30 and 47-6), and
  since 1 January 2021 it is also illegal there to knowingly download pirated manga. Other countries, such as the
  United States, have no specific exception and judge personal use case by case. Sharing translated pages
  (scanlation) without permission infringes almost everywhere. Laws differ by country; this is not legal advice.

    python inkreel_translate.py read      book.cbz --work work/
    python inkreel_translate.py translate book.cbz --work work/ --memory series.json   # writes work/lines.json to fill in
    python inkreel_translate.py render    book.cbz --work work/ --memory series.json
    python inkreel_translate.py check     book.cbz --work work/ --memory series.json   # second reader

## Translator plug-in

The step that turns Japanese lines into English is a plug-in; everything else (finding, reading, erasing, lettering,
checking) always runs on this computer.

- `--backend local` (default): a model on this computer, run as its own program. Name it with
  `--translator "<command>"` or `INKREEL_TRANSLATE_LOCAL`. The helper starts it once per volume, writes one JSON
  request per line to its stdin and reads one JSON reply per line from its stdout. Nothing leaves the computer.
- `--backend manual`: writes `work/lines.json` for a person (or an assistant) to fill in while looking at `work/sheets/`.
- `--backend service`: opt-in. Sends the numbered page picture, the lines and the series memory to an online model of
  your choice. The pages leave this computer, so the provider's own terms apply as well as the note under **Use**.
  - `--api anthropic` (default; model `claude-opus-5-6` unless `--model` says otherwise): Anthropic's own SDK,
    `pip install anthropic`. Sign in with `ant auth login   # or set ANTHROPIC_API_KEY, ant CLI: https://platform.claude.com/docs/en/cli-sdks-libraries/cli/quickstart`.
    A page the model declines is retried on a fallback model; one that is still declined keeps its Japanese.
  - `--api openai`: any service or local server that speaks the common chat-completions format (OpenAI, OpenRouter,
    Ollama, LM Studio, llama.cpp's server, vLLM and many more). Give `--api-url` (for example
    `https://api.openai.com/v1` or `http://localhost:11434/v1`) and `--model`. The key is read from the environment
    variable named by `--api-key-env` (default `OPENAI_API_KEY`); a local server needs none. The model must accept
    pictures: the page picture is always sent.

  Both were checked against stand-in servers on this computer (`--api anthropic` was never run against the real API).

All three get the same thing in and give the same thing out, one page at a time, in reading order:

    request  {"format": 1, "series": "...", "names": {"斉藤": "Saito"}, "terms": {...}, "voices": {...}, "notes": [...],
              "sfx": {"トクン": "THUMP"}, "context": [{"ja": "...", "en": "..."}],        # up to 30 earlier lines
              "page": 16, "lines": [{"id": 1, "kind": "bubble|caption|sfx", "ja": "..."}]}
    reply    {"lines": {"1": "English", "2": "="}}        # "=" = leave as drawn; optional "new_names", "voices"

`--send-picture` adds `"picture_jpeg_base64"` for a local model that can look at the page.
`examples/echo_translator.py` is the smallest program that follows the contract (it does not translate).
The lines are what the OCR read, so a translator should expect a dropped or swapped character now and then.

Needs Python 3 with `onnxruntime numpy opencv-python-headless pillow`, and in `assets/` (or `$INKREEL_TRANSLATE_ASSETS`):
`models/detector.onnx` (ogkalu/comic-text-and-bubble-detector, Apache-2.0), `models/ocr/*` (mayocream/manga-ocr-onnx,
Apache-2.0), `fonts/ComicNeue-Bold.ttf`, `ComicNeue-BoldItalic.ttf`, `Bangers-Regular.ttf` (SIL OFL 1.1).
Models are not in the repository (630 MB); they are meant to become optional downloads checked by SHA-256. The
download screen, when it is built, shows the note under **Use** above its Download button.
A Python trial, not the shipping form: ADR 0007's pattern (a separate Rust helper beside `inkreel`) is the target.
