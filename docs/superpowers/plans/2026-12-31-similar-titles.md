# Similar titles Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A "Similar titles" section on a manga's page (same-Source title-word search + AniList recommendations), clickable author/artist names that run Search all, and two settings.

**Architecture:** Pure logic (keywords, ranking, AniList answer parsing) and the AniList request live in a new `app/src/similar.rs`. The section's state hangs off the manga page's `State` (`similar: similar::Section`), its results arrive as `Message::Similar(similar::Msg)` carrying the manga id and a ticket. Search all gains an optional way back to the manga page it was opened from. Nothing is stored except two Profile settings.

**Tech Stack:** Rust, iced, reqwest (async, no `json` feature: bodies via serde_json), serde.

**Spec:** `docs/superpowers/specs/2026-12-31-similar-titles-design.md`

## Global Constraints

- Nothing loads until the section is opened, unless setting `similar_auto` is "1" (default off).
- Nothing is sent to AniList when setting `similar_anilist` is "0" (default on); the row isn't shown then.
- Same-Source row: the Source's own title (`LibraryEntry::source_title`); whole title + up to 4 keywords = 5 searches at most, 3 at a time, 40 s each, page 1; at most 30 results; the manga itself and same-URL repeats left out.
- Filler words, exactly: the, of, and, to, in, a, an, no, wa, ni, ga, wo, de, na.
- AniList: `POST https://graphql.anilist.co`, the query in the spec verbatim, `User-Agent: Inkreel/<version>`; up to 20, rating ≥ 1, null entries skipped, adult entries skipped when 18+ is hidden; HTTP 404 = "AniList doesn't know this title."; HTTP 429 = too many requests, with Retry.
- Not for Local Library items (`entry.source == 0`).
- Every app run goes in the virtual display (`docs/PROGRESS.md`).

## Review Focus

1. A manga page left (Back, another tab, another manga opened from a cover) while rows load: the late answer must not land on another manga's section.
2. A title that yields no keywords (one word, all numbers, Japanese without spaces): one whole-title search, no crash, no empty-string search.
3. AniList matching the wrong entry, or the manga's own entry appearing among its recommendations: the matched title is shown; nothing recommends itself.
4. Search all opened from a manga's page, then a tab switch, then back to Browse: no stale "Back to …" that returns to a dropped page in a broken state.
5. Covers for same-Source results on the manga page (they're runner results, like Browse's) and AniList covers (plain addresses): both load, and survive Back from an opened manga.

---

### Task 1: Keywords and ranking

**Files:** Create `app/src/similar.rs`; modify `app/src/main.rs` (`mod similar;`).

**Produces:**
```rust
pub const MAX_KEYWORDS: usize = 4;
pub const MAX_RESULTS: usize = 30;
/// Komikku's stripKeywordForRelatedMangas, minus filler words, longest first (ties: title order), at most 4.
pub fn keywords(title: &str) -> Vec<String>;
/// The searches to run: the trimmed title first (if not empty), then the keywords that differ from it (case ignored).
pub fn queries(title: &str) -> Vec<String>;
/// `found[i]` = results of `queries[i]`. Leaves out `own_url` and repeats; most searches first, then whole-title hits (i == 0), then first seen; at most 30.
pub fn rank(found: Vec<Vec<RunnerManga>>, own_url: &str) -> Vec<RunnerManga>;
```
Punctuation set to turn into spaces: ``!~#$%^&*+_|/\,?:;'"<>(){}[]`` plus `。、！？「」『』（）・：；～` and the patterns ` - `, ` .`, `. `.

- [ ] Tests (failing first): `keywords_drop_punctuation_numbers_and_filler` ("The Rising of the Shield Hero 2: Re-Start!" → ["re-start", "rising", "shield", "hero"]: a hyphen inside a word stays, as in Komikku), `keywords_are_capped_at_four_longest_first`, `a_one_word_title_searches_once` (`queries("Bleach") == ["Bleach"]`), `a_title_of_numbers_or_japanese_is_one_search` (`queries("20th") `, `queries("進撃の巨人") == ["進撃の巨人"]`, `queries("  ") == []`), `rank_puts_the_most_found_first_and_leaves_itself_out`, `rank_stops_at_thirty`.
- [ ] Implement; `cargo test -p inkreel similar::` passes; commit.

### Task 2: AniList

**Files:** Modify `app/src/similar.rs`; create `app/src/similar_anilist_sample.json` (a kept answer, trimmed, with one null `mediaRecommendation`, one adult entry, one rating 0, one whose id is the matched media's own).

**Produces:**
```rust
pub struct Recommended { pub title: String, pub cover: Option<String>, pub site_url: String, pub adult: bool }
pub struct AniList { pub matched: String, pub list: Vec<Recommended> }
pub enum AniListError { Unknown, TooMany, Other(String) }   // Display: the row's wording
pub fn parse_anilist(body: &str, show_adult: bool) -> Result<AniList, AniListError>;
pub async fn anilist(title: String, show_adult: bool) -> Result<AniList, AniListError>;  // status 404 → Unknown, 429 → TooMany
```
Title shown: english, else romaji, else native.

- [ ] Tests: `anilist_sample_is_read` (matched title, order kept, null/rating-0/own entry skipped), `adult_entries_follow_the_18_plus_switch`, `an_error_body_is_unknown_or_other` (`{"errors":[{"status":404}],"data":{"Media":null}}` → Unknown), and `#[ignore] live_anilist` ("One Piece" → non-empty).
- [ ] Implement; tests pass; run the ignored live test once; commit.

### Task 3: The section on the manga's page

**Files:** Modify `app/src/similar.rs` (state, messages, loading, view), `app/src/screens/manga.rs` (field, header button, section, Local excluded), `app/src/app.rs` (`Message::Similar`, routing, `CoverKey::Runner` lookup on `Screen::Manga`, remembering AniList cover addresses as icons), `app/src/screens/browse.rs` (`open_found` already returns to the page it was opened from).

**Produces:**
```rust
pub const AUTO_KEY: &str = "similar_auto";       // "1" = load when the page opens
pub const ANILIST_KEY: &str = "similar_anilist"; // "0" = never ask AniList
pub enum Row<T> { Idle, Loading, Done(T), Failed(String, bool /* can retry */) }
pub struct Section { pub open: bool, pub ticket: u64, pub source: Row<Vec<RunnerManga>>, pub anilist: Option<Row<AniList>> /* None = switched off */ }
pub enum Msg { Toggle, Refresh, RetrySource, RetryAniList,
               Source(i64 /* manga id */, u64 /* ticket */, Result<Vec<RunnerManga>, String>),
               AniList(i64, u64, Result<AniList, AniListError>),
               Open(i64 /* runner id */), Find(String /* title or name → Search all */) }
impl Section { pub fn take_source(&mut self, ticket, result); pub fn take_anilist(&mut self, ticket, result); pub fn manga(&self, runner_id) -> Option<&RunnerManga>; pub fn waiting(&self) -> bool }
```
- Tickets from one app-wide `AtomicU64` (as `feed.rs`). An answer is taken only when the screen is that manga's page and the ticket matches.
- The same-Source row: `MissingExtension` wording "Its Extension isn't installed" when the Source isn't in `Session::sources` (once `sources_loaded`).

- [ ] Tests: `a_late_answer_for_another_request_is_dropped`, `the_anilist_row_is_absent_when_switched_off`, `waiting_is_over_when_both_rows_have_answered`.
- [ ] Implement; `cargo test -p inkreel` passes; commit.

### Task 4: Author click, Search all's way back, settings, autopilot, the display run

**Files:** Modify `app/src/screens/manga.rs` (author/artist buttons), `app/src/screens/browse.rs` (`State::global_back: Option<(String, Box<Screen>)>`, the back button's label, `Msg::CloseGlobal` returning there, cleared by `keep_tab_states`/navigation), `app/src/app.rs` (`App::search_all_from(query)`), `app/src/screens/settings.rs` (two checkboxes under a "Similar titles" heading near the Browse/Source settings), `app/src/autopilot.rs`.

- `App::search_all_from(&mut self, query: String) -> Task<Message>`: from a manga page, puts Browse (the kept `browse_view`, or a new one, on the Source list, Feed page off) on screen with `global_query = query`, `global_back = Some((manga title, the manga page))`, and starts the search.
- A tab switch away from that Browse drops `global_back` (the page under it is gone, as for other pages).

- [ ] Tests: `the_way_back_is_dropped_when_the_search_is_closed_or_replaced` (state-level), settings round-trip for both keys' defaults (`similar_auto` absent → off; `similar_anilist` absent → on).
- [ ] Autopilot: `similar open|refresh|log`, `similar open-source <n>`, `similar open-anilist <n>`, `author`, `back` on a Search all with a way back, `waitfor similar`.
- [ ] Virtual display, small engine, MangaDex: open the section on a manga; both rows; cover → manga → Back; AniList card → Search all → back to the manga; author → Search all → back; AniList off in Settings (row gone); auto on (loads with the page); both themes. Look at the screenshots.
- [ ] `cargo test --workspace` passes; commit.

### Task 5: Docs

- [ ] `GLOSSARY.md` (Similar titles), `README.md` (feature line; the AniList note), `docs/PROGRESS.md` (done entry, item 7 struck, what wasn't verified). Commit.
