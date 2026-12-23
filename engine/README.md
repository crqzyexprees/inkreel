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
Replies: `{"id":n,"ok":...}` or `{"id":n,"err":"..."}`. Images travel as base64 for now.

Not done: installing from the repo index, Cloudflare and web-view pages, cookies kept between
starts, the app itself still talks to the old engine (`INKREEL_ENGINE=slim` is read by
`EngineKind::from_env` but nothing in `app/` uses it yet).
