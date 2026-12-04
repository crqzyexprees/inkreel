# Local Library folder covers, file covers, and the Inkreel logo

Approved by the user 2026-12-04. Two small, independent changes; covers first, then the logo.

## 1. Local Library covers

**Why.** The first file of a folder silently became the whole folder's cover. The user wants to pick it, and wants to see every file's cover inside a folder, like a file manager.

**Goals**
- Default folder (series) cover = a plain placeholder (simple folder shape + the folder name), never the first file. Also for one-file folders (consistency; our call).
- "Use as folder cover" on each file in a folder; "Reset to default cover" on the folder page.
- The chosen cover is remembered by the file's content fingerprint (same as progress), so renames/moves keep it.
- Folder page: List / Grid switch, both with each file's own cover. Choice saved per Profile (like `library_sort`).
- (Home's "On your computer" shows single files, not folders, so it is unchanged.)
- A renamed folder keeps its cover; removing the cover file (or the folder) clears it.

**Non-goals.** Nested folder navigation (subfolders stay separate series); custom cover images from outside the folder.

**Approaches considered.** Picker drop-down in the folder header (rejected: user wants to click a file); remember by path (rejected: lost on rename/move). Picked: per-file button, stored by fingerprint.

**Storage.** `profile.db` table `local_series_cover(series TEXT PRIMARY KEY, fingerprint TEXT NOT NULL)`; the view mode in the existing per-Profile settings. A cover whose file is gone/removed falls back to the placeholder.

## 2. Logo

- Source: `~/Pictures/Ink-Reel Calligraphic Manga Emblem.png` (1254², cream background) copied to `assets/inkreel-logo.png`.
- Generated PNGs 16–512 px (slightly tighter crop, cream background kept, rounded corners) replace the old gradient "i": window/taskbar icon, AppImage hicolor icons + `.DirIcon`, the in-app top-bar mark. The SVG icon is dropped (a painting can't be vectorised cleanly).
- The app's coral accent colour is unchanged.
