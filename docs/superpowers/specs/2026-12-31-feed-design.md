# Feed in Browse

Approved by the user 2026-12-31 ("B, keep it in B, if later needed we will move it"). Item 6 of 1.4 (`docs/PROGRESS.md`), a Komikku feature. A medium feature.

**Why.** Open Inkreel and see what's new on the Sources you follow without opening each one and running the same search again. The same Feeds exist on the phone (Komikku), so they should travel with Backups and Sync.

**Goals**
- A Feed page inside Browse: one row per Feed, each a strip of covers from one Source's Latest list or one saved search.
- Add, reorder and remove Feeds. Per Profile.
- Feeds travel in Backups in Komikku's format (field 610), and through both kinds of Sync.

**Non-goals.** Komikku's per-Source feed page (its `global = false` feeds; kept and passed on, never shown), notifications for new Feed items, a "hide what's in my Library" switch, a Popular choice (Komikku has none: see below).

**Anti-goals.** A Feed made on the phone must survive the trip through Inkreel unchanged. Opening Browse must not hit every Source: Feeds load only when the Feed page is opened.

## Approaches

- **A. Its own tab.** One click from anywhere, but a ninth tab makes every tab narrower.
- **B. Inside Browse (picked by the user).** A "Sources | Feed" switch at the top of Browse's Source list, as Komikku has it. No new tab, one more click. If it turns out to be used a lot it can move to a tab later; nothing in the storage depends on where it's shown.

## Design

```
[Search all sources for a title…]                         [Search all]
[Sources] [Feed]                                  [+ Add Feed] [Refresh]
─────────────────────────────────────────────────────────────────────
(icon) MangaDex · Latest            English   20 found      ↑ ↓ ✕
[cover][cover][cover][cover][cover][cover] …            (scrolls sideways)
(icon) MangaDex · Completed romance English   Loading…      ↑ ↓ ✕
(icon) Comick · Latest              Its Extension isn't installed  ↑ ↓ ✕
```

- **Where**: the Source list's section row gets two chips, Sources and Feed. Which one was open is remembered for the session with the rest of Browse (`Session::browse_view`), not saved.
- **A row**: Source icon, "*Source* · Latest" or "*Source* · *saved search name*", language, status, then ↑ ↓ ✕ (our call: buttons, since every row already has its controls visible and a right-click menu would hide them; ✕ asks "Remove this Feed?" in the row).
  - Clicking the title opens that Source in Browse on that listing: Latest (Popular when the Source has no Latest), or the saved search run as from its chip.
  - Clicking a cover opens the manga, with Back returning to the Feed. Manga in the Library say "In Library".
  - The strip is the first page of results, without duplicates (same URL), as Komikku.
- **Add Feed**: a panel in place of the rows. Pick a Source (the Profile's language and 18+ setting apply, as on the Source list), then "Latest" (labelled "Popular" when the Source has no Latest) or one of that Source's saved searches. Choices that are already a Feed are shown as added. Up to 20 Feeds; at 20, Add Feed is off and says why.
- **Loading**: when the Feed page is first opened in a session, and on Refresh. Five rows at a time, 40 s each, as "Search all". Kept while the Profile is open, also across tabs. A new Feed loads at once.
  - Extension not installed: the row says so and isn't asked.
  - A failure shows the first line of the reason and a Retry on that row.
  - Saved-search filters that no longer match the Source are skipped, and the row says how many.
- **Deleting a saved search** removes its Feeds (as Komikku).
- **Empty**: "No Feeds yet. Add a Source's Latest list or one of your saved searches."

## Komikku compatibility (facts, checked 2026-12-31 against komikku-app/komikku master)

- `Backup` field `610 repeated BackupFeed`. `BackupFeed`: `1 source: int64 = 0`, `2 global: bool = true`, `9 savedSearch: BackupSavedSearch? = null` (3–8 unused). The saved search is **embedded whole**, not referred to; `BackupSavedSearch` as in the saved-searches spec.
  - `global` defaults to **true**, so on the wire `false` must be written and absent means true. In prost: `optional bool`, read with `unwrap_or(true)`, always written.
- Table `feed_saved_search(_id, source, saved_search NULL → saved_search._id ON DELETE CASCADE, global, feed_order)`. NULL saved search = the Source's Latest, or Popular when it has no Latest. New feeds go last.
- Restore (`FeedRestorer`): a feed without a saved search is skipped when a feed for that Source exists; one with a saved search is skipped when the same source, global, name, query and filters exist. A missing saved search is created.
- At most 20 global feeds (the add dialog's check). Rows follow `feed_order`. Field 610 carries no order: a Backup lists feeds in `feed_order`.

## Storage (our call)

`profile.db`, added with `CREATE TABLE IF NOT EXISTS`:

```sql
CREATE TABLE IF NOT EXISTS feed (
    id           INTEGER PRIMARY KEY,
    source       INTEGER NOT NULL,
    saved_search INTEGER REFERENCES saved_search (id) ON DELETE CASCADE,  -- NULL = Latest
    global       INTEGER NOT NULL DEFAULT 1,
    position     INTEGER NOT NULL DEFAULT 0
);
CREATE UNIQUE INDEX IF NOT EXISTS feed_one ON feed (source, IFNULL(saved_search, 0), global);
```

`inkreel_core::feed`: `feeds()` (global ones, by position, with the saved search joined), `add_feed`, `move_feed(id, up)`, `remove_feed`, `feed_count`.

## Backups

- **Create**: every feed, global or not, by position, with its saved search embedded.
- **Restore** only adds. A feed's embedded saved search is matched by Source and name (Inkreel's saved searches are unique by those; the local one wins) and created if missing. A feed already here (same Source, saved search, global) is skipped; a Latest feed is skipped when the Source already has one of the same `global`. The summary counts Feeds added. No cap on restore.

## Sync

- **Between computers**: a register per feed, key `f | source | global | saved search name (lowercased, empty for Latest)`, value `[position]`. Applied after saved searches, so the search exists; a feed whose saved search isn't here yet is left for a later sync. Removal carries over like saved searches.
- **Phone** (changed while building, 2026-12-31): Komikku's own sync doesn't pass Feeds on. Its merge (`SyncService.mergeSyncData`) leaves field 610 out, so every file the phone uploads after a merge has no feeds, and what it restores from the merged file has none either. So:
  - Feeds in the phone's file are taken when they're there (a file uploaded as the phone had it, like its first), saved search included. They go after Inkreel's own, in the file's order.
  - Absent from the file is never a removal. A Feed removed here stays removed here while the file still lists it.
  - Inkreel's Feeds are **not** written into the phone's file: the phone would never read them, and its next upload would drop them, so every sync would send them again. To put Feeds on the phone, restore a Backup there.

## Testing

Unit tests for storage, Backup both ways with the wire bytes checked against the numbers above, and both sync paths. The page itself in the virtual display with a real Source, both themes. Autopilot: `feed open|sources`, `feed add <source> [saved name]`, `feed up|down|remove <n>`, `feed refresh`, `waitfor feed`.

## Left to the builder

Row and panel styling (follow "Search all"'s rows, `screens/search.rs`), how the session keeps loaded rows, exact wording of statuses.
