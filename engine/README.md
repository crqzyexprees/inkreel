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

Not tried on it yet: downloads, Library Update, the Extensions screen, Restore. Not built:
Cloudflare and web-view pages, cookies kept between starts, scrambled-image Sources. Where it
stands and what was measured: `docs/big-bets/job-03/STATUS.md`.
