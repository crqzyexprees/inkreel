# Source settings both ways, a question for every Repo, and one click to install Extensions

Item 4 of 1.4, as changed by the user on 2026-12-22: "it needs to be a 2 way street where if i make chnages on inkreel i should have th eoption to xport it to my phone and if i am bringning in extension setting from phone they should be applied here"; "yp ask for repo then"; "when we restore a backup we dont install the extension automatically … 1 click button to install all extensions".

## Source settings
- **Inkreel → phone.** A Backup carries the settings changed here, laid over the phone's own copy. Settings never touched here stay as the phone had them.
- **Phone → Inkreel.** Restoring into an open Profile now uses the Backup's Source settings; where both sides have one, the Backup's wins. (Until now only a new Profile was offered them. That question stays.)
- **One tick box, "Include Source settings", for both directions**, in Settings → Backups, on by default, kept per Profile. Off: a Backup has none at all, and a Restore leaves the ones here alone. The text beside it says that logins typed into a Source's settings are readable in the file.
- **Types.** Android crashes on a setting of the wrong type, and the runner's files only hold text. So a setting is only written when its type is known: from the phone's copy, or from the Source's own settings page. Changes made before 1.4 to a setting the phone never had are picked up when that Source's settings are next opened.
- The runner reads its files once and rewrites them whole, so it is stopped while they're written. A Download that was running goes back in the queue and carries on; a Library Update that was running starts again.

## Repos
Adding one by its address asks the same question as one from a Backup, in the place of the address box, with Add and Cancel. Not asked per Extension: the runner checks no signatures, so Inkreel couldn't tell official from unofficial.

## Install all
- After a Restore (new or open Profile), once its Repos are answered, a bar on every screen says "Your Library needs 14 Extensions" with **Install all** and **Not now**. Then it shows progress, with Stop.
- "Needs" = the Sources of the Library's manga, plus Sources the Backup has settings for, since those were installed on the phone. A Backup has no list of Extensions, so one with neither can't be known.
- One that fails doesn't stop the others; the end says which failed. The Extensions tab's "Install all" works the same way.
- Nothing is installed without the click, and a Repo's question always comes first.

## Approaches for the phone's settings on Restore
- **A. A tick box for both directions (picked).** One setting to understand, no extra question on each Restore.
- **B. Ask on every Restore**, as a new Profile does. One more click each time, for an answer that rarely changes.
- **C. Send each setting through the running runner.** No restart, but it only knows what's on a Source's page, and nothing for Extensions not installed yet.
