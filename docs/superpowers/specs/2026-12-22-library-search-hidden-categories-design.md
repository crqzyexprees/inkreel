# Library search and hidden categories

Approved by the user 2026-12-22 ("yes and the hidden categories look good"). Third item of 1.4 (`docs/PROGRESS.md`, "Next step"). A small feature.

**Why (my reading).** The Library search only looks at titles, and every category always takes a tab. Komikku, where the user's phone is going, does better at both.

## Search
| Typed | Finds |
|---|---|
| `sword spring` | both words, in any order, in the title (edited or original), author, artist, tags, description or Source name |
| `"made of spring"` | that exact phrase |
| `-comedy` | leaves out anything mentioning it |
| `tag:romance -tag:"slice of life"` | tags only |
| `author:` `artist:` `source:` | that field only |

- The field names are ours: without them `-comedy` would drop a manga whose description only mentions the word. Komikku's `$` and wildcards are left out.
- A "?" beside the box shows this list.
- My calls while building: `title:` too, since the plain search is now wider than titles; and manga whose *title* has all the plain words come first (the chosen sort holds inside both groups), because descriptions match a lot.
- **Anti-goal:** pasting or typing a title that is found today must still find it (`Re:Zero`, `Sci-Fi`, `Fate - Zero`, half-typed quotes and `tag:`). One exception, after review: `-hero` no longer finds "Anti-Hero", because it now means "without hero"; a title with a dash at the start of a word (`-SINS-`) is still found.

## Hidden categories
- Settings → Categories: Hide / Show on each.
- A hidden category has no Library tab, and manga that are *only* in hidden categories leave All and the search. Manga also in a shown category stay.
- "Hidden" in the Library's Show row (only there when a category is hidden) reveals them until the Profile is closed.
- For tidying, not privacy: they still get new chapters and stay in History, Home and Stats. Hidden Profiles with a PIN cover privacy.
- Backups: Komikku's `BackupCategory` field `900 hidden: bool`. Restore sets it on categories it adds; one that already exists keeps what was chosen here.
- My calls: the category list on a manga's page marks hidden ones "(hidden)"; an empty search says when hidden manga would have matched.

## Approaches
- **A. A `hidden` column on `category` (picked)**, added on open as `profile.hidden` was. One place to read, and it goes away with the category.
- **B. A Profile setting listing hidden ids.** No schema change, but ids go stale and Backups need a second lookup.
