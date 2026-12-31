# Inkreel

A desktop manga reader that uses Mihon's sources and stays compatible with Mihon backups, so a person's reading carries between their phone and a shared computer.

## People

**Profile**:
One person's separate space on a shared computer, picked at launch like a Netflix profile, holding that person's own Library, categories, reading progress, Downloads, Extensions and Tracker connections. Only one Profile is open at a time.
_Avoid_: User, account

**PIN**:
An optional short code a Profile can set so other people at the profile picker can't open it; it keeps people out of the Profile, it does not encrypt its data.
_Avoid_: Password

## Reading

**Library**:
The manga a Profile has chosen to follow, organized into that Profile's categories.
_Avoid_: Favorites, collection

**Library Update**:
Checking the Sources of every manga in a Profile's Library for new chapters; it runs when the app opens, when the person asks, and optionally on a timer they choose, never while the app is closed.
_Avoid_: Refresh, sync, check

**Hidden category**:
A category without a tab in the Library. Manga that are only in hidden categories are left out of the Library's list and search until "Hidden" is turned on there. For tidying, not privacy: they still get new chapters and appear in History. Not to be confused with a hidden Profile, which needs a PIN.
_Avoid_: Private category, archived

**Edit info**:
A person's own title, author, artist, status, tags, description or cover for a manga, shown in place of what its Source says. The Source's values are kept underneath: they decide where Downloads go and whether new chapters are checked, and an edit can always be undone. Edits travel in Backups in Komikku's format, except a cover picked from a file.
_Avoid_: Custom info, override, metadata

**Local Library**:
The files and folders a Profile has added from anywhere on the computer (comics, PDFs, EPUB comics and novels), read where they already live rather than moved; kept separate from the Library and left out of Backups.
_Avoid_: Files, imports, local source

**History**:
The manga a Profile has read, newest first, each shown with the chapter it read last; one entry per manga, not one per chapter.
_Avoid_: Reading log, recently read

**Reading Mode**:
How a manga's pages are laid out while reading: paged left-to-right, paged right-to-left, paged vertical, webtoon, or continuous vertical. A Profile has a default, and each manga can override it.
_Avoid_: Viewer, layout

**Download**:
A chapter a Profile chose to save to the computer so it can be read offline; chapters are otherwise read straight from the Source. Downloads belong to one Profile and are never shared.
_Avoid_: Offline copy, cache

**Download queue**:
The chapters a Profile asked to download that aren't saved yet, in order, including ones that failed; it belongs to one Profile and waits while another Profile is open.
_Avoid_: Downloads (for chapters not yet saved), download list

**Reading Time**:
How long a Profile has spent reading, kept per manga and per Local Library item; it stays in the Profile's stats even after the item is removed.
_Avoid_: Read duration, screen time

## Sources

**Source**:
A website Inkreel can search and read manga from, such as MangaDex or MangaKatana.
_Avoid_: Site, provider

**Extension**:
A Mihon-compatible plugin that provides one or more Sources.
_Avoid_: Plugin, addon

**Extension Repo**:
A URL that lists Extensions available to install, such as Keiyoushi. Each Profile has its own Extension Repos, installed Extensions and Source settings.
_Avoid_: Store, index

**Saved search**:
A Source's search text and filters kept under a name, to run again with one click from Browse's Filters panel. Saved searches belong to one Profile and one Source, and travel in Backups in Komikku's format.
_Avoid_: Preset, favourite search

**Similar titles**:
The section of a manga's page that suggests what to read next: "On this Source" (what the manga's own Source has under the words of its title) and "Readers also liked" (AniList's recommendations, each a title to search the Sources for). Nothing is stored; it loads when opened.
_Avoid_: Recommendations, related manga, suggestions

**Merged manga**:
One Library entry that stands for the same manga on several **Sources**, with one chapter list made from theirs (Komikku's merged manga, kept the same way). Its Sources stay manga of their own, in the Library but not shown there while it is; each chapter is still read from, and marked on, its own Source. **Unmerge** undoes it and deletes nothing else.
_Avoid_: Combined manga, linked manga, group; "reference" or "member" for one of its Sources

**Info Source**:
The one Source of a **Merged manga** whose title, cover and details the merged manga shows.
_Avoid_: Main source, primary, master

**Feed**:
A row of covers on Browse's Feed page showing one Source's Latest list (Popular when the Source has no Latest) or one saved search. Feeds belong to one Profile, keep the order the person gives them, and travel in Backups in Komikku's format. Deleting a saved search removes its Feeds.
_Avoid_: Subscription, channel, timeline

## Tracking

**Tracker**:
An external list service that a Profile connects to. Manga Trackers (such as AniList or MyAnimeList) hold the person's manga list, mirrored from their reading, and for services that have one, their anime list. Movie Trackers (Simkl, Trakt, TMDB) hold the person's movie lists — watchlist, watched films and ratings — which the person can view and edit from the Tracker tab. Letterboxd is not a Tracker: it offers no open way to connect.
_Avoid_: Sync service, list site

## Portability

**Sync**:
Keeping one Profile the same on several computers through a folder they share, encrypted with that Profile's key. Each item takes the newest change.
_Avoid_: Backup (a Backup is a file made once)

**Phone sync**:
Keeping one Profile the same as Komikku on a phone, through Komikku's own WebDAV sync: with Inkreel as the server, or through the person's own server. Its file is not encrypted.
_Avoid_: Tracker

**Backup**:
A Mihon-format file containing exactly one Profile's data, which can be restored in Mihon on a phone or into a Profile in Inkreel.
_Avoid_: Export, snapshot

**Restore**:
Bringing a Backup into a Profile by adding whatever the Profile doesn't have yet; a Restore never removes anything, and a chapter read on either side counts as read. Source settings are the exception: where the Backup and the Profile both set one, the Backup's replaces it, unless the person has turned off "Include Source settings" (or, for a new Profile, says no when asked).
_Avoid_: Import, replace, overwrite
