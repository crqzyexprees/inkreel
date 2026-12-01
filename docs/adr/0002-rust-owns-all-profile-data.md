# Rust owns all Profile data; the JVM side is a stateless source runner

Suwayomi-Server can store users, libraries and backups itself, but Inkreel keeps Profiles, Libraries, reading progress, Trackers and Backup import/export in its own local storage, and asks the JVM only to search Sources and fetch manga, chapters and pages. Keeping the data in Rust means a Backup is built from exactly one Profile's data, the Mihon-only data Suwayomi drops survives (non-library manga with history, read time, repo URL), and Suwayomi can be replaced by a smaller extension runner without moving any data. It also avoids depending on Suwayomi's preview build (the only one with multi-user) and its open multi-user security issue (#2434).

## Consequences

- Inkreel must read and write Mihon's `.tachibk` format itself.
- Suwayomi runs in single-user mode from its stable release; its own library/user features go unused.
