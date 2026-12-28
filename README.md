# Inkreel

A fast desktop manga reader for Linux that uses [Mihon](https://mihon.app)'s sources and stays compatible with Mihon backups, so your reading carries between your phone and a shared computer.

> **Status: released for Linux** (AppImage below). A Windows installer comes later.

## Install (Linux AppImage)

Download the latest `Inkreel-v…-x86_64.AppImage` from the [Releases page](https://github.com/crqzyexprees/inkreel/releases/latest), then, in the folder you saved it to:

```sh
chmod +x Inkreel-v*-x86_64.AppImage
./Inkreel-v*-x86_64.AppImage
```

It runs on x86_64 distributions with glibc 2.35 or newer (Ubuntu 22.04+, Debian 12+, Fedora 36+, current Arch, openSUSE Tumbleweed and the like). It brings everything else it needs: a trimmed OpenJDK runtime (Eclipse Temurin, cut down with jlink) and the pinned Suwayomi-Server jar for Extensions, PDFium for PDFs, and libarchive and dav1d. Nothing is downloaded on first run. Your data goes in `~/.local/share/inkreel`, as with a source build.

- **EPUB novels** use your system's WebKitGTK 4.1, which the AppImage deliberately doesn't contain. Most desktops have it; if yours doesn't, opening a novel tells you the package to install, and everything else works without it.
- **FUSE**: AppImages mount themselves with FUSE (`fusermount3` or `fusermount`, present on most desktops; no `libfuse2` needed). Without it, run it with `--appimage-extract-and-run`.
- To add it to your app menu, use a tool such as Gear Lever or AppImageLauncher, or copy the desktop file and icon from `--appimage-extract`.

## Features

- **Profiles**: several people share one computer, each with their own Library, progress, Downloads and Extensions, with an optional PIN.
- **Mihon backups**: create a Profile from a phone backup (`.tachibk`), and export a backup the phone can restore. Source settings go both ways, if you want them to.
- **Extensions**: add Extension Repos, install everything a restored Library needs with one click, install, update and uninstall Mihon extensions, browse and search Sources, and save searches with their filters.
- **Reader**: Mihon's five Reading Modes, keyboard and mouse controls, zoom, fullscreen, offline re-reading of recent chapters.
- **Library search**: words in any order, `"exact phrases"`, `-exclusions`, and `tag:` `author:` `artist:` `source:` `title:`, across titles, authors, tags, descriptions and Sources.
- **Hidden categories**: take a category (and manga in no other) out of the Library; one click shows them again.
- **Edit info**: give a manga your own title, author, artist, status, tags, description or cover; Refresh never overwrites it, one click brings the Source's back, and Backups carry it to and from Komikku.
- **Downloads**: chapters saved as CBZ with `ComicInfo.xml`.
- **Local Library**: read your own CBZ/ZIP, CBR, CB7, CBT, image folders, PDF and EPUB comics where they are. Inkreel never moves or edits them.
- **EPUB novels**: shown as published (vertical Japanese text and ruby included) with [foliate-js](https://github.com/johnfactotum/foliate-js) in the system's web engine (WebKitGTK 4.1), in their own window; text size, theme, margins, font, pages or scrolling, table of contents, and your place is remembered. Without WebKitGTK everything else still works.
- **Library Update** and **Stats**, including Reading Time.
- **Themes**: Dark, or Book (paper, ink and a serif font), chosen per Profile; novels also have their own Book look with facing pages.

## How it works

The app is Rust ([iced](https://iced.rs)). Mihon extensions are Android/JVM code, so they run in a bundled, unmodified [Suwayomi-Server](https://github.com/Suwayomi/Suwayomi-Server) used only as a stateless source runner; all of your data lives in Inkreel's own per-Profile SQLite databases. See [`GLOSSARY.md`](GLOSSARY.md) for terms and [`docs/adr/`](docs/adr) for design decisions.

## Building

Needs Rust (2024 edition), Java 21+ on the `PATH`, plus `dav1d`, `libarchive` and WebKitGTK 4.1 development packages (Fedora: `dav1d-devel libarchive-devel webkit2gtk4.1-devel`; Debian/Ubuntu: `libdav1d-dev libarchive-dev libwebkit2gtk-4.1-dev`).

```sh
cargo build --release --workspace   # also builds inkreel-novel, the EPUB novel reader
cargo run --release
```

The novel reader is a separate program (`inkreel-novel`, next to `inkreel`) so that Inkreel itself never links WebKitGTK; see [ADR 0007](docs/adr/0007-novel-reader-helper-process.md).

A source build uses the system's Java. On first use it downloads the pinned Suwayomi-Server jar and, when you first open a PDF, the PDFium library; both are checked against SHA-256 sums. (The AppImage ships both, so it downloads neither.)

Useful environment variables: `INKREEL_DATA_DIR`, `INKREEL_JAVA`, `INKREEL_SUWAYOMI_JAR`, `INKREEL_PDFIUM`, `INKREEL_NOVEL_READER` (path to `inkreel-novel`). They win over the bundled copies in the AppImage too.

### Building the AppImage

```sh
packaging/appimage/build.sh           # → dist/Inkreel-v<version>-x86_64.AppImage (+ .sha256)
packaging/appimage/build.sh --check   # also checks every bundled library resolves in a clean Ubuntu 22.04
```

Needs `podman` (or `docker`) and network access the first time. It compiles everything in an Ubuntu 22.04 container (`packaging/appimage/Containerfile`) so the result needs only glibc 2.35, builds dav1d and a slim libarchive from source, cuts the Java runtime with `jlink`, and packs it with appimagetool. Every download (Temurin JDK, Suwayomi-Server, PDFium, dav1d, libarchive, appimagetool and its runtime) is pinned with a SHA-256 in `packaging/appimage/pins.sh` and cached in `target/appimage/downloads`. Pushing a `v*` tag runs the same script in GitHub Actions (`.github/workflows/appimage.yml`) and uploads the AppImage as a workflow artifact; it doesn't publish a Release.

## License

[Apache-2.0](LICENSE). Bundled or downloaded components keep their own licences (Suwayomi-Server: MPL-2.0; the OpenJDK runtime in the AppImage: GPL-2.0 with the Classpath Exception; PDFium: BSD-3-Clause; libarchive: BSD-2-Clause; dav1d: BSD-2-Clause; foliate-js: MIT; zip.js: BSD-3-Clause; Literata, the Book theme's font: SIL OFL 1.1; WebKitGTK, used from the system: LGPL). The AppImage carries all their licence texts and source links in `usr/share/licenses/inkreel/` ([`THIRD-PARTY-NOTICES.md`](packaging/appimage/THIRD-PARTY-NOTICES.md)).
