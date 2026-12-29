# Phone sync with Komikku: design

Approved by the user 2026-12-28 ("yes sounds right"). Builds on folder sync between computers
(`docs/sync-design.md`, on `main` 2026-12-28).

## Why

The user moved their phone from Mihon to Komikku so the phone and Inkreel stay in step: read on
the phone, carry on at a computer, and back, without thinking about which device was last. They
use Inkreel on several computers too; those already sync through a shared folder.

## Goals

- Komikku's own WebDAV sync talks to Inkreel, two ways (user chose "Both"):
  1. **Inkreel is the server** (built first): Komikku points at this computer on the home
     network.
  2. **Your own server**: Inkreel connects to a WebDAV server the user has (Nextcloud, a NAS, a
     hosted one), the same file Komikku uses.
- What travels both ways: Library in and out, chapters read / bookmarked / page reached, last
  read (history), categories and who is in them. A manga added on the phone appears in Inkreel
  (with the Extension install offer when its Source is missing); one added in Inkreel appears on
  the phone.
- The phone's changes reach the user's other computers through the shared folder (folder sync
  picks them up like any change made here).

## Non-goals (for now)

- **Background mode** (keep serving after the window closes; tray icon; start with the computer).
  The user accepted "while Inkreel is open" first; background mode comes next if the wait bothers
  them. Until then the phone's changes arrive when the phone syncs while Inkreel is running.
- Tracking, app settings, Source settings, logins, feeds and anything else in Komikku's file:
  kept byte for byte, not used.
- More than one Komikku device per Profile (Komikku keeps its own copy on a version tie, so two
  Komikku devices can disagree for good; Inkreel can't fix that from outside).
- SyncYomi and Google Drive (see Approaches).

## Anti-goals

- Revealing a hidden Profile: nothing the server answers, logs or shows may tell that one exists.
- Losing a change: what the phone or a computer changed later must not be undone by an older
  copy.
- Damaging Komikku's file: fields Inkreel doesn't know stay exactly as they were.

## How Komikku syncs (v1.14.3, `WebDavSyncService.kt`)

Settings: address (must start with `http`; plain `http://` is allowed, the app permits cleartext),
username and password (both required, HTTP Basic), folder (default `komikku`). One file,
`<address>/<folder>/backup.proto`: a raw (not gzipped) protobuf Backup.
- `MKCOL` each folder level first (201, 405 or 409 all count as fine).
- `GET` with `If-None-Match: <last ETag>`: 304 → Komikku uploads its own data as is; 404 →
  uploads its own; 200 → merges the file into the phone (its rule: higher `version` wins, a tie
  keeps the phone's), then uploads the result.
- `PUT` with `If-Match: <ETag>`; keeps the response's `ETag` for next time (only if present);
  412 → a "sync conflict" notification.
- When it syncs is the user's choice in Komikku: app start, resume, chapter opened, chapter read,
  or a timer (all off by default).

### Komikku's merge (read from `SyncService.kt`, v1.14.3)

- **Manga** by `source|url`; one side only → kept (nothing is ever dropped). Both → the higher
  `version` wins the whole entry (tie keeps the phone's), chapters merged one by one.
- **Library state** (`favorite`, `favoriteModifiedAt`, `dateAdded`, its categories) is then taken
  from whichever side has the later `favoriteModifiedAt` (ms), whatever the versions say. So adds
  and removals go by time, with no tie problem.
- **Chapters** by `url`: higher `version` wins, tie keeps the phone's.
- **History** comes with whichever manga entry won.
- **Categories** by name: a union, never a removal (the larger `order` wins when both have one).
  Manga list their categories by `order`, remapped by name. A category deleted in Inkreel stays on
  the phone unless the file Inkreel hands out leaves it out; one deleted on the phone shows as
  missing from its next upload compared with the one before.
- Saved searches, sources, preferences, Source settings: merged too; Inkreel leaves them alone.

## Approaches

1. **Inkreel serves the file** (chosen, first): Inkreel sees each upload the moment it arrives and
   builds each download fresh, so the phone always gets the computers' newer changes. Nothing
   else to run, and the unencrypted file never leaves the home network. Only while Inkreel runs;
   phone and computer on the same network.
2. **Inkreel uses the user's WebDAV server** (chosen, second): syncs from anywhere at any time,
   but the phone's file sits unencrypted on that server. Inkreel downloads, bridges and uploads
   on its own schedule (opening and leaving the Profile, closing the app, Sync now).
3. Dropped: **SyncYomi server** (another server to run; Komikku only speaks its deprecated v1),
   **Google Drive** (Komikku keeps its file in its own app folder, which another app's login
   can't see).

## The design

**Settings → Sync, a "Phone (Komikku)" part, per Profile:**
- *Inkreel is the server*: a switch "Let my phone sync with this Profile". On: Inkreel shows the
  address to type into Komikku (this computer's address on the home network and the port),
  a username and a password it made for this Profile, and where they go in Komikku. A plain line:
  Komikku's file is not encrypted; it stays on this computer.
- *Use my own server*: address, username, password, folder (the same four fields as Komikku), a
  plain warning that the phone's file sits unencrypted on that server, and the last result.

**The server** (while Inkreel runs and at least one Profile has it switched on): answers for
every Profile that has it on, whichever Profile is open or none. The login decides the Profile,
not the address. A wrong login gets the same refusal whether or not it matches anything; failed
logins are slowed down. It answers only `MKCOL`, `GET` and `PUT` for the Komikku file.
- Download: the phone's last upload, with this Profile's newer changes written in (and manga or
  categories only Inkreel has added to it). The first time, with no upload yet, the Profile's
  Library as a fresh file.
- Upload: the phone's newer changes go into the Profile; the bytes are kept as the base for the
  next download. Every upload is merged change by change, never taken wholesale.

**Conflicts:** the newest change wins wherever Komikku's version counters allow. When Inkreel's
copy is newer it writes the version one above the phone's so the phone takes it; on a tie the
phone keeps its own first, so a change can take one extra sync to settle.

**Other computers:** the phone's changes land in the Profile like any change made there, so folder
sync carries them on.

## Left to the builder (calls made here, to check)

- The port (a fixed default in the range the firewall allows, shown in Settings) and which
  address to show (the computer's address on the home network).
- The HTTP server library (small, Apache-2.0-compatible) and threading: each request opens the
  Profile's database on its own connection, as background sync does.
- ETags: a hash of the bytes served; how a 304 is decided so Komikku never overwrites changes it
  hasn't seen.
- How the phone's changes are stamped for folder sync (the phone's own times, so they compete
  fairly with the computers' changes).
- How new manga, categories and history are added to Komikku's file while every unknown byte is
  kept (appending to the protobuf's repeated fields).
- Komikku's exact merge rules for Library entries, categories and history (`SyncService`), read
  from its source before writing the bridge.
