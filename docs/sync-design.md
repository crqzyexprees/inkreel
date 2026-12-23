# Sync between copies of Inkreel: design for review

Status: working version on branch `big-bets/job-08` (2026-12-23), with a Settings entry
(folder, key, Sync now). Please try to break it; "What is not promised" lists what we already know.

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

Only chapters that were ever opened, read or bookmarked have a register. Removal records are
kept for good (they are a few dozen bytes each).

**Change tracking** (`crates/core/src/sync/store.rs`): the table `sync_reg` holds the state as
last noted. Before each sync Inkreel compares the Library with it and stamps what differs.
Nothing that writes the Library had to change, so no present or future write path can forget to
record a change. The stamp's time is the time the Library itself recorded (last read, added to
Library) when there is one, otherwise the time the difference was noted.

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
  nothing. (Linux only so far: `/proc/uptime` and the boot id.)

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
Library is), and when each was last written. They cannot tell a hidden Profile's file from a
second device's. They can delete files or put old ones back; that loses nothing the devices
still hold, and old files change nothing.

**Not protected:** the key is kept in the Profile's own database on each device, which is not
encrypted (Profile encryption is parked). Someone who can read your disk can read your Library
anyway.

## What is measured (2026-12-23, this branch)

`cargo run --release -p inkreel-core --example sync_sim -- 1000000 3`: random schedules against
the real merge and file code (2–4 devices, up to 5 items, 40 steps, then everyone syncs twice),
judged by a separate record of who had seen what.

| run | schedules | ended different | lost a change its author had seen | damaged file accepted | final value not the last by real time |
|---|---|---|---|---|---|
| faults + clocks up to two years wrong | 1,000,000 | 0 | 0 | 0 | 397,132 (39.7%) |
| faults, right clocks | 100,000 | 0 | 0 | 0 | 0 |
| no faults, right clocks | 100,000 | 0 | 0 | 0 | 0 |
| Komikku's tie rule, no faults (comparison) | 100,000 | 53,662 (53.7%) | 0 | 0 | 72,558 (72.6%) |

The main run held 18,750,466 changes, 21,201,843 syncs, 2,168,805 crashes, 27,509,978 skipped
files (another Profile's, cut-off, damaged, half-written) and 2,398,678 restores of an old
copy. The schedules are far busier than real use, and they exercise the merge and the files,
not the database layer; that has its own tests (two and three real Profile databases, random
use, cut and stale files).

`--example sync_bench`: two real Profile databases, a made-up 10,000-manga Library (30 chapters
each, 10 read; 120,008 registers), on a busy shared machine: first sync 4.3 s and a 1,441,832
byte file; an empty device takes everything in 10.3 s; a normal sync after reading one chapter
2.5 s on each side, rewriting the whole file; nothing new: about 2 s, nothing written.

## What is not promised

- **Wrong clocks and changes made apart.** If two devices change the same chapter without
  syncing in between, the later clock wins. A device whose clock is far ahead wins such races
  until the others have synced with it once.
- **Reading Time** of the same chapter read on two devices apart is one device's figure, not
  the sum.
- **The number of files in the folder changes as you read** (a small file per sync that had
  changes), so someone watching the folder can count syncs that had changes, per device file
  set they cannot tell apart from another Profile's.
- **Not synced yet:** Edit info, Trackers, saved searches, page bookmarks, Local Library
  places, per-manga reader settings, Source settings. A category rename is a removal plus a
  new category.
- **A chapter the Source drops and later lists again** comes back unread on that device, and
  that counts as a change.
- **Direct connection** between two devices (no folder) is not built.

## The bridge to Komikku

Komikku's sync file (`backup.proto`) is **not encrypted**, and its merge keeps the phone's copy
when the version counters tie; neither can be changed from here. `crates/tachibk` now reads and
writes the fields its merge uses (manga 106 and 109, chapter 11 and 12, category 601–603), and
`crates/core/src/sync/komikku.rs` has the rule for one chapter: if the phone's change is newer
Inkreel takes it; if Inkreel's is newer it writes the chapter with a version one above the
phone's, so the phone takes it.

Plainly:

- With **one** Komikku phone, that rule lets both sides end the same with the newer place
  (tested against a model of Komikku's rule, not the app).
- With **two or more** Komikku devices, they can still tie against each other and never agree;
  Inkreel only sees the file, which is whichever phone uploaded last.
- Anyone who can read the folder can read the phone's Library. The app must say so where the
  bridge is switched on.
- Reading and writing the whole file from a Profile, and a run against a real Komikku build,
  are not done. The category field numbers come from SyncYomi's `backup.proto` as noted in
  `docs/PROGRESS.md`; they were not checked against Komikku's source again.
