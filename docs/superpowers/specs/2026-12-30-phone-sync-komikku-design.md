# Sync with the phone (Komikku over WebDAV)

**Mostly already built:** phone sync was built on branch `phone-sync` on 2026-12-28 (its design: `docs/superpowers/specs/2026-12-28-komikku-phone-sync-design.md` on that branch), with both modes (Inkreel is the server, My own server). This draft was written on 2026-12-30 before that was noticed. What it adds to the branch:
1. Edit info and saved searches travel to and from the phone (the branch carries Library, places, history and categories).
2. My own server: a check every 5 minutes while a Profile is open.
3. The first sync shows what it will do and waits for Go.
4. More than 10 removals in one sync wait for Go.
5. A part missing from the whole file (a Komikku sync option turned off) counts as not sent.
6. A README section for running a WebDAV server on a Linux laptop.

The user's choice A (keep Inkreel's change when the phone won't take it) is the branch's rule already.

Draft 2026-12-30. Builder check done; the user chose A for changes the phone won't take. Next step of Sync in `docs/PROGRESS.md` ("Planned next" → 1. Sync → *Next: the phone*). Builds on the computer-to-computer sync (`docs/sync-design.md`) and the bridge code in `crates/core/src/sync/komikku.rs`.

**Why.** The user reads on the phone in Komikku and on the laptop in Inkreel, and wants both to stay in step. Komikku can't read Inkreel's own sync folder, but it can sync one file over WebDAV, so Inkreel learns to read and write that file.

**Decided by the user (2026-12-30)**
- Inkreel connects to **any WebDAV server** the person chooses.
- The user's own server runs **on their laptop**, so the phone syncs only while the laptop is on. That's accepted.
- **A manga added on the phone shows up in Inkreel by itself** (and the other way round).

**My reading (shown to the user, not contradicted):** the laptop server is a separate small program that runs whenever the laptop is on, not part of Inkreel. That way the phone can sync even while Inkreel is closed.

## Goals
- Settings → Sync gets a **Phone (Komikku)** section per Profile: server address, folder, username, password, Test, an on/off switch and a plain warning.
- One sync reads Komikku's file, takes what changed on the phone, and writes back what changed here. It happens at the same moments as the computer sync, plus a check every few minutes while a Profile is open.
- What travels both ways: Library adds and removals, chapter read / bookmark / page, last read time, categories and who is in them, Edit info, saved searches.
- What comes from the phone also reaches the other computers through the folder sync, and the other way round.
- Every part of Komikku's file that Inkreel doesn't change stays **byte for byte** as the phone wrote it.
- A README section that sets up a WebDAV server on a Linux laptop, and a run against the user's real phone.

## Non-goals
- A WebDAV server inside Inkreel.
- SyncYomi or Google Drive (Komikku's other sync services).
- Trackers (parked), Reading Time, Local Library items, novels, Komikku's app and Source settings. All of these stay in the file untouched.
- Deleting or renaming a category across devices. Komikku's file has no record of deletions, and it matches categories by name.
- A timer for the computer-to-computer folder sync (a separate, later change).

## Anti-goals
- **Losing anything on the phone.** Inkreel must never remove something from the file just because Inkreel doesn't know it.
- **Undoing a newer change.** A change made on one side after the other side's change must win, even when Komikku moved its own timestamps for unrelated reasons (a library update touches `last_modified_at`).
- **Popups or a frozen window** when the server can't be reached. That will be the normal case for this user whenever the laptop server is down.

## What Komikku does (read from its master, 2026-12-30)
- **The file.** `WebDavSyncService.kt`: one file `<address>/<folder>/backup.proto`, a plain protobuf Backup (not gzip), default folder `komikku`. GET sends `If-None-Match` (304 means nothing new; 404 means no file yet). After its merge it PUTs the whole file with `If-Match` (412 means someone else wrote first: it shows "Sync conflict" and gives up until next time). It strips the quotes from ETags and sends them back unquoted.
- **Login.** Basic auth. The username and password must not be blank. Plain `http://` is allowed (`network_security_config.xml` permits cleartext; user-added CAs are trusted too).
- **When the server can't be reached,** it shows a sync-error notification every time. Its triggers are on chapter read, chapter open, app start, app resume, and an interval.
- **What goes into the file** (`SyncManager.syncData`): every manga that has a `favorite_modified_at` (in the Library now, or removed from it at some point). A removal appears as `favorite = false` with a newer `favorite_modified_at`. With Komikku's defaults the file also holds app settings and *private settings*, which can include tracker logins. All of it is unencrypted.
- **Its merge** (`SyncService.mergeSyncData`), each side against the file:
  - manga: whole entry by higher `version`; on a tie it keeps its own copy
  - chapters: inside a manga, by higher chapter `version`; on a tie it keeps its own copy
  - Library state (favorite, date added, categories): by newer `favorite_modified_at`
  - categories: by name; a manga's categories are `order` numbers that point into the same file's category list
  - saved searches: their own merge (field 600)
- **After its merge,** the phone restores the manga that differ (`isMangaDifferent`: a chapter version, the manga version, favorite or categories) and sets `favorite = false` on removals.
- **The phone's first sync** (no earlier sync, Library not empty) only uploads; it takes nothing from the file that time.

## Approaches
- **A. Edit the phone's file in place (picked; the user left the how to me).** Read the file, take the phone's changes into this Profile through the same newest-change merge the computer sync uses, then write back only the fields that changed. Manga and categories added here are added at the end of the file. Everything else keeps its exact bytes. This extends `tachibk::raw::patch_file`, which today patches only chapter fields 4, 5, 6, 11 and 12.
- **B. Write a fresh file from this Profile's Backup (`backup::create`).** Least code. But whatever Inkreel doesn't keep (Trackers, Komikku-only fields, its settings, feeds) drops out of the file. Komikku would then see Inkreel's thinner copy as newer, so the phone could lose those things. Ruled out by the first anti-goal.

## Design

### Settings → Sync

    Sync
      Folder  [ /home/…/Sync/inkreel        ]   Key [ ••••••• ] [New key]
      ───────────────────────────────────────────────
      Phone (Komikku)                                     [ On ○ ]
      Server address  [ http://192.168.1.20:8080      ]
      Folder          [ komikku                       ]   (the same as in Komikku)
      Username        [ me                            ]
      Password        [ ••••••                        ]
      [Test]   ✓ Found the phone's file (2.1 MB, written 3 min ago)
      ⚠ Komikku's file is not encrypted: whoever runs this server can read your
        Library, and with Komikku's defaults its private settings (tracker logins).
      [Sync now]   Last sync 2 min ago: 3 changes taken, 1 sent

- Settings are per Profile and stored like the sync key (`setting` table, in the clear in the Profile's database).
- The phone part works without the folder part, and the other way round. **Sync now** runs both, each only if it's set up.
- **Test** does one GET and says plainly what happened: the file was found (size and age), there's no file yet, the username or password is wrong, or the server couldn't be reached.
- The switch is off until the person turns it on, and turning it on is where the warning sits.

### When it syncs
- On opening a Profile, on leaving it, on closing the app (same as the folder sync, same 4-second cap on close), and on **Sync now**.
- **While a Profile is open, every 5 minutes (my call).** Each check is one GET with `If-None-Match`, so it costs nothing when the phone hasn't written. Without it, reading on the phone wouldn't show up in an Inkreel that stays open all day.
- Never two at once. The phone sync and the folder sync share the existing one-sync-at-a-time lock.
- **Connect timeout: 5 seconds (my call),** so closing the app is never held up by a server that's down.

### One sync
1. GET the file.
   - 304: nothing new from the phone. Still go on if this Profile has changes the file doesn't have.
   - 404: stop with "No phone file yet. Sync once in Komikku first." Inkreel never creates the file (my call). The phone's file is the base, so Inkreel never writes a file without the phone's own data in it.
2. Work out what the phone changed: compare the file with what Inkreel **last saw in it** (below).
3. Merge with this Profile, item by item (next section). The phone's changes go into this Profile and are recorded as changes, so the folder sync carries them to the other computers.
4. If this Profile has something newer, patch the file and PUT it with `If-Match` (ETag quoted as the server sent it).
   - 412 (the phone wrote in between): start again from 1, once. If it happens again, give up until next time.
5. Remember what the file now says, and the ETag.

### What Inkreel last saw in the file
Komikku's `last_modified_at` moves whenever a library update touches a manga or chapter. So "the phone's timestamp is newer" doesn't mean "the phone changed this". Instead, Inkreel keeps a small summary of the file as it was at the end of the last sync (per Profile, in its database):
- per manga: favorite, categories, edit info
- per chapter: read, bookmark, page, last read
- the category names and the saved-search names

For each item, the summary holds two things:
- **the phone's value:** the last value the phone is known to hold
- **sent:** a value Inkreel wrote that the phone hasn't taken yet, if there is one

The phone's value moves to what Inkreel sent only once the phone shows it took it. Inkreel seeing its own write in the file proves nothing. (Builder check, 2026-12-30: otherwise a write the phone turned down on a tie would look like a phone change, and Inkreel would undo its own newer change.)

**The file counts as "from the phone"** only when it isn't the file Inkreel itself last uploaded (a different ETag and different bytes). Inkreel's own file, read again, means nothing new.

**In a file from the phone, for each item:**
- **Equals *sent*:** the phone took it. The phone's value becomes *sent*, and *sent* is cleared.
- **Equals the phone's value:** the phone didn't change it. It may have kept its own copy on a version tie. If this Profile's value is different, it still wins: write it again with `version` = file's + 1.
- **Anything else:** the phone changed it.
  - If this Profile also changed it since, or has a *sent* value waiting, it's a real clash and the newer change wins: the phone's `last_modified_at` (or `favorite_modified_at` for Library state) against this Profile's sync stamp. The phone's clock is used as it is.
  - Otherwise it's simply taken.

**Missing isn't removed (my call, from the builder check).** Komikku has a sync option for each part (chapters, history, categories, Edit info, saved searches). With one turned off, that part is simply absent from its upload.
- **A part absent from the whole file** counts as "not sent", never as removals. That means no manga carries chapters, or no categories and no memberships, or no custom fields on any manga, or no field 600. Inkreel takes nothing from that part and writes nothing into it.
- **A manga absent from the file** is never a Library removal. Only `favorite = false` is.
- **Large removals wait for the person.** If one sync from the phone would take more than 10 manga out of the Library, or clear Edit info or categories on more than 10 manga, nothing is written. The last-sync line says what is waiting, and Sync now shows it with **Go**, as the first sync does.

**First sync (nothing seen yet):** every difference counts as a clash and is decided by time. Before the first sync writes anything, it shows what it is about to do and waits for **Go**:

    First sync with the phone
      Adds to Inkreel:   4 manga, 2 categories
      Adds to the phone: 13 manga
      Reading places:    37 taken from the phone, 5 sent to it
      [Cancel]  [Go]

(My call: the libraries on the two sides may be quite different the first time, and this is the moment a surprise would hurt.)

### Item by item

| Item | Phone → Inkreel | Inkreel → phone |
|---|---|---|
| **Manga added to the Library** | New manga goes in through the Restore code for just that manga, so it arrives with its chapters, categories, reading history and Edit info, with no internet needed. If its Source isn't installed it still shows, as after a Restore. The last-sync line says how many need a Source. | Added at the end of the file as a new manga entry built like `backup::create` builds one: favorite true, `favorite_modified_at` = this Profile's time, version 1, chapters, categories, history, Edit info. Komikku restores it at its next sync. |
| **Removed from the Library** | Favorite false here, with the phone's time. | Patch the manga's favorite to false, with `favorite_modified_at` = this Profile's time. |
| **Chapter read / bookmark / page** | Taken as is. | Patch the chapter: `version` = file's + 1, `last_modified_at` = this Profile's time (today's `bridge_chapter` rule). |
| **Last read time** (history) | The later time wins, always: it only ever goes forward, so no clash is possible. | Patch or add that chapter's history entry, and raise the manga's `version` by one so Komikku takes the entry. |
| **Categories** | A new name is added here. Membership changes are applied. | A new category is added to the file's list with `order` = highest + 1. Membership is patched in the manga's category list and the manga's `version` is raised by one. |
| **Edit info** | Taken into `manga_edit`. | Patch the custom fields (602, 603, 800–805) and raise the manga's `version` by one. |
| **Saved searches** | A new one is added. | A new one is added to field 600. |
| Category delete or rename, saved-search delete | not carried (Komikku can't); a rename shows as a new category on the other side | not carried |
| Trackers, Reading Time, settings, feeds, anything unknown | untouched | untouched, kept byte for byte |
| Local Library manga | not taken | not written |

**Raising `version` by one** above the file's value is what makes Komikku take Inkreel's copy of a manga or chapter. When the phone has changed the same manga since it last uploaded, the versions can tie. Komikku then keeps its own copy for one round, Inkreel sees that at its next sync, writes again one higher, and the phone takes it. This is the same two-round settle that `docs/sync-design.md` measured for chapters.

### What the phone won't take (user's choice A, 2026-12-30)
Komikku's restore (`MangaRestorer.kt`, the same in v1.14.3) turns down three changes that come from the file:
- a removed bookmark (it OR-s bookmarks)
- a manga taken out of its only category (an empty category list isn't applied)
- Edit info with every field reset (all-blank custom info isn't applied)

The phone keeps its old value and uploads it again. **Inkreel keeps its own change.** When Inkreel has sent one of these and the phone comes back with its old value, Inkreel marks that item as *the phone disagrees*:
- it doesn't take the phone's value back
- it doesn't send its own again

The two sides stay different for that item until either side changes it again. A real change on the phone after that (a value other than the one it kept) is taken as usual. The same changes made on the phone reach Inkreel fine. I may report this to Komikku as an issue.

### Patching the file
- `tachibk::raw` grows from "patch chapter fields" to:
  - patch fields of a manga entry: favorite 100, `favorite_modified_at` 107, `version` 109, `last_modified_at` 106, categories 17, history entries 104, custom fields
  - patch a chapter (as today)
  - add a manga entry, a category entry or a saved-search entry at the end of the top-level message
- Fields it doesn't touch keep their exact bytes, at every level.
- Write back in the encoding the file came in (Komikku: plain, not gzip).
- **Check before each PUT:** the patched file must decode, and decoding it again must give the same manga, chapters and categories as the intended result. If the check fails, nothing is uploaded and the sync reports an error.

### Errors (shown on the "Last sync" line, logged, never a popup)
- Can't connect or timed out: "Couldn't reach the server. Is it running?"
- 401 / 403: "The server refused the username or password."
- 404: the "Sync once in Komikku first" message above.
- 412 twice: "The phone was syncing at the same time; will try again."
- The file doesn't decode: "The file on the server isn't a Komikku sync file." Nothing is written.

### Several computers
Any number of Inkreel copies may have the phone switch on for the same Profile. Each one patches the file against the version it read, and `If-Match` keeps them from overwriting each other. The README recommends turning the phone switch on in one place, since the folder sync already spreads the phone's changes to the other computers.

### The laptop server (README, "Sync with your phone")
- **Suggested:** `rclone serve webdav` as a systemd user service (`rclone` is in Fedora's repositories).
  - It serves one folder on `--addr :8080`, with `--user`/`--pass`.
  - Fedora Workstation's firewall zone already allows ports 1025–65535.
- Any other WebDAV server works. The section warns about Apache with `mod_deflate`: Komikku's uploads to it fail without any error (komikku#2042).
- In Komikku: Settings → Data and storage → Sync → WebDAV, with the same address, folder, username and password.
- **Order:** sync once on the phone first (it uploads its Library), then on Inkreel, then on the phone again (it takes Inkreel's adds).
- The phone must reach the laptop: same Wi-Fi with a fixed address for the laptop (router setting), or something like Tailscale.
- To cut down the phone's error notifications while the laptop is off, turn off "sync on app start / resume" in Komikku and use an interval.
- **To check while building:** rclone's ETag handling with Komikku's unquoted ETags. Go's WebDAV handler doesn't check `If-Match` on PUT, so a clash can't get a 412. Both sides still hold their own changes and settle at the next sync, but the README should say so.

## Testing
- **Unit tests per row of the table:** a made-up file, a Profile, one sync, then check both sides. Include a clash case, a library-update-only timestamp change on the phone (must not undo Inkreel's change), and the first-sync preview numbers.
- **Byte for byte on a real file:**
  - The user's exported Komikku Backup (needed from the user): decode, patch nothing, and the bytes must be identical.
  - Patch a few fields, and every other byte must be identical.
- **A stand-in phone** (the existing `examples/komikku_bridge.rs`), applying Komikku's merge rules **and its restore rules** (`MangaRestorer.kt`):
  - a bookmark is OR-ed
  - an empty category list isn't applied
  - Edit info with every field empty isn't applied
  - the first sync only uploads

  Tested against a real `rclone serve webdav` on localhost: add on each side, remove on each side, change the same chapter on both sides, a 412 race.
- **The real app in the virtual display** (never on the user's monitors): Settings section, Test, Sync now, the first-sync preview, the error line with the server stopped.
- **With the user:** the real phone against the laptop server, adding a manga on the phone and seeing it in Inkreel, and the reverse.

## Left to the builder
- The HTTP client in core (a small blocking client with rustls; core has none today, and syncs run on plain threads).
- How the "last seen" summary is stored.
- Wording of messages, and where exactly the Phone section sits in the Sync card.
- How a new manga from the phone is fed to the Restore code (one-manga `Backup` or a split-out function).
