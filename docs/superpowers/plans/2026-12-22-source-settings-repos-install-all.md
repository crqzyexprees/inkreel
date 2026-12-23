# Source settings both ways, Repo question, Install all: Implementation Plan

**Goal:** the three parts of `docs/superpowers/specs/2026-12-22-source-settings-repos-install-all-design.md`.
**Execution:** native, in this session, one fresh review at the end.

## Global Constraints
- The runner is never running while its settings files are written, and nothing can start it in between.
- Nothing from the internet is added or installed without a click. All text through `ui::text()`.
- Answers that arrive after the Profile was closed or changed must not touch the open one.

## Review Focus
1. Leaving Settings, or switching Profile, while a Restore runs.
2. A setting whose file text doesn't fit its known type; a half-written or broken file.
3. A setting of the same key on both sides; the tick box off in each direction.
4. One Extension failing, Stop, and the same Extension installed by hand meanwhile.
5. Several Repos, some skipped; no Repos at all; Extensions already installed.

### Task 1: Settings in the store and the files
`crates/core/src/backup.rs`: `ProfileStore::source_prefs() -> Result<Vec<SourcePreferences>>`, `merge_source_prefs(&[SourcePreferences]) -> Result<()>` (by key, given ones win).
`crates/runner/src/{phone_settings,source_config}.rs`: `changed_source_settings(runner_dir, known) -> Vec<SourcePreferences>`, `saved_setting_keys(runner_dir, source) -> HashSet<String>`, `SourcePreference::phone_value() -> Option<PrefValue>`.
- [ ] Tests, then code.

### Task 2: Both directions in the app
`app/src/runner_handle.rs` `while_stopped`; `screens/settings.rs` tick box, create, restore; `screens/source_settings.rs` records changes; `downloads.rs`, `update.rs` step aside.
- [ ] Code; commit.

### Task 3: Repo question and Install all
`app/src/install_all.rs` (new): `needed(...)`, `Offer`, `Installing`; `screens/extensions.rs`; `app.rs`.
- [ ] Tests for `needed` and `Installing`, then code; commit.

### Task 4: Check and finish
- [ ] Virtual display with the real runner and a real Repo: restore, answer, install all, settings both ways.
- [ ] README, GLOSSARY, PROGRESS; fresh review; fixes; full tests and lint; commit.
