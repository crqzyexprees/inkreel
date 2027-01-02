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
- **Feed**: in Browse, a row of covers for each Source's Latest list or saved search you add, so you see what's new without opening each Source. Feeds travel in Backups (Komikku's format).
- **Similar titles**: on a manga's page, what else its Source has under the same words, and what AniList's readers also liked (this sends the manga's title to AniList; one switch in Settings turns it off). Click an author's name to search every Source for it.
- **Merged manga**: merge the same manga from several Sources into one Library entry with one chapter list. You choose which Source wins a chapter they both have, which one gives the title and cover, and which are checked for new chapters; Unmerge puts everything back. Backups, Sync between computers and phone sync carry the merge itself, in Komikku's format, so Komikku shows it as one merged entry too. Every computer in a Sync folder needs a version with merged manga (an older one shows the merged entry with no chapters). Komikku can only add Sources to a merged entry, so a change it can't make there (such as a Source removed or the order changed) reaches the phone as a new copy of the entry, and the old copy leaves the phone's Library.
- **Downloads**: chapters saved as CBZ with `ComicInfo.xml`.
- **Local Library**: read your own CBZ/ZIP, CBR, CB7, CBT, image folders, PDF and EPUB comics where they are. Inkreel never moves or edits them.
- **EPUB novels**: shown as published (vertical Japanese text and ruby included) with [foliate-js](https://github.com/johnfactotum/foliate-js) in the system's web engine (WebKitGTK 4.1), in their own window; text size, theme, margins, font, pages or scrolling, table of contents, and your place is remembered. Without WebKitGTK everything else still works.
- **Library Update** and **Stats**, including Reading Time.
- **Themes**: Dark, or Book (paper, ink and a serif font), chosen per Profile; novels also have their own Book look with facing pages.
- **Sync**: keep Profiles in step across computers through an encrypted shared folder, and sync with [Komikku](https://komikku-app.github.io) on your phone over WebDAV.

## Sync with your phone (Komikku)

Inkreel syncs your Library, reading progress, bookmarks, history, categories, Edit info, merged manga, and saved searches both ways with Komikku's built-in WebDAV sync (**Settings → Sync → Phone (Komikku)**). Feeds are the exception: Komikku's sync doesn't pass them on, so to put Inkreel's Feeds on the phone, make a Backup here and restore it there.

Two ways to connect:

1. **Inkreel is the server** (simplest): no extra software. Inkreel listens on your LAN (`http://<this-computer>:47821`) with a generated username and password, and Komikku syncs directly with it. Komikku's sync file stays on this computer, and Inkreel must be open when the phone syncs.
2. **My own server**: both Inkreel and Komikku sync with a WebDAV server you run (on a Linux laptop, NAS, or VPS). Inkreel checks the server when you open or leave a Profile, every 5 minutes while a Profile is open, when you close Inkreel, and when you click **Sync now**. The first sync—and any sync that would remove more than 10 items from Inkreel—shows what it will do and waits for you to press **Go**.

> If you sync Inkreel across several computers using a shared folder, turn on Phone sync on **one** computer only; the folder sync will carry the phone's changes to your other computers.

### Running a WebDAV server on a Linux laptop (`rclone`)

`rclone` is in Fedora's (and most distributions') repositories and can serve a single folder over WebDAV as a systemd user service:

```sh
sudo dnf install rclone
mkdir -p ~/.local/share/inkreel-webdav
mkdir -p ~/.config/systemd/user
```

Create `~/.config/systemd/user/inkreel-webdav.service`:

```ini
[Unit]
Description=WebDAV server for Komikku / Inkreel sync
After=network-online.target

[Service]
ExecStart=/usr/bin/rclone serve webdav %h/.local/share/inkreel-webdav \
  --addr :8080 \
  --user yourname \
  --pass your-strong-password
Restart=on-failure

[Install]
WantedBy=default.target
```

Enable and start it:

```sh
systemctl --user daemon-reload
systemctl --user enable --now inkreel-webdav.service
```

- **Firewall**: Fedora Workstation's default firewall zone already allows ports 1025–65535 on the LAN. If you use a stricter zone, allow TCP port `8080` (`firewall-cmd --add-port=8080/tcp --permanent && firewall-cmd --reload`).
- **Address**: give your laptop a fixed LAN IP in your router's DHCP settings, or connect both devices with [Tailscale](https://tailscale.com) so the phone can reach `http://<laptop-ip>:8080` reliably.
- **Other WebDAV servers**: any standard WebDAV server works, **except** avoid Apache with `mod_deflate` enabled—Komikku's uploads to it fail silently ([komikku-app/komikku#2042](https://github.com/komikku-app/komikku/issues/2042)). Note also that Go's WebDAV handler (used by `rclone`) does not enforce `If-Match` on `PUT`, so a simultaneous upload race won't return `412`; both sides still keep their own changes and settle on the next sync.

### Connecting Komikku

1. In Komikku, open **Settings → Data and storage → Sync → Sync service → WebDAV** and enter the same **Address** (`http://<laptop-ip>:8080` or `:47821`), **Folder** (`komikku`), **Username**, and **Password**.
2. **First-sync order**: sync once on the phone first (it uploads its Library), then click **Sync now** in Inkreel and press **Go** after checking the preview, then sync once more on the phone (it pulls in Inkreel's additions).
3. To avoid error notifications while your laptop is asleep or away, turn off Komikku's **Sync on app start / resume** triggers and use a periodic sync interval instead.
4. Note that Komikku's `backup.proto` sync file is not encrypted—use a server you control.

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
