# Saved searches in Browse

Approved by the user 2026-12-20 ("sounds right, go with the filters panel"). First of the planned Komikku features (`docs/PROGRESS.md`, "Planned next"). A small feature.

**Why.** The user is moving their phone from Mihon to Komikku. Komikku lets you save a Source's search text and filters under a name and run them again with one tap. The user wants the same in Inkreel's Browse, so they stop setting the same filters by hand on the Sources they browse often, and so the same saved searches exist on the phone and here. Today a Source's filters reset every time it's opened.

**Goals**
- On a Source's page, save the current search text and filters under a name, and run a saved one with one click from the Filters panel.
- Rename and delete saved searches.
- Saved searches belong to a Profile (each Profile has its own) and to one Source.
- They travel in Backups in Komikku's format: restoring a Komikku Backup brings the phone's saved searches in, and a Backup made in Inkreel gives them to the phone. Later, Sync carries them the same way.
- A saved search whose Source changed its filters (after an extension update) still applies what matches, and says how many filters it skipped.

**Non-goals.** The Feed tab (next Komikku feature, which builds on this), saved searches across several Sources, Sync itself (on hold), and saved searches on Sources that have no filters (there's no Filters panel there; a text-only search is one box away anyway).

**Anti-goals.** Saved searches made on the phone must survive the trip through Inkreel unchanged, even parts Inkreel can't apply. A saved search must never tick the wrong filters silently.

## Approaches

- **A. In the Filters panel, like Komikku (picked by the user).** It's familiar from the phone and leaves the top row alone. It takes two clicks: open Filters, then pick a saved search.
- **B. As tabs next to Popular and Latest.** That's one click, but the Source's top row (name, language, tabs, search box, Filters, ⚙) is already full, and it would overflow past two or three saved searches.

## Design

```
Filters                      2 set   Reset   Save   Apply
Saved  [Completed romance]  [Isekai, no harem]
───────────────────────────────────────────────
Genres ▸   Status ▸   Sort ▸ …
```

- **Save** sits between Reset and Apply. It asks for a name, then stores this Source's current search text and filters. If the name already exists on this Source, it asks before replacing that saved search. Save works when there is search text or at least one filter set (our call).
- The **Saved** row of chips at the top of the panel lists this Source's saved searches. It's hidden when there are none (our call).
- **Clicking a chip** fills in the search box and the filters and runs the search right away. The results tab shows the saved search's name in place of "Filtered" / "Search results". If the person then changes anything, the label goes back to normal (our call).
- **Right-clicking a chip** offers Rename and Delete. Delete asks first.
- **When a Source's filters have changed:** each saved filter is applied only if the filter at the same place has the same kind and name (in Groups, the same goes for each item in the Group). A saved dropdown or sort choice follows its option label, because an update can add or reorder options; if the label is gone, that filter is skipped. (Added 2026-12-21 after the final review: matching by position alone could pick the wrong option without telling anyone.) Anything else is skipped, and the panel says, for example, "2 saved filters no longer exist on this Source."
- **Restoring a Backup** adds saved searches the same way it adds everything else. One whose Source and name already exist in the Profile is skipped, so the local copy wins. The restore summary counts the ones added. Komikku itself skips only exact duplicates, but the user approved "same Source and name is skipped".
- **Creating a Backup** includes all of the Profile's saved searches. That includes those for Sources not installed here.

## Komikku compatibility (facts, checked 2026-12-20 against komikku-app/komikku)

- The Backup's top-level field is `600 repeated BackupSavedSearch` (and 610 is Feed, not part of this). `BackupSavedSearch` has: `1 name: string`, `2 query: string` (default ""), `3 filterList: string` (JSON, default ""), `4 source: int64`. Komikku writes `filterList` as `"[]"` when there are no filters.
- `filterList` is Komikku's `FilterSerializer` JSON. It's an array with one object per top-level filter, in order:
  - Every object has `"_type"`, which is one of `HEADER`, `SEPARATOR`, `SELECT`, `TEXT`, `CHECKBOX`, `TRISTATE`, `GROUP`, `SORT` or `AUTOCOMPLETE`.
  - It also has `"name"`, and `"_cmaps"`, which maps each mapped field to its Java class name.
  - **CHECKBOX, TRISTATE, TEXT, SELECT:** `"state"` is a **string** (`"true"`, `"2"`, `"abc"`), and `_cmaps.state` names `java.lang.Boolean`, `java.lang.Integer` or `java.lang.String`. TriState values are 0 ignore, 1 include and 2 exclude.
  - **SELECT:** also has `"values"`, an array of strings.
  - **GROUP:** `"state"` is an array of child objects, which can be `null`.
  - **SORT:** has `"values"` (array of strings) and a `"state"` that is `{"index": n, "ascending": b}` or `null`.
  - **Name mapping:** `_cmaps.name` is `java.lang.String`. HEADER and SEPARATOR carry only the name.
- Komikku applies a saved list position by position (it zips the two lists) and ignores entries it can't apply. Inkreel's checks on kind and name are stricter, but the format it reads and writes is the same.

## Storage (our call)

- Add a `saved_search` table to each Profile's database (the profile schema is applied with `CREATE TABLE IF NOT EXISTS` on every open):
  - `id` is the primary key.
  - `source` is not null.
  - `name` is not null.
  - `query` holds the search text.
  - `filters_json` holds the filters.
  - `(source, name)` is unique.
- `filters_json` stores Komikku's JSON as given. Saved searches that came from the phone pass back out unchanged in the next Backup, even if Inkreel can't apply some of their filters (AUTOCOMPLETE, for example). Inkreel converts only when it saves a search or applies one.

## Left to the builder

- How the name prompt and the right-click menu look, following the app's existing patterns.
- The exact wording of the messages.
- Where to put the JSON conversion. It should sit next to the existing filter model, which already turns filters into what the runner wants.
