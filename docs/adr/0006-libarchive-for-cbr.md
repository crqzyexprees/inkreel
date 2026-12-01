# CBR, CB7 and CBT are read with libarchive

RAR-compressed comics (CBR) need a RAR decoder. RarLab's UnRAR source (used by the `unrar` crate) is freeware with a "don't build a RAR compressor" clause — not an open-source licence — which sits badly with ADR 0004. libarchive is BSD-licensed, its RAR4/RAR5 reader is an independent implementation, it is already installed on mainstream Linux distributions, and the same code also reads CB7 (7-Zip) and CBT (TAR). We use it through the `compress-tools` crate (MIT/Apache).

## Considered Options

- **`unrar` crate** — rejected: non-OSI licence. It would add password support, which comics rarely need.
- **Skip CBR** — rejected: CBR is still common in older collections. (CBR files that are really ZIPs open as CBZ without libarchive.)

## Consequences

- RAR and 7z can't be read one page at a time (solid archives decompress from the start), so the first open unpacks the pictures into `<data>/cache/archives/` (capped at 2 GB, least recently opened removed first). Covers decompress only up to the first picture.
- Password-protected archives show "not supported".
- Building needs the libarchive headers (`libarchive-devel` / `libarchive-dev`). The AppImage bundles `libarchive.so.13`; Windows needs it from vcpkg, adding about 1–2 MB.
