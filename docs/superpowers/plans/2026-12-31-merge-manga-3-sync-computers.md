# Merged manga, part 3: Sync between computers — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A merged manga made, changed or unmerged on one computer is the same on the others after a Sync.

**Architecture:** The merged manga itself syncs as the manga it is (registers `m`, `g`, `e` under Source 6969). Two new register kinds in `crates/core/src/sync/store.rs`: `x` (one per merged manga: Info Source and Duplicates mode) and `r` (one per Source of it: updates, place in the order, downloads; the Source manga's title and cover ride along). Both are removable (a missing one is a removal). Unmerge keeps the merged manga's row, out of the Library and without Sources, so it travels as "out of the Library" plus removals. The phone bridge still leaves merged manga alone (part 4).

**Tech Stack:** Rust; rusqlite.

**Spec:** `docs/superpowers/specs/2026-12-31-merge-manga-design.md` ("Sync" → "Between computers").

## Global Constraints

- Keys: `x␟<merged address>`; `r␟<merged address>␟<Source id>␟<Source manga address>`. Values: `x` compares `[info Source id, info address, mode]`; `r` compares `[updates, place, downloads]` and carries `[title, cover address]`.
- The place is the Source's position in the order (0, 1, 2…), not Komikku's raw priority. After registers are applied, a merged manga's Sources are renumbered by (place, Source id, address), so two computers that each added a Source end in the same order.
- One Info Source per merged manga, on every computer.
- A Source manga that isn't on the receiving computer is made bare (out of the Library) from what the register carries.
- A removal carries over; two computers adding different Sources both keep them.
- Nothing about merged manga goes to or comes from the phone yet.
- Tests first; `cargo test --workspace` green; no warnings.

## Review Focus

1. Two computers change the same merged manga before syncing (one reorders, one adds): no endless back-and-forth; both end equal.
2. A computer on an older build in the same folder: what it does with `r`/`x` and the 6969 manga (it must not delete them for the others).
3. Unmerge on one computer while the other adds a Source: the outcome is the same on both, whichever it is.
4. A merged manga re-made after Unmerge (same address): Sources of the old one don't come back.
5. First Sync of a Profile that already has merges on both computers from the same manga.

---

### Task 1: Unmerge keeps the row

**Files:** Modify `crates/core/src/merge.rs`, `crates/core/src/backup.rs`.

- [ ] Test `unmerge_leaves_the_merged_manga_out_of_the_library_without_sources` (merge.rs): after `unmerge(m)`: `find_manga(6969, "/1/A")` is `Some`, not favourite, `merge_sources` empty, no categories, no edits; `library()` is A and B; a Backup made now has no 6969 manga; merging A with B again gives `Merged::New` with mode ByPriority.
- [ ] Run — Expected: FAIL (row deleted).
- [ ] `unmerge`: delete its `merged` rows, categories and edits; `set_favorite(merged, false)`. `backup::create`: a 6969 manga is written when in the Library or when it has a Source.
- [ ] Run `cargo test -p inkreel-core merge::` and `cargo test -p inkreel` — Expected: PASS (adjust tests that expected the row gone).

### Task 2: Registers `r` and `x`

**Files:** Modify `crates/core/src/sync/store.rs`; docs.

- [ ] Tests (store.rs, two `device()`s and a folder):
  - `a_merged_manga_made_on_one_computer_appears_on_the_other`: A merges manga 1 with manga 2, mode MostChapters, 2's updates off, then takes 2 out of the Library; after A and B sync, B has the merged manga in the Library with Sources `[(42,"/manga/1",info,updates on), (42,"/manga/2",not info,updates off)]`, the second titled "Manga 2" and out of the Library; mode MostChapters; B's Library is one entry. A further Sync on each: `local_changes == 0`.
  - `changes_to_a_merged_manga_carry_over`: three Sources; B moves the third up and makes it the Info Source; after Syncs A has the same order and Info Source. A removes the first Source; after Syncs B has two.
  - `two_computers_adding_different_sources_both_keep_them`: A adds manga 3, B adds manga 4, then Sync A, B, A, B: both have four Sources in the same order; one more Sync each: `local_changes == 0`.
  - `unmerge_carries_over`: A unmerges; after Syncs B's merged manga is out of the Library with no Sources and both manga show in B's Library.
- [ ] Run: `cargo test -p inkreel-core sync::store::tests` — Expected: the four FAIL.
- [ ] Capture: all manga (drop `source != 6969`); `r` and `x` from `merged`; both in the removable kinds; drop `of_a_merged_manga`.
- [ ] Apply: kinds `r` then `x`, then settle each merged manga touched (renumber, Info Source and mode from its `x`, `copy_merge_info`).
- [ ] Run: `cargo test --workspace` — Expected: all pass, no warnings.
- [ ] `docs/PROGRESS.md`; commit.
