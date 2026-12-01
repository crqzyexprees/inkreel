# Rust app with a JVM extension host; Mihon extensions are never rewritten

Inkreel is written in Rust for speed and low memory, but Mihon extensions are compiled Android/JVM code, so they run in a separate JVM process (initially Suwayomi-Server) that Inkreel starts only when a source is needed and stops when idle. Porting sources to Rust was rejected: it would break compatibility with Mihon's extension ecosystem and with Mihon backups, which is the reason Inkreel exists.

## Considered Options

- **Rewrite sources in Rust** — rejected: loses Mihon extension and backup compatibility.
- **Compile the JVM side to a native binary (GraalVM native-image)** — rejected: extensions are loaded at runtime, which native-image can't do.
- **Keep the JVM running all the time** — rejected: measured at 320–710 MB idle; browsing the Library, Stats, cached pages and Downloads doesn't need it.

## Consequences

- Everything the user sees (UI, reader, image pipeline, cache) is Rust. Browsing the Library, Stats, recently cached pages and Downloads work without the JVM running.
- Chapters are streamed from the web by default (Downloads are opt-in), so reading a new chapter needs the JVM. It is started in the background when the app opens, so the first chapter doesn't wait, and stopped after 10 minutes without reading.
- Rust talks to the JVM through one interface, so Suwayomi can later be swapped for a smaller extension-only runner without touching the UI.
- The JVM is tuned (Serial GC, capped heap, AppCDS startup cache, trimmed Java runtime): about 1.5 s to start and ~320–400 MB while running, versus 2.6 s / 710 MB with default settings.
