# Edit manga info

Approved by the user 2026-12-22 ("yes this works"). Second item of 1.4 (`docs/PROGRESS.md`, "Next step"). A small feature.

**Why (my reading, shown to the user).** Sources often have a poor title, cover or description. The user is moving their phone to Komikku, which lets you correct them; the corrections should exist here too and travel both ways.

**Goals**
- "Edit info" on a manga's page: title, author, artist, status, tags, description, cover.
- ↺ per field puts the Source's value back; "Reset all" does it for everything.
- Edits are kept apart from the Source's info: Refresh and Library Update never overwrite them.
- The Library search finds the edited and the original title.
- Edits move with the manga on Migrate and travel in Backups in Komikku's fields.

**Non-goals.** Editing chapters, Local series, or several manga at once; filling in from a Tracker (Trackers are parked).

**Anti-goals.** An edit must never change which manga the runner is asked for, where Downloads go, or whether new chapters are checked. Saving without changing a field must not freeze the Source's value as an "edit".

## Approaches
- **A. Edits in their own table, laid over the Source's values when read (picked).** Refresh keeps updating the original, ↺ always has something to go back to, and Backups can write both.
- **B. Overwrite the manga row and mark fields as locked.** Loses the original, so no ↺ and nothing right to put in Backup fields 1–9.

## Design

    Edit info                               [Cancel] [Save]
    [cover]  Title        [ A Sword Made of Spring     ] ↺
             Author       [ …          ]                 ↺
             Artist       [ …          ]                 ↺
             Status       [ Ongoing ▾ ]                  ↺
             Tags         [ Fantasy × ] [ + ]            ↺
             Description  [ …                          ] ↺
    [Choose picture…] [From web address…]     Reset all

- The form takes the place of the manga's page while it's open. Cancel or Back with unsaved changes asks "Discard your changes?" first (my call).
- A blank field, or one equal to the Source's value, isn't an edit (Komikku does the same). "Unknown" isn't offered as a status, because Komikku's Backup can't carry it.
- **Status**: the edited one is shown and used by the Completed filter and Stats. Library Update follows the Source's.
- **Original title** is used for: runner lookups, Download folders and `ComicInfo.xml`, and the search Migrate starts with.
- **Cover**: a picture file or a web address, shrunk like other covers and kept in the Profile's `custom_covers/`. If a web cover can't be loaded, the Source's cover shows. Only a web address travels in Backups.
- **Artist** now shows next to the author on the manga's page when it's a different name; otherwise an edited artist would be invisible (my call).
- **Restore** only adds: a field already edited here stays as it is.
- **Migrate** copies the edits to the new manga (its own edits win); "Migrate" clears them on the old one, "Copy" leaves both.

## Komikku's Backup fields (read from its master, 2026-12-22)
BackupManga: `602 customStatus: int32` (0 = none), `603 customThumbnailUrl: string`, `800 customTitle`, `801 customArtist`, `802 customAuthor`, `804 customDescription: string`, `805 customGenre: repeated string`. Fields 1–9 keep the Source's own values.
