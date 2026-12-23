# 0008: Smaller copies of books by lossless JPEG XL repacking

Status: proposed (23 December 2026). Command-line only so far; no button in the app.

## Context
A reader's library is mostly JPEG pages. JPEG XL can store a JPEG about a fifth smaller and give
back the original file byte for byte. A custom "lines plus dot recipe" format was tried first and
failed its test on real pages (it was bigger than AVIF at equal quality; see `dev/ldr-trial/`).

## Decision
- `inkreel repack in.cbz out.cbz` writes a new CBZ in which each JPEG page is a `.jxl` holding the
  JPEG reconstruction data. `inkreel restore` writes a CBZ with the original JPEG bytes again.
- Never in place: the source is only read, an existing destination is refused, output goes to
  `.part` and is renamed when complete.
- Every page is checked while packing: the JPEG is rebuilt in pure Rust (jxl-oxide, MIT/Apache-2.0)
  and compared with the original. A page that differs, or doesn't shrink, is copied unchanged.
- Reading `.jxl` pages and the way back need nothing outside Inkreel.
- Packing needs libjxl's encoder. No pure-Rust encoder does JPEG reconstruction today, and the
  existing Rust bindings (`jpegxl-rs`, `jpegxl-sys`) are GPL-3.0, which ADR 0004 rules out. So
  Inkreel runs the `cjxl` program (libjxl, BSD-3-Clause) as a child process.

## cjxl as an optional download (design, not built yet)
Same shape as PDFium in `app/src/books/pdf.rs`:
1. Look for `cjxl` in this order: `<data dir>/tools/cjxl-<version>/cjxl`, next to the Inkreel
   binary (AppImage), then the PATH.
2. If none is found and the reader asks to repack, offer the download once ("Get the JPEG XL
   packer, about 5 MB"). Nothing is fetched without that click; the app stays offline otherwise.
3. Download the static build for the platform from one pinned libjxl GitHub release
   (asset names to be confirmed against the release page when this is built),
   with the version and one SHA-256 per platform asset as constants in the source. The archive is
   hashed before anything is unpacked; a mismatch deletes it and reports an error.
4. Unpack only `cjxl` (and its licence text) to `.part`, set it executable, rename into place.
5. Run it with a fixed argument list (`in.jpg out.jxl --lossless_jpeg=1 -e 7 --quiet`), in a
   private temporary folder, never through a shell. Its output is not trusted: the bit-exact
   check above decides whether a page is accepted, so a bad or tampered encoder can waste time
   but cannot damage a book.
6. A cjxl found on the PATH is used as it is (its version is shown in Settings); the same
   bit-exact check applies.
Open: macOS has no official static build (build our own in CI, or Homebrew on the PATH);
the constants need updating by hand on each libjxl release, as for PDFium.

## Consequences
- Other readers may not open `.jxl` pages; `restore` is the way out, and the original is kept
  until the reader deletes it themselves.
- Measured on Give My Regards to Black Jack vol. 1 (209 JPEG pages): 23.8% smaller, 209/209
  pages identical after the way back.
