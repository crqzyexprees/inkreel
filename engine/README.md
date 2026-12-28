# Inkreel's small extension engine (trial, not the default)

A Java program of about 200 lines (`src/Engine.java`) that loads unmodified Mihon extension jars and
answers Inkreel over stdin/stdout, one JSON object per line. It keeps no data (ADR 0002): Rust
(`crates/runner/src/slim.rs`) holds manga and chapter ids in memory and sends what each call needs.
Source settings are read and written in the same `settings/source_<id>.xml` files as Suwayomi.

It runs on a cut-down copy of the pinned Suwayomi-Server jar: `trim.py` copies the classes extensions
need, unmodified (Suwayomi is MPL-2.0; its files keep their licence). Only `NetworkHelper` is replaced
by our own small class. `Replay.java` is for tests: it answers every request from a file.

    engine/build.sh <Suwayomi-Server.jar>          # writes engine/dist/inkreel-engine.jar (24.3 MB)
    cargo run --release -p inkreel-runner --example parity -- slim java engine/dist/inkreel-engine.jar \
        /tmp/slim-root 2499283573021220255 "black jack ni yoroshiku" mangadex.jar

Requests: `load`, `unload`, `sources`, `filters`, `browse` (popular, latest, search with filter
changes), `details`, `chapters`, `pages`, `image`, `fetch` (covers), `prefs`, `setPref`, `mem`, `ping`.
Replies: `{"id":n,"ok":...}` or `{"id":n,"err":"..."}`. Images and covers cross as files in the
engine's temp folder.

The app runs on it with `INKREEL_ENGINE=slim`; the jar is `INKREEL_ENGINE_JAR`, else
`inkreel-engine.jar` beside the Suwayomi jar. Suwayomi stays the default. Extensions install,
update and uninstall from the Repo index (`slim.rs`).

Its Extensions live in the runner directory's own `extensions-slim/`, apart from the jars
Suwayomi converted into `extensions/`, so switching engines can't break the default one.

Known problems (from the review when it was merged, 2026-12-28), to fix before it is used on a
real Profile:
- Manga ids are per run, so a Browse cover cached under `{source}-{id}` can belong to another
  manga after a restart. Stable ids (a hash of source and url) would fix it.
- `fetch_manga` without chapters returns none (Suwayomi returns the stored list), so the reader
  and Downloads ask the Source for the chapter list again each time.
- A setting changed just before the engine stops can be lost: the settings file is saved in
  the background and the engine is killed at once. `setPref` should save at once.
- Details whose url differs from the one asked for (absolute, trailing slash) get a new id.
- The cookie jar keeps only the latest `Set-Cookie` per host.
- `INKREEL_ENGINE` is read on every call rather than once when the Profile opens.

Not tried on it yet: downloads, Library Update, Restore. Not built:
Cloudflare and web-view pages, cookies kept between starts, scrambled-image Sources. Where it
stands and what was measured: `docs/big-bets/job-03/STATUS.md`.
