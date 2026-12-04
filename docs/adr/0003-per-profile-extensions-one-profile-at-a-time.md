# Each Profile has its own Extensions; only one Profile is open at a time

Profiles don't share Sources: each Profile has its own installed Extensions, Extension Repos and Source settings (e.g. MangaDex language or quality). To keep them fully separate without running several JVMs, the extension runner loads only the open Profile's Extensions and settings, and switching Profiles restarts it (~1.5 s). This means two Profiles can't be open at the same time on one computer; that's accepted for now because one person uses the laptop at a time, and it keeps memory to a single JVM.

## Consequences

- Identical Extension files are stored once on disk internally, but each Profile sees only its own installs.
- Opening several Profiles at once is possible later, but would mean one JVM per open Profile.
- A Profile's Download queue waits while another Profile is open and resumes when it opens again; keeping its runner alive in the background would cost a second JVM and would show that a hidden Profile exists.
