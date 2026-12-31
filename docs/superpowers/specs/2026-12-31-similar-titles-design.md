# Similar titles

Approved by the user 2026-12-31 ("a+c sound good, with an option like Komikku where I can click on the author's name and it searches by author"). Item 7 of 1.4 (`docs/PROGRESS.md`), a Komikku feature ("Suggestions"). A medium feature.

**Why.** When you finish or like a manga, the next thing to read should be one click away, and that click should land on something you can open on one of your Sources.

**Goals**
- A **Similar titles** section on a manga's page with two rows: **On this Source** and **Readers also liked** (AniList).
- The author's and artist's names on a manga's page are clickable and search every Source for that name, as in Komikku.
- Settings for the trade-offs: whether the section loads by itself, and whether AniList is asked at all.

**Non-goals.** Suggestions for Local Library items; suggestions from other services (MangaUpdates, MAL, which needs a key); Komikku's Extension call for related titles (ordinary Extensions don't implement it); clickable tags; anything in Backups or Sync (nothing is stored but two settings).

**Anti-goals.** A manga page must not make requests nobody asked for: nothing loads until the section is opened, unless the person turned automatic loading on. Nothing goes to AniList when its switch is off. A wrong AniList match must be visible, not silent.

## Approaches

- **A. Same Source, by title words** (Komikku's fallback when an Extension has no related-titles call, which is nearly always). Works on every Source and every result opens directly; finds mostly sequels, spin-offs and namesakes.
- **B. Same Source, by author.** Dropped as a row: many Sources search titles only, so it's empty too often. Kept as the author click, where an empty result costs nothing.
- **C. AniList recommendations.** Much better suggestions; the title goes to AniList, and a suggestion is only a name until it's found on a Source.
- **Picked by the user: A and C together, plus the author click.**

## Design

```
Similar titles ▾                                             [Refresh]
On this Source
[cover][cover][cover][cover] …                       (scrolls sideways)
Readers also liked · from AniList's "Chainsaw Man"
[cover][cover][cover][cover] …
```

- **Where**: on a manga's page, under the buttons and reading progress and above the tags and description (moved up while building: under a long description it was a screen or two down), a header "Similar titles ▸". Clicking it opens the section and loads both rows. Closed again, it keeps what it loaded while the page is open. Not shown for Local Library items. (Our call: collapsed by default; see Settings.)
- **On this Source** (A):
  - Searches the manga's own Source: once for the whole title, then once for each of up to 4 keywords. Keywords as Komikku makes them (punctuation to spaces, split on spaces, lowercased, numbers dropped, at least 2 characters), minus a short list of filler words (the, of, and, to, in, a, an, no, wa, ni, ga, wo, de, na), longest first. Komikku searches every keyword; 5 searches at most is our call, to spare the Source.
  - The Source's title is used (not an Edit info title), first page only, 3 searches at a time, 40 s each.
  - One list: the manga itself and repeats (same URL) are left out. Order: found by the most searches first, then whole-title hits, then the order they came in. At most 30.
  - Clicking a cover opens the manga, Back returns to this page. "In Library" is marked.
  - Row states: Loading…, "Nothing similar on *Source*", "Couldn't search: …" with Retry, "Its Extension isn't installed".
- **Readers also liked** (C):
  - One request to AniList's public API (`https://graphql.anilist.co`, no account, no key): find the manga by the Source's title, and take its recommendations, best rated first, up to 20.
  - The row says which AniList entry it matched ("from AniList's *Title*"), so a wrong match shows. No match: "AniList doesn't know this title."
  - With 18+ hidden, adult entries are left out.
  - Each card is AniList's cover and title (English when there is one, else romaji). Clicking it runs **Search all sources** for that title.
  - AniList allows 30 requests a minute; a "too many requests" answer says so and offers Retry.
- **Author and artist names** on a manga's page are buttons: clicking one runs **Search all sources** for the name (Komikku does the same). Many Sources search titles only, so this can come back empty; that's the Source's doing.
- **Search all, reached from a manga's page** (a card in row C, or a name): opens Browse's Search all with the text filled in and searched. Its "× Back to Sources" reads "← Back to *manga title*" and returns to that manga's page. Switching tabs drops the way back, as it does for other pages.
- **Settings → Browse → Similar titles** (per Profile):
  - "Load Similar titles when a manga's page opens": off by default.
  - "Ask AniList for what readers also liked": on by default. Off: the second row isn't shown and nothing is sent. Its note: "Sends the manga's title to AniList."

## Facts checked 2026-12-31

- Komikku (`source-api/.../Source.kt`, `MangaScreenModel.kt`, `MangaInfoHeader.kt`): related titles = the Extension's `fetchRelatedMangaList` (default: not supported) plus `getRelatedMangaListBySearch`: the whole title, then each keyword from `stripKeywordForRelatedMangas`, one page-1 search each, all at once; repeats dropped by URL, the manga itself left out. Preferences `relatedMangas` (on/off) and `expandRelatedMangas` (load on page open, or on demand). Tapping the author, the artist or the title pushes a global search.
- AniList, tried with a public title: `POST https://graphql.anilist.co` with JSON `{query, variables}`, no auth; `x-ratelimit-limit: 30`. Query:

```graphql
query($s: String) { Media(search: $s, type: MANGA) { id isAdult siteUrl title { romaji english native }
  recommendations(sort: RATING_DESC, perPage: 20) { nodes { rating mediaRecommendation {
    id isAdult format siteUrl title { romaji english native } coverImage { large } } } } } }
```

  A title AniList doesn't have answers HTTP 404 with `errors[0].status == 404`. `mediaRecommendation` can be null (a removed entry): skipped. Entries with a rating below 1 are skipped (our call).

## Left to the builder

- Where the code lives (suggested: `app/src/similar.rs` for the keyword and ranking logic and the AniList call, the section's view beside `screens/manga.rs`).
- How AniList covers are fetched and cached (Source icons already load a picture by address).
- Styling: follow the Feed's rows.
- The request's `User-Agent`: the app's name and version, nothing about the person.

## Testing

Unit tests: keywords (punctuation, numbers, filler words, the 4 cap, a one-word title, a title in Japanese), ranking and leaving the manga itself out, AniList's answer parsed from a kept sample (null entries, adult entries with 18+ hidden, the 404), a late answer for a page already left is dropped. One ignored live test against AniList. In the virtual display with a real Source: open the section, both rows, a cover → manga → Back, an AniList card → Search all → back to the manga, author click, both settings, both themes. Autopilot: `similar open|refresh|log`, `similar open-source <n>`, `similar open-anilist <n>`, `author`, `waitfor similar`.
