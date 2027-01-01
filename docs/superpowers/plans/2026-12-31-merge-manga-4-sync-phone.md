# Merged manga, part 4: Sync with the phone — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A merged manga made or changed on the phone (Komikku) arrives here, and one made, changed, migrated or unmerged here arrives on the phone.

**Architecture:** All in `crates/core/src/sync/komikku.rs`, on top of part 3's registers (`m`/`g`/`e` under Source 6969, `r`, `x`). A merged manga has one identity, its first address; on the phone it may live at `<address>#N` after re-issues. Of the phone's entries for one identity, the one with the highest N is current; the others are dormant and ignored. `phone_state` turns the current entry into registers under the identity (references → `r`/`x`, with the "in the last file, gone from this one = removed" rule). `file_edits` compares the phone's references with ours: when they differ and ours is in the Library, the current entry is patched out of the Library and a copy of it is added at `<address>#(N+1)` with our references. A merged manga only here is added at its address. What was last issued per identity is remembered (`phone_merge_issued` setting) so a phone that won't keep a reference isn't sent a new issue at every sync.

**Tech Stack:** Rust; prost.

**Spec:** `docs/superpowers/specs/2026-12-31-merge-manga-design.md` ("Sync" → "With the phone", and "Facts checked … Tried on the user's phone").

## Global Constraints

- Komikku's sync takes the newer entry whole, only ever adds references on its side, and only carries manga in its Library. So references at an address it already has are never edited: any difference is sent as a re-issue.
- Re-issue = (a) the old address out of the Library, version raised; (b) the phone's own entry copied (categories, edits, notes, Trackers, flags) under `<first address>#N`, in the Library, with our references (their merged address is the new one) and the reference to itself.
- Reading isn't touched: it lives on the Sources' chapters.
- Unmerge or taking the merged manga out of the Library here takes it out of the phone's Library; nothing is re-issued for it.
- The phone's removal of a Source (in its last file, gone from a newer one) is a removal here; a changed one is taken when nothing changed here since.
- No re-issue loop: the same references are never issued twice in a row for one identity.
- Tests first; `cargo test --workspace` green; no warnings. The real phone is the last step, and the user's Komikku sync settings are not touched.

## Review Focus

1. The phone uploads a copy from before it took a re-issue (Komikku uploads unmerged after a 304): nothing is undone here, no second issue.
2. A Source of ours that isn't in the Library here (Komikku drops its reference): one issue, then quiet.
3. The same manga merged on both sides before they first sync: one merged manga with the Sources of both.
4. A manga address that really ends in `#<digits>`.
5. Phone sync and folder sync to another computer both in play: the other computer never sees `#N` addresses.

---

### Task 1: The phone's merged manga arrive here

- [ ] Tests (`bridge_tests`): `a_merge_made_on_the_phone_arrives_here` (phone has manga 1 and 2 in its Library and a 6969 entry at `/manga/1` with references 1 (info), 2, itself mode 1, in category "Reading" → here: merged manga in the Library, Sources `/manga/1`,`/manga/2`, mode ByPriority, category Reading; `settle` quiet, nothing re-issued); `a_source_removed_on_the_phone_is_removed_here`; `dormant_entries_are_ignored` (an out-of-Library `/manga/1` beside an in-Library `/manga/1#2` with one Source fewer → here the Sources of `#2`, in the Library).
- [ ] Run — Expected: FAIL. Implement in `phone_state`. Run — PASS.

### Task 2: Ours go to the phone

- [ ] Tests: `a_merge_made_here_appears_on_the_phone` (entry at `/manga/1`, favourite, 3 references as Komikku makes them, our category); `a_source_removed_here_is_reissued` (phone ends with `/manga/1` out of the Library and `/manga/1#1` in it with the remaining Sources, categories kept; here still one merged manga; `settle` quiet and no `#2`); `order_mode_and_info_changes_reissue`; `unmerge_here_takes_it_out_of_the_phones_library` (no new issue); `migrating_a_source_here_follows_on_the_phone`; `a_reference_the_phone_wont_keep_is_issued_once`; `a_phone_copy_from_before_the_issue_changes_nothing`; `merged_on_both_sides_before_the_first_sync`.
- [ ] Run — Expected: FAIL. Implement in `file_edits_with` + `bridge`. Run `cargo test --workspace` — PASS.
- [ ] Docs (`docs/PROGRESS.md`, README/GLOSSARY if wording changes). Commit.

### Task 3: On the real phone

- [ ] With the user's phone connected and unlocked, against a stand-in server (never the user's own sync account): a merge made here appears in Komikku with its chapters; a Source removed here disappears there after one sync; a Migrate here follows. Record what was seen in the spec's "Facts checked".
