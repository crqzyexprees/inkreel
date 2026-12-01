# Apache-2.0, so no GPL/AGPL dependencies; PDFs are rendered with PDFium

Inkreel is open source under Apache-2.0 (the same license as Mihon), so it can't link GPL or AGPL libraries without turning the whole app copyleft. That rules out MuPDF (AGPL) and Poppler (GPL) for PDFs, even though they're the usual choices on Linux. PDFs are rendered with PDFium (BSD-3, via the MIT/Apache `pdfium-render` crate), shipped as a bundled ~8 MB library because Fedora doesn't package it.

## Considered Options

- **hayro** (pure Rust, Apache/MIT) — not yet: its author lists performance and robustness on malformed files as unfinished. PDF rendering sits behind one interface so hayro can replace PDFium later and drop the bundled library.
- **pdf.js in a webview** — rejected: heavy for a light app.

## Consequences

- PDFium's license notices (FreeType etc.) must ship with the app.
- PDFium is single-threaded: pages render on one background thread, with neighbouring pages pre-rendered.
- Suwayomi (MPL-2.0) is bundled unmodified, which is compatible.
