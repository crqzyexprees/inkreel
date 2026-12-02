# Inkreel

A fast desktop manga reader for Linux that uses [Mihon](https://mihon.app)'s sources and stays compatible with Mihon backups, so your reading carries between your phone and a shared computer.

> **Status: early beta.** Not released yet; build from source.

## Features

- **Profiles**: several people share one computer, each with their own Library, progress, Downloads and Extensions, with an optional PIN.
- **Mihon backups**: create a Profile from a phone backup (`.tachibk`), and export a backup the phone can restore.
- **Extensions**: add Extension Repos, install, update and uninstall Mihon extensions, browse and search Sources.
- **Reader**: Mihon's five Reading Modes, keyboard and mouse controls, zoom, fullscreen, offline re-reading of recent chapters.
- **Downloads**: chapters saved as CBZ with `ComicInfo.xml`.
- **Local Library**: read your own CBZ/ZIP, CBR, CB7, CBT, image folders, PDF and EPUB comics where they are. Inkreel never moves or edits them.
- **EPUB novels**: shown as published (vertical Japanese text and ruby included) with [foliate-js](https://github.com/johnfactotum/foliate-js) in the system's web engine (WebKitGTK 4.1), in their own window; text size, theme, margins, font, pages or scrolling, table of contents, and your place is remembered. Without WebKitGTK everything else still works.
- **Library Update** and **Stats**, including Reading Time.

## How it works

The app is Rust ([iced](https://iced.rs)). Mihon extensions are Android/JVM code, so they run in a bundled, unmodified [Suwayomi-Server](https://github.com/Suwayomi/Suwayomi-Server) used only as a stateless source runner; all of your data lives in Inkreel's own per-Profile SQLite databases. See [`GLOSSARY.md`](GLOSSARY.md) for terms and [`docs/adr/`](docs/adr) for design decisions.

## Building

Needs Rust (2024 edition), Java 21+ on the `PATH`, plus `dav1d`, `libarchive` and WebKitGTK 4.1 development packages (Fedora: `dav1d-devel libarchive-devel webkit2gtk4.1-devel`; Debian/Ubuntu: `libdav1d-dev libarchive-dev libwebkit2gtk-4.1-dev`).

```sh
cargo build --release --workspace   # also builds inkreel-novel, the EPUB novel reader
cargo run --release
```

The novel reader is a separate program (`inkreel-novel`, next to `inkreel`) so that Inkreel itself never links WebKitGTK; see [ADR 0007](docs/adr/0007-novel-reader-helper-process.md).

On first use Inkreel downloads the pinned Suwayomi-Server jar and, when you first open a PDF, the PDFium library; both are checked against SHA-256 sums.

Useful environment variables: `INKREEL_DATA_DIR`, `INKREEL_JAVA`, `INKREEL_SUWAYOMI_JAR`, `INKREEL_PDFIUM`, `INKREEL_NOVEL_READER` (path to `inkreel-novel`).

## License

[Apache-2.0](LICENSE). Bundled or downloaded components keep their own licences (Suwayomi-Server: MPL-2.0; PDFium: BSD-3-Clause; libarchive: BSD-2-Clause; foliate-js: MIT; zip.js: BSD-3-Clause; WebKitGTK, used from the system: LGPL).
