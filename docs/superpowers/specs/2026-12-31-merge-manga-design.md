# Merged manga

Item 8 of 1.4 (`docs/PROGRESS.md`), a Komikku feature ("Merge one manga from several Sources into one entry"). A project: it touches the Library, a manga's page, the reader, Library Update, Backups and Sync. Decided by the user 2026-12-31: the manga that were merged are **hidden from the Library** ("hidden is better"). Everything else below is our proposal until approved.

**Why.** The same manga on two Sources is two Library entries, each with gaps: one Source stops at chapter 50, another starts at 40, one goes down for a week. A merged manga is one entry with one chapter list, so the next chapter is there whichever Source has it. Komikku on the phone already has this, and today a merged manga restored from a phone Backup arrives here as an entry with no chapters.

**Goals**
- Merge a manga with the same manga on other Sources into one Library entry: one page, one chapter list, one unread count, one Continue reading.
- The merged manga's Sources are hidden from the Library while merged.
- Choose how repeated chapters are handled, which Source's chapters win, which Source supplies the title and cover; take a Source out again; unmerge.
- Merged manga carry over in Backups both ways with Komikku, and in Sync between computers and with the phone.

**Non-goals.** Merging Local Library items. Merging chapter lists page by page (a chapter is read from one Source). Trackers on a merged manga (Inkreel has no Tracker screen yet; a Source's Trackers stay with that Source's manga). Automatic downloading of new chapters (Inkreel has none; Komikku's per-Source switch for it is kept for the phone, not shown). Suggesting merges automatically.

**Anti-goals.** Reading must never be lost or doubled by merging or unmerging: progress stays on each Source's own chapters. A Backup made here must not make Komikku drop a merge it had. A chapter that exists on two Sources must not count twice in the unread badge (unless the person asked to see every copy).

## Words

- **Merged manga**: the one Library entry. **Its Sources**: the manga it is made of, each on its own Source (in code and in Komikku: *members*, *merged references*).
- **Info Source**: the one of its Sources whose title, cover, author and description the merged manga shows.

## Approaches

- **A. Komikku's model.** The merged manga is a manga row of its own under the made-up Source id **6969**, with a table of references to its Sources. Its chapters are its Sources' own chapter rows, gathered. Backups (field 600) and Sync then carry merges both ways with the phone unchanged. Costs: every place that lists chapters or counts them for a manga has to know about gathering.
- **B. Inkreel's own grouping** (a group id on Library entries, shown as one). Simpler here, but nothing carries to or from the phone and a phone Backup's merged manga would still arrive empty.
- **C. One main Source that borrows missing chapters.** Less to build than A; can't express what Komikku stores, so a round trip through Inkreel would change the phone's merges.
- **Picked: A** (our call; the user handed over the how), because the point of 1.4's Komikku features is that they carry over.

## Design

### Merging

- A manga's page has a **Merge** button (not on Local Library items, not on a manga that is one of a merged manga's Sources: that one's page is reached from the merged manga).
- It opens **Search all sources** for the manga's Source title, with the way back to the page (the mechanism Similar titles added) and a line at the top: "Pick the same manga on another Source to merge it with *Title*." The manga itself and Sources already merged into it are marked and can't be picked.
- Clicking a result asks: "Merge *Result title* (*Source*) into *Title*?" **Merge** / Cancel. It doesn't open the result.
- Merging a plain manga **A** with **B** (as Komikku does):
  - A merged manga is made: Source 6969, A's address, A's title, cover and details; in the Library; in A's categories.
  - Its Sources are A (the Info Source) and B. A and B keep their own categories, progress and history.
  - B is put in the Library by merging (in A's categories) when it wasn't in it. Decided from the user's "it's a true sync" (2026-12-31): Komikku's sync only carries manga that are in the Library, so otherwise the phone never gets B. B is hidden here; on the phone it shows as an entry of its own next to the merged one, as Komikku's own merges do.
  - A's Edit info, picked cover, Reading Mode and chapter sort are copied to the merged manga, so a customised manga doesn't reset by merging.
  - If a merged manga with A's address already exists (A was merged before): in the Library, it is reused and B is added to it; out of the Library, it is deleted and made afresh (Komikku's rule). The question says which. A result that is already a Source of another merged manga is refused in the question itself (no Merge to press), not after it.
  - A result that is already a Source of another merged manga is refused ("Already part of *Title*"). If the phone sends such a case, both are kept and the manga opens the oldest merged manga that's in the Library.
  - The page shown becomes the merged manga's.
- Merging from a merged manga's page adds the result as one more Source. A Source that's already in is refused ("Already merged").
- Duplicates default: a merge made here starts in **By priority** (below). Komikku's own default is "show every copy"; merges that come from the phone keep whatever they had.

### The Library and the other lists

- Everything in this section, and the missing Merge button on a Source's own page, applies only while the merged manga is **in the Library**; out of it, its Sources behave as plain manga again.
- A manga that is a Source of a merged manga **in the Library** is not shown in the Library, Home, or the Library's counts and filters. Setting (Settings → Library): "Show a merged manga's Sources in the Library too", off.
- The merged manga's badge counts, "started", "downloaded", "bookmarked" and last-read come from its gathered chapter list (after duplicates are handled).
- History, Stats (Library count, Reading Time by manga), "Failing to update" and the Download queue list a Source's chapter under the merged manga and open the merged manga's page; History's Remove covers all its Sources. A Source's cover in Browse, Search all, a Feed or Similar titles still shows "In Library".
- Opening a Source's manga from Browse, a Feed or a search result when it's part of a merged manga opens the merged manga's page.

### The merged manga's page

```
Title                                         (the Info Source's, or edited)
Author · Merged: MangaDex (EN), Comick (EN) · Ongoing
[Continue] [In Library ✓] [Categories] [Edit info] [Sources ▾] [Refresh]
…
Ch. 98   MangaDex    2 days ago
Ch. 97   MangaDex
Ch. 51   Comick      (MangaDex doesn't have it)
```

- **One chapter list**: each row says which Source it's from. Sorting, filters, bookmarks, downloads, mark as read and "mark previous as read" work on it as on any manga. Its default order is by chapter number (a Source's own order means nothing across Sources).
- **Duplicates**: the four modes Komikku has (stored as its numbers, on the merged manga):
  - *Show every copy* (0).
  - *By priority* (1): Komikku's rule exactly: going through the Sources in order, a chapter is skipped when a Source **before it** already gave that chapter number. So two scanlators' versions on one Source both stay. Chapters without a recognised number are all shown.
  - Hidden scanlators: each Source's own list applies to its chapters, and the merged manga's list to all, before duplicates are handled (so another Source's copy fills the gap).
  - *Only the Source with the most chapters* (2).
  - *Only the Source with the highest chapter* (3).
- **Reading across copies** (our call; Komikku tracks each copy separately): a shown chapter counts as read when it or a hidden copy of it (same chapter number, another of the Sources) is read, and marking it read or unread marks its hidden copies too. So changing the order or reading on the phone from another Source doesn't bring chapters back as unread. Finishing a chapter in the reader writes only that chapter (the rule above does the rest); a chapter bookmark or a Download on any copy shows on the visible row, and deleting downloads covers the copies; the page reached is not shared between copies; "Resume" goes by chapter number.
- The merged list is always based on chapter number, newest first: a saved "Source order" sort is treated as "by number" for a merged manga. The reader takes the Source from each chapter.
- **Sources ▾** panel: one row per Source with ↑ ↓ (the priority order), "Info" (pick the Info Source), "Check for new chapters" (on/off), "Open" (that Source's own page: its settings, Migrate, Open in browser), "Remove". Above them the Duplicates choice. Below: **Add a Source** (the Merge search) and **Unmerge**.
- **Refresh** refreshes every Source that has "Check for new chapters" on; the Info Source's details are copied to the merged manga. One Source failing doesn't stop the others; the page says which failed.
- **Edit info** works as on any manga (it lays over the Info Source's values). **Similar titles** and the author click use the Info Source's title and Source. **Migrate** isn't offered on a merged manga (migrate one of its Sources from that Source's page).
- **"In Library ✓"** off takes the merged manga out of the Library with its Sources. It stays one manga, reached through them (decided 2027-01-01): its Sources open it (the Sources panel's Open aside), History shows it, and "In Library" puts it back with its Sources, edits, order and mode. While it's out its Sources don't show in the Library on their own (Komikku leaves them in its Library when it's taken out there) and Library Update doesn't check them. Merging with it or one of its Sources puts it back too; the question says so.
- **Remove** (a Source): asks first. Its chapters leave the list; the manga itself is untouched and shows in the Library again if it's in it. The last Source can't be removed (Unmerge instead). Removing the Info Source makes the next one the Info Source.
- **Migrate** on one of its Sources (from that Source's page): the merged manga's reference moves to the new manga (same place in the order, Info and updates setting), which joins the Library only if the old one was in it. "Copy" leaves the merge alone.
- **Unmerge**: asks first, saying that edits and categories given to the merged manga go with it. The merged manga is taken out of the Library and its references removed (in Sync that is what travels; the row itself goes once nothing refers to it); its Sources show in the Library again. If it was in the Library and none of them is, the Info Source is added to it, in the merged manga's categories, so the manga doesn't vanish.

### Reading, updates, downloads

- A chapter is read from its own Source. Next and previous chapter in the reader follow the merged list, across Sources. Progress, bookmarks and history are written to the chapter's own manga, as now.
- **Library Update** checks a merged manga in the Library through its Sources that have "Check for new chapters" on (in the Library themselves or not), each once even if it's also in the Library on its own with the setting on. New chapters are reported under the merged manga, counting only chapters that appear in its list. Each Source's own status decides whether a finished one is skipped. Failures are kept per Source and shown under the merged manga. Source 6969 is never treated as a missing Extension: wherever Extensions are counted or offered, a merged manga stands for its Sources.
- **Downloads** are per chapter and stay with the chapter's own manga and Source (folders as now).
- A Source whose Extension isn't installed: its chapters stay listed (they're stored), reading one says the Extension is missing, as for any manga.

### Backups (Komikku's format)

- **Create**: a merged manga is always written, in the Library or not (it has no history of its own to qualify by). It is written as Komikku writes it: a manga with Source 6969 carrying its references (field 600: info, updates, duplicates mode, priority, downloads, merged address, Source's address, Source id), including Komikku's reference to itself (Source 6969, priority −1, where the duplicates mode lives). Every one of its Sources is written as a manga of its own, in the Library or not, so Komikku finds it (Komikku drops a reference whose manga isn't in the file).
- **Restore** (adds, never removes, as now): merged manga are restored after everything else. A reference is matched to a manga by address and Source id. If that manga isn't here, a bare one is made (not in the Library, the merged manga's title) so the reference holds and a Refresh fills it in. A reference already here keeps its settings.
- A merged manga restored without its Sources' Extensions shows its stored chapters, or none, and says which Extensions are missing (the existing "Install all" offer covers them).

### Sync

- **Between computers**: the merged manga is a manga like any other (Library, categories, edits). One register per merged manga holds its Info Source and Duplicates mode (so two computers can't end with two Info Sources); one register per reference holds updates on/off, priority and downloads, and carries the Source manga's title and cover so a bare manga can be made at once when that manga isn't on the other computer (a manga that's out of the Library and unread isn't synced by itself). Two computers adding different Sources both keep them; a removal carries over; equal priorities are ordered by Source id. Unmerge travels as "out of the Library" plus the removals.
- **With the phone** (Komikku): **a true sync, both ways** (the user, 2026-12-31: "a source removed here should be removed from the phone also… if I migrate manga from one source to another it should follow on phone").
  - What Komikku's sync does by itself: it takes one side's whole reference list (the newer entry wins), only ever **adds** references on its side, never changes or removes one it has, and only carries manga that are in the Library. So additions travel both ways unaided; nothing else does.
  - **How a change the phone can't take is sent: the merged manga is re-issued.** When, at a sync, our references differ from the phone's by more than additions (a Source removed, one migrated to another Source, the order, the Duplicates mode, the Info Source or "Check for new chapters" changed), the merged manga gets a **new address** here, and the file carries (a) the merged manga under the new address, in the Library, with the phone's own entry copied whole (categories, edits, notes, Trackers, flags) and our references, and (b) the old address out of the Library. Komikku makes the new one with exactly our references and takes the old one out of its Library. Reading isn't touched: it lives on the Sources' chapters. The old merge stays on the phone, dormant and unseen.
  - The address is only a name to Komikku (its merged Source looks the row up by address + 6969 and reads everything else through the references; read in `MergedSource.kt`). New addresses are the first one plus a counter suffix. **This must be proven on the real phone before the feature is called done**; if Komikku turns out to need the address to be a Source's, the fallback is the limits Komikku has (removals and changes made here don't reach the phone) and the user is told.
  - A Source removed, added or changed **on the phone** arrives here: a reference in the phone's last file and gone from a newer one is a removal (the rule categories already use); a changed one is taken when the phone's entry is the newer.
  - **Migrate** of one of the Sources here: the old manga leaves the Library and the new one joins it (that already syncs), and the merged manga is re-issued with the reference moved.
  - Unmerging here takes the merged manga out of the phone's Library (its Sources show there again).
  - Between computers the merged manga keeps one identity through re-issues (the builder's to arrange: the address change must not read as one manga removed and another added, or edits and categories would be lost).

### Settings

- Settings → Library: "Show a merged manga's Sources in the Library too" (off).

## Left to the builder

- How gathering is done (a query over the references, or in code), and how the Library's counts stay fast with it.
- Where the "which manga should this open" rule lives so that every list uses it.
- The exact order of chapters without a number in the merged list (by upload date among their neighbours is fine).
- Layout of the Sources panel.

## Facts checked 2026-12-31 (Komikku master)

- `source-api/.../exh/source/SourceIds.kt`: `LEWD_SOURCE_SERIES = 6900L`, `MERGED_SOURCE_ID = LEWD_SOURCE_SERIES + 69` → **6969**.
- `BackupMergedMangaReference`: 1 `isInfoManga` bool, 2 `getChapterUpdates` bool, 3 `chapterSortMode` int, 4 `chapterPriority` int, 5 `downloadChapters` bool, 6 `mergeUrl` string, 7 `mangaUrl` string, 8 `mangaSourceId` long; all required. `BackupManga` field **600** `mergedMangaReferences`.
- Table `merged`: `info_manga`, `get_chapter_updates`, `chapter_sort_mode`, `chapter_priority`, `download_chapters`, `merge_id` (the merged manga, cascade), `merge_url`, `manga_id` (the Source's manga, set null on delete), `manga_url`, `manga_source`.
- `SmartSearchMerge`: merged row = `url` of the original, `source = 6969`, details and cover copied, `favorite = true`, categories copied from the original; three references: the original (info, updates on, priority 0, downloads on), the new one (same, not info), and itself (source 6969, updates off, priority −1, downloads off). Originals are not changed. Merging into a merged manga adds one reference; a repeat is refused.
- `MergedMangaReference`: `CHAPTER_SORT_NONE = 0`, `PRIORITY = 1`, `MOST_CHAPTERS = 2`, `HIGHEST_CHAPTER_NUMBER = 3`. `GetMergedChaptersByMangaId` reads the mode from the reference whose source is 6969; by priority: Sources in ascending `chapterPriority`, a recognised chapter number already taken from another Source is skipped, unrecognised numbers always kept.
- `MergedSource.fetchChaptersAndSync`: each reference except its own; the manga found by address + Source or created; chapters fetched only when `getChapterUpdates`.
- `MangaBackupCreator`: references written for manga with source 6969 (all rows for that merged id, its own included). `MangaRestorer`: merged manga sorted last; a reference is skipped when one with the same merged address and Source address exists, or when its manga isn't found; only inserts.
- **Tried on the user's phone 2026-12-31** (Pixel 10 Pro, Komikku 1.14.3, WebDAV sync against a stand-in server over USB, file edited by hand):
  - A merge made in Komikku of a Library manga (Weeb Central) with a MangaDex result: the sync file (plain protobuf, a `Backup`) has the merged manga as source 6969 with the original's address, no chapters, the original's category, and three references exactly as read above (original: info, updates, priority 0, downloads; MangaDex: same, not info; itself: source 6969, priority −1, mode 0). **The MangaDex manga is not in the file** (it isn't in the phone's Library), and the phone's Library shows the original and the merged manga side by side.
  - **Re-issuing works.** File edited to hold the old address out of the Library (version raised) and the same entry under `<address>#2` without the MangaDex reference: after one sync the phone shows one merged manga, "Weeb Central, MergedSource", in the Library, same category, 63 chapters, and the old one is gone from its Library. The file the phone then uploads has both (old: out, all three references kept; new: in, two references).
  - Migrate case: `<address>#3` with the reference pointing at MangaDex instead, plus a bare MangaDex manga in the Library (source, address, title, date added, category, times, version): the phone's uploaded file has it as intended (#2 out, #3 in with the MangaDex reference, the MangaDex manga in the Library). Seen on the phone afterwards: the merged manga reads "MangaDex, MergedSource", in the Library, and the MangaDex manga is in the Library too. Both show 0 chapters: the bare manga carried none and wasn't refreshed there, so chapters arriving with a real sync is still to be shown.
- `SyncService.mergeMangaLists`: keyed by source and address; the higher `version` wins whole, references with it. Not read: Komikku's merge settings screen, `LibraryUpdateJob`.
- Inkreel today: no automatic downloading, no Tracker screen; `tachibk::BackupManga` doesn't read field 600.
