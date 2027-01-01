# Sync between copies of Inkreel: design for review

Status: on `main` since 2026-12-28 (built on branch `big-bets/job-08`), with a Settings entry
(folder, key, Sync now). A Profile with a folder and key also syncs when it is opened and
when it is left or the app closes; a failure there never gets in the way (it is logged and
shown in Settings → Sync). Please try to break it; "What is not promised" lists what we already know.

## What it is for

Read on one computer, carry on at the same page on another. No account and no server: the
devices share any folder (Syncthing, a USB stick, a NAS, a mounted WebDAV or cloud folder).
Each Profile syncs on its own, with its own key (ADR 0003). Whoever holds the folder but not
the key learns nothing about what is read.

## The data: small registers

A Profile's sync state is a map from a key to a register. A register is the latest change to
one small thing: `(time, device, value)`, where the value can be a removal record.

| register | a change to it is | carried along |
|---|---|---|
| manga (`source`, `url`) | in the Library or not | title, author, cover address, … so the other device can show it |
| chapter (manga, `url`) | read, chapter bookmark, page reached, last read, Reading Time | name, number, scanlator, … so the row can be created |
| category (name) | order, flags, hidden; **removal record** when deleted | |
| manga in category | present; **removal record** when taken out | |
| Edit info (manga) | the person's own title, author, artist, description, tags, status, cover address; **removal record** when reset | |
| saved search (`source`, name) | name, text, filters; **removal record** when deleted | |
| Feed (`source`, global or not, its saved search's name or none) | its place in the list; **removal record** when removed | |
| merged manga's settings (`x`, its address) | its Info Source and Duplicates mode; **removal record** when unmerged | |
| Source of a merged manga (`r`, its address, `source`, `url`) | Check for new chapters, priority, download new chapters; **removal record** when taken out | the Source manga's title and cover, so a bare manga can be made at once |

Only chapters that were ever opened, read or bookmarked have a register. Removal records are
kept for good (they are a few dozen bytes each).

**Merged manga.** The merged manga itself (Source 6969) has the manga, category and Edit info
registers any manga has; its Sources and settings are the two kinds above. The Sources' order
is their priorities as stored, never renumbered when changes arrive (equal ones, when two
computers each added a Source, go by Source id and address, the same everywhere): a number that
changed on a computer is a change made there, so settling can't undo a removal made elsewhere.
A Source added gets the highest priority + 1. Settings that arrive before any of their Sources
wait for them rather than read as removed. A merged manga whose last Sources were removed on two
computers (each the ones the other kept) is taken apart as Unmerge does, not left in the Library
with no chapters. A computer updated from a build without merged manga makes, once, the merged
manga it was sent and kept registers for, rather than sending removals for them.

**Change tracking** (`crates/core/src/sync/store.rs`): the table `sync_reg` holds the state as
last noted. Before each sync Inkreel compares the Library with it and stamps what differs.
Nothing that writes the Library had to change, so no present or future write path can forget to
record a change. The stamp's time is the time the Library itself recorded (last read, added to
Library) when there is one, otherwise the time the difference was noted.

A device's **first** look at its Library is different: what is already there is old news, not
a change made now (two computers that each restored the same phone Backup both have it). It is
stamped with the Library's own time where there is one, otherwise as early as can be. So it
can't undo what another device changed after syncing (a category deleted there stays deleted),
and what only this device has still spreads, since nothing competes with it.

## The merge

Per register, the larger `(time, device, value)` wins. That order is total, so merging is
commutative, associative and idempotent: any devices that have seen the same files hold the
same state, in whatever order and however many times they read them, old copies included.

A change made on a device is stamped `max(shared time, time of the stamp it holds + 1)`.
So a change always beats everything its device had seen for that register, **whatever the
clocks say**. That is the promise "no newer change is lost": if you changed something on a
device that already had the other change, yours stays. No wall clock is involved in that.

When two devices change the same register without having seen each other's change, there is
no order to recover: neither knew of the other. The later **shared time** wins, on every
device alike. Shared time (`SharedClock`) is the device's clock plus an offset that only moves
forward:

- to the newest stamp seen in any file, so after devices have synced they count from the same
  point, whatever their own clocks say;
- over a backwards jump of the device's own clock;
- and while the computer stays on, the time that passed is taken from its time-since-start
  (which nobody sets, and which counts sleep), so setting the clock while it is on changes
  nothing. (Linux: `/proc/uptime` and the boot id, run. Windows: `GetTickCount64` and the
  registry's boot counter, written but not compiled or run yet. macOS: `mach_continuous_time` and
  `kern.bootsessionuuid`, written but not compiled here.)

What is left: a clock that is wrong when the computer starts and before it has synced. A
change made then can beat, or lose to, a change made on another device at about the same time
without either having seen the other. Both devices still agree on the result.

## The files

Each device writes only its own files (to a temporary name, then renamed), so folder tools
never see two writers on one file: one file with its whole state, then a small file per sync
holding only the registers that changed (4 KiB for a few chapters). When the small files have
added up (24 of them, or an eighth of the state) the whole state is written again and they
are deleted. Any file is just a set of registers, so a reader doesn't need to know which is
which or whose: it merges every `*.inksync` file it has not merged before (it remembers each
by name, length and the 24 random bytes every write starts with), its own included, saves to
its database in one transaction, then writes its changes.

- A half-written, damaged or foreign file fails authentication and is skipped; it is tried
  again next time. A stale or duplicated ("conflicted copy") file is harmless: merging old
  state changes nothing.
- A crash before the database transaction commits leaves nothing changed; after it, the file
  is rewritten at the next sync.
- A device restored from an old copy of itself gets back everything it had synced, from its
  own file and the others'.
- A new key: the device writes its whole state again under it, and deletes its own files
  under the old one, which nothing with the new key could read.
- The folder must already be there, and its full path given: a sync never makes it, so a
  network drive that isn't mounted fails the sync ("The folder isn't there") instead of
  filling a folder of the same name on the local disk. A file over 256 MiB is skipped unread.

## Encryption

```
file  = nonce (24 random bytes) ‖ XChaCha20-Poly1305(key, nonce, plain)
plain = format (1 byte) ‖ compressed? (1) ‖ length (8) ‖ body ‖ zero padding
body  = the registers, DEFLATE-compressed when over 1 KiB
```

- Cipher: XChaCha20-Poly1305 from the RustCrypto `chacha20poly1305` crate 0.10 (MIT or
  Apache-2.0; audited by NCC Group in 2020). Nothing here is home-made: one AEAD call per file,
  a fresh random 192-bit nonce per file from the operating system.
- Key: 256 random bits per Profile, made on the first device and shown as 64 hex digits to copy
  to the others. No password, so nothing to guess; no key derivation, so nothing to tune.
- Nothing is outside the encryption: no magic number, no version, no Profile or device name.
  File names are 128 random bits. A hidden Profile's file looks like any other device's file.
- Size: padded to 4 KiB, then to one of eight sizes per doubling (at most 12.5% padding).

**What someone holding every file can still see:** how many files there are (devices ×
Profiles that sync there, not which is which), each file's rough size (so roughly how big a
Library is), and when each was last written. The files don't say which belong to a hidden
Profile, but someone who knows how many computers you have can count one set of files too
many, and when you switch Profiles the one left and the one opened both write within seconds,
which ties them to one computer. So a hidden Profile's own Sync card (shown only inside it)
asks for a folder of its own. They can delete files or put old ones back; that loses nothing
the devices still hold, and old files change nothing.

In the app, a sync's outcome (a message, an error, the Library reloaded) only ever reaches the
Profile it was for: one that ends after its Profile was left is dropped, so a hidden Profile's
sync never shows on the picker or in another Profile.

**Not protected:** the key is kept in the Profile's own database on each device, which is not
encrypted (Profile encryption is parked). Someone who can read your disk can read your Library
anyway.

## What is measured (2026-12-23, this branch)

`cargo run --release -p inkreel-core --example sync_sim -- 1000000 3`: random schedules against
the real merge, clock and file code (2–4 devices, up to 5 items, 40 steps, then everyone syncs
twice), judged by a separate record of who had seen what. Clocks are set wrong about twice per
schedule, by seconds, days or up to two years.

| run | schedules | ended different | lost a change its author had seen | damaged file accepted | final value not the last by real time |
|---|---|---|---|---|---|
| faults + wrong clocks (half set while off, half while on) | 1,000,000 | 0 | 0 | 0 | 243,952 (24.4%) |
| … all set while the computer is off (worst case) | 50,000 | 0 | 0 | 0 | 17,048 (34.1%) |
| … all set while the computer is on | 50,000 | 0 | 0 | 0 | 4,006 (8.0%) |
| … with raw device clocks instead of the shared clock (the first design) | 50,000 | 0 | 0 | 0 | 19,739 (39.5%) |
| faults, right clocks | 50,000 | 0 | 0 | 0 | 0 |
| Komikku's tie rule, no faults (comparison) | 50,000 | 26,648 (53.3%) | 0 | 0 | 36,139 (72.3%) |

The last column is only ever two changes neither of whose authors had seen the other (the
"lost" column is the other case, and is 0). The schedules are far busier than real use, and
they exercise the merge, clock and files, not the database layer; that has its own tests (two
and three real Profile databases, random use, cut and stale files).

`--example sync_bench`: two real Profile databases, a made-up 10,000-manga Library (30 chapters
each, 10 read; 120,008 registers), on a busy shared machine: first sync 2.8 s and a 1,441,832
byte file; an empty device takes everything in 6.8 s; a normal sync after reading one chapter
0.8 s and a 4,136 byte file on the device that read; nothing new: 0.6–1.6 s, nothing written.

The real app was driven on two data folders through one shared folder (Settings → Sync on
both); the second opened the manga at the page the first had reached.

## What is not promised

- **Closing the app waits up to 4 s for its sync** while another sync is still running (one
  at a time across all Profiles), and the window doesn't redraw meanwhile. Normally a sync
  takes well under a second; a network drive that stopped answering is the slow case.
- **The write lock is held for the whole sync** (noting changes, merging, saving): 0.6–1.6 s
  at 10,000 manga when nothing changed, about 7 s for an empty device taking everything. A
  page turn saved meanwhile waits for it (up to 5 s). Noting changes outside the lock and
  taking it only to save is left for later.
- **A Restore after a Profile has synced** counts as changes made now: a category another
  computer deleted, or chapters it marked unread, can come back from the Backup. Restoring
  before the Profile first syncs is safe (its first sync treats the Library as old news).
- **Two computers that changed the same thing before either first synced** (say, both
  restored the same Backup, then each changed it): which change survives is decided by the
  devices' random ids, not by which was made later. Both still end the same.
- **Something deleted before its device first synced** comes back from a device that still
  has it: the deleting device never recorded the deletion. Deleted after a first sync, it
  stays deleted.
- **Wrong clocks and changes made apart.** If two devices change the same chapter without
  syncing in between, the later clock wins. A device whose clock is far ahead wins such races
  until the others have synced with it once.
- **Reading Time** of the same chapter read on two devices apart is one device's figure, not
  the sum.
- **The number of files in the folder changes as you read** (a small file per sync that had
  changes), so someone watching the folder can count syncs that had changes, per device file
  set they cannot tell apart from another Profile's.
- **Not synced yet:** Trackers, page bookmarks, Local Library places, per-manga reader
  settings, Source settings, a picture file picked as a cover. (Edit info, saved searches
  and Feeds are synced, with removal records. A Feed is written after its saved search, since
  it points at one; with the phone, Feeds are only taken: see "Phone (Komikku)".) A category rename is a removal plus a
  new category.
- **A chapter the Source drops and later lists again** comes back unread on that device, and
  that counts as a change.
- **Direct connection** between two devices (no folder) is not built.

## Phone (Komikku)

Settings → Sync → **Phone (Komikku)**, per Profile: *Off*, *Inkreel is the server* or *My own
server*. Komikku (v1.14.3) keeps its WebDAV sync as it is: it downloads `backup.proto`, merges
it with its own Library, restores what changed and uploads the merged file with `If-Match`. Its
file is **not encrypted**, and Settings says so beside each choice.

- **Inkreel is the server** (`app/src/phone_server.rs`): while any Profile has it on, Inkreel
  answers WebDAV on port 47821 with that Profile's own username and password (made on first
  use, look-alike characters left out). Settings shows the address, folder `komikku`,
  username, password (New password) and the phone's last sync. Every wrong login is answered
  alike and slowed; a hidden Profile's login works the same and its outcome shows only inside
  it. The file stays on this computer. Inkreel must be open for the phone to sync. Each
  exchange has its own thread (16 at most), 20 s to send its next bytes and 3 minutes whole, so
  a phone that loses its Wi-Fi mid-upload holds up nobody; an upload shorter than it said is
  refused. Its own small HTTP server: tiny_http had no time limits.
- **My own server** (`app/src/phone_client.rs`): Inkreel syncs with the same file on the
  person's WebDAV server when the Profile is opened or left, when Inkreel closes, and with Sync
  now (after the folder). It downloads with `If-None-Match`, takes what the phone changed,
  uploads with `If-Match`, and starts again once if the phone uploaded in between (412). A
  change of address, folder or mode starts afresh with that file. A redirect isn't followed (it
  would turn the upload into a download); the error names the address the server wanted.

How it works (`crates/core/src/sync/komikku.rs`): the phone's file is read into the same
registers as folder sync, against the file the phone uploaded last. Only what the phone changed
since that file is news (a chapter or manga whose `version` went up, newer history, a newer
Library time); the rest is what Komikku restored from Inkreel and is not taken back. A chapter
is read field by field: its read mark, bookmark, place or reading time as the phone had it in
that file wasn't changed there, so this Profile's value stands, and a phone change made after
seeing this Profile's value is stamped after it. What this
Profile knows that the phone's file lacks is written into the phone's own file
(`tachibk::raw::edit`), with `version` and `favoriteModifiedAt` (seconds) set so Komikku's
merge takes it; every other byte, including fields Inkreel doesn't know, stays as the phone
wrote it. What the phone took reaches the other computers through the folder at the next sync.
Checked in the real app with a stand-in phone that follows Komikku's code (read from its
source), both ways and through a second computer (`docs/superpowers/plans/2026-12-28-komikku-phone-sync.md`);
merged manga also with a real phone (Komikku 1.14.3, through a WebDAV server, 2027-01-01).

**Merged manga** (Komikku's, Source 6969). Komikku's sync only ever adds Sources to a merged
manga it has, so a change it can't take (a Source removed or moved to another Source, the order,
the Duplicates mode, the Info Source, Check for new chapters) is sent as a new **issue**: the
same entry at `<first address>#inkreel-<n>`, in the Library, with Inkreel's Sources, and the
old one out of the Library (its Library state only, so the phone keeps its own copy of the rest).
Here it stays one merged manga under its first address; the other computers never see an issue
address. Of the phone's entries for one merged manga the highest issue is current. What the
phone changed (a Source added, removed or moved, the Duplicates mode, the Info Source, Check for
new chapters) is read against what it had when it last saw Inkreel's: its last file, or the issue
it has taken since. It is taken from the current entry, and from an older one the phone changed
before it took the newer issue. A copy from before the phone took the latest issue takes nothing.
Komikku uploads what it merged before it restores it, and its restore drops a Source whose manga
the phone hasn't got. So the file after an issue is read against what was sent less those
Sources (a manga the phone had is in its first file with the issue, or a Source of another of its
merged manga entries there), and no newer issue is sent before it. On the phone's first sync
Komikku only uploads and restores at the next, so a file still holding a Source it can't have
kept waits for one more. An Info Source the phone couldn't keep stays as it is here when the
mode is changed there. A Source it couldn't keep isn't read as a removal, and the
issue isn't sent again while the phone has what it would keep of this Profile's (this Profile's
less the Sources it couldn't keep of that issue: a change made there, a mode or a Source
removed, sends no new issue), or until that manga reaches the phone. The phone's order is its own: a Source it adds goes where it put it, and a Source it
moves only because it added or removed one before it doesn't bring back one removed here. A new
issue carries this Profile's categories and Edit info (none: none), the rest of the phone's
copy as it was. A merged manga made again on the phone after it was unmerged here (out of the
Library, no Sources) arrives whole. With **My own server** the file kept is Inkreel's own
upload, so a download is taken as the phone's only when the server says it changed since (it
answers a download asked with its tag) or it differs from the file kept: read as the phone's,
Inkreel's own file would be taken for what the phone kept of an issue it hasn't had yet. Another
server, folder or mode forgets the issues sent. Restoring a Backup made on the phone takes only
each merged manga's latest issue, at its first address.

What is not promised:

- **Merged manga changed on both sides between two phone syncs.** A category change made on the
  phone to a merged manga that is re-issued before its next sync is lost (the old issue's
  Library state is Inkreel's), and so is taking it out of the phone's Library a moment before
  the change here. A Source removed on the phone while Inkreel changes that merged manga's Edit
  info comes back (Komikku takes the newer copy whole and only adds Sources).
- **A Backup made here** has each merged manga at its first address: restored on a phone that
  has later issues, that address joins the phone's Library next to the latest issue.
- **A Source removed on the phone right after an issue,** when its manga is on the phone but
  not in its Library and no other merged manga there has it, isn't read as removed (it looks
  like one Komikku couldn't keep). It stays here, and can come back in a later issue.
- **A merged manga's old copy uploaded again** (another phone, or an old Backup restored on the
  phone): the issue it lacks is sent again; a change made here to that merged manga meanwhile
  can be undone by the phone's copy.
- **One phone per Profile.** Two Komikku devices on one file can tie against each other and
  never agree; Inkreel sees only whichever uploaded last.
- **Komikku's tie can cost a sync.** When versions tie Komikku keeps its own copy; Inkreel then
  writes a higher version and the phone takes it at its next sync.
- **Removed here, kept on the phone:** a bookmark removed, history cleared, a manga taken out of
  all its categories, or a category deleted here stays so on the phone (Komikku's restore ORs
  bookmarks, keeps the later reading time, ignores an empty category list and never removes
  categories). Inkreel keeps its own change and doesn't send it, so the two settle; the phone
  reading that chapter or manga later doesn't bring it back here, only the phone changing that
  same thing again (bookmarking the chapter again, reading it again, moving the manga).
- **Chapters deleted on the phone can come back on it:** Komikku's merge puts back any chapter
  the server's file still has, with any WebDAV server. Inkreel itself puts back only a chapter
  read, bookmarked or marked on a computer.
- **Changes here are noted when they're made**, not when the phone next syncs: with phone sync on,
  every half minute after a write while a Profile is open and before each sync, so the phone's
  later change wins over them. A change made in the same half minute as the phone's may lose.
- **Categories deleted on the phone** aren't deleted here: Komikku's merge never drops a
  category, so a missing one is an unmerged copy, not a deletion.
- **Chapters nobody touched** aren't sent: the phone gets them from the Source.
- **Feeds only come this way.** Komikku's merge (`SyncService.mergeSyncData`) leaves its Feeds
  field (610) out, so a file it uploads after a merge has none and the phone never reads any
  from the file. Inkreel takes the Feeds a file does have (one uploaded unmerged, like the
  phone's first) and writes none into it: they'd be dropped at the next upload and sent again
  at every sync. A file without Feeds removes none here. To put Feeds on the phone, restore a
  Backup there.
- **After a server's 304** Komikku uploads its own copy unmerged; Inkreel reads it as such and
  takes nothing away for what that copy lacks.
- **Inkreel as the server needs Inkreel open**, and another program on port 47821 stops it
  (Settings says so).
