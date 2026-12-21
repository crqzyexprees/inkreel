# Vendored foliate-js

- Upstream: https://github.com/johnfactotum/foliate-js (MIT, see `LICENSE`)
- Pinned commit: `78914aef4466eb960965702401634c2cb348e9b1` (2026-05-01). The API is unstable, so
  update on purpose only (ADR 0005), and re-test vertical text, ruby, the TOC and saved positions.
- Copied unmodified, EPUB files only: `view.js epub.js epubcfi.js paginator.js fixed-layout.js
  progress.js overlayer.js text-walker.js vendor/zip.js`. MOBI/FB2/CBZ/PDF modules and
  PDF.js are left out (Inkreel reads those formats itself), and so are `search.js` and `tts.js`:
  `view.js` only imports them when a book is searched or read aloud, which the reader doesn't do.
- `vendor/zip.js` is zip.js 2.8.22 (BSD-3-Clause, see `vendor/zip.js.LICENSE`), as bundled upstream.

To update: check out the new commit and copy the same files over, then bump the commit here.
