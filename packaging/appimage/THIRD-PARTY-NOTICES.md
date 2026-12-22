# Inkreel @VERSION@: licences of what this AppImage contains

Inkreel itself is licensed under the Apache License 2.0 (`LICENSE` in this folder).
The AppImage also contains the components below, each under its own licence. The full
licence texts are in the folders next to this file (`usr/share/licenses/inkreel/` inside the
AppImage; run the AppImage with `--appimage-extract` to unpack it).

| Component | Version | Licence | Where in the AppImage | Licence files |
|---|---|---|---|---|
| Suwayomi-Server (unmodified) | @SUWAYOMI_VERSION@ | MPL-2.0 | `usr/lib/inkreel/Suwayomi-Server-@SUWAYOMI_VERSION@.jar` | `suwayomi-server/` |
| OpenJDK runtime (Eclipse Temurin, cut down with jlink) | @JDK_VERSION@ | GPL-2.0 with Classpath Exception | `usr/lib/inkreel/runtime/` | `openjdk/`, and every module's notices in `usr/lib/inkreel/runtime/legal/` |
| PDFium (bblanchon/pdfium-binaries build) | @PDFIUM_RELEASE@ | BSD-3-Clause, plus the notices of its bundled third-party code | `usr/lib/libpdfium.so` | `pdfium/` |
| libarchive | @LIBARCHIVE_VERSION@ | BSD-2-Clause (some files under other permissive licences, listed in its COPYING) | `usr/lib/libarchive.so.13` | `libarchive/` |
| dav1d | @DAV1D_VERSION@ | BSD-2-Clause | `usr/lib/libdav1d.so.7` | `dav1d/` |
| bzip2 (libbz2, from Ubuntu 22.04) | @BZIP2_VERSION@ | bzip2 licence (BSD-style) | `usr/lib/libbz2.so.1.0` | `bzip2/` |
| foliate-js | 78914aef | MIT | inside `usr/bin/inkreel-novel` | `foliate-js/` |
| Literata (Regular, SemiBold, Bold; the Book theme's font) | 3.103 | SIL Open Font License 1.1 | inside `usr/bin/inkreel` | `literata/` |
| zip.js (vendored by foliate-js) | as vendored by foliate-js 78914aef | BSD-3-Clause | inside `usr/bin/inkreel-novel` | `zip.js/` |
| Rust crates | see `rust-crates/CRATES.txt` | mostly MIT and/or Apache-2.0, some BSD, ISC, Zlib, Unicode-3.0; a few MPL-2.0 (unmodified, source on crates.io) | inside `usr/bin/inkreel` and `usr/bin/inkreel-novel` | `rust-crates/` |

## Source code

- **Inkreel**: https://github.com/crqzyexprees/inkreel
- **Suwayomi-Server @SUWAYOMI_VERSION@** (MPL-2.0): the exact source of the bundled jar is the
  tag https://github.com/Suwayomi/Suwayomi-Server/tree/@SUWAYOMI_VERSION@ (release:
  https://github.com/Suwayomi/Suwayomi-Server/releases/tag/@SUWAYOMI_VERSION@). The jar is the
  release's own file, unmodified; it bundles third-party Java libraries whose notices are
  inside the jar under `META-INF/`.
- **OpenJDK @JDK_VERSION@** (GPL-2.0 with Classpath Exception): the source of the Temurin build
  the runtime was cut from is @JDK_SOURCE_URL@ (and https://github.com/adoptium/jdk25u). The
  runtime contains only a subset of the JDK's modules and no changes to them.
- **PDFium**: https://pdfium.googlesource.com/pdfium/ ; binaries from
  https://github.com/bblanchon/pdfium-binaries/releases/tag/@PDFIUM_RELEASE@
- **libarchive**: https://github.com/libarchive/libarchive/releases/tag/v@LIBARCHIVE_VERSION@
- **dav1d**: https://code.videolan.org/videolan/dav1d/-/tags/@DAV1D_VERSION@
- **foliate-js**: https://github.com/johnfactotum/foliate-js/tree/78914aef
- **Literata**: https://github.com/googlefonts/literata/tree/3.103 (`fonts/ttf`)

## Not included

The EPUB novel reader (`inkreel-novel`) uses the system's WebKitGTK 4.1 (LGPL-2.1), which is
not part of this AppImage. Neither are GTK, GLib, glibc or the graphics drivers.
