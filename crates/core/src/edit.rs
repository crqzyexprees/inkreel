//! Edit manga info: the person's own title, author, artist, status, tags, description or cover,
//! laid over what the Source says. The Source's values stay in `manga`, so a Refresh keeps
//! updating them, an edit can always be undone, and runner lookups and Downloads keep working.

use std::path::PathBuf;

use rusqlite::{OptionalExtension, params};
use sha2::{Digest, Sha256};

use crate::{
    Result,
    library::{MangaDetails, ProfileStore},
};

/// A cover the person picked instead of the Source's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CustomCover {
    /// A picture file, copied into the Profile ([`ProfileStore::custom_cover_path`]). Stays on
    /// this computer: Backups have no place for pictures.
    File,
    /// A picture on the web; Backups carry the address, like Komikku's.
    Url(String),
}

/// What the person changed about a manga; `None` = as the Source has it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MangaEdit {
    pub title: Option<String>,
    pub author: Option<String>,
    pub artist: Option<String>,
    pub description: Option<String>,
    pub genre: Option<Vec<String>>,
    pub status: Option<i32>,
    pub cover: Option<CustomCover>,
}

impl MangaEdit {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Fill in what isn't edited here from `other`.
    pub fn or(self, other: MangaEdit) -> MangaEdit {
        MangaEdit {
            title: self.title.or(other.title),
            author: self.author.or(other.author),
            artist: self.artist.or(other.artist),
            description: self.description.or(other.description),
            genre: self.genre.or(other.genre),
            status: self.status.or(other.status),
            cover: self.cover.or(other.cover),
        }
    }

    /// Without what isn't really an edit: blank fields, and ones that say what `source` says
    /// (kept as edits, they would hide the Source's later changes).
    pub fn cleaned(self, source: &MangaDetails) -> MangaEdit {
        let text = |v: Option<String>, orig: Option<&str>| {
            v.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty() && Some(s.as_str()) != orig.map(str::trim))
        };
        let tags = tidy_tags(self.genre.as_deref().unwrap_or_default());
        MangaEdit {
            title: text(self.title, Some(&source.title)),
            author: text(self.author, source.author.as_deref()),
            artist: text(self.artist, source.artist.as_deref()),
            description: text(self.description, source.description.as_deref()),
            genre: (!tags.is_empty() && tags != tidy_tags(&source.genre)).then_some(tags),
            // 0 is "unknown", which Komikku's Backups read as "not edited".
            status: self.status.filter(|s| *s != 0 && *s != source.status),
            cover: match self.cover {
                Some(CustomCover::Url(u)) => text(Some(u), source.thumbnail_url.as_deref()).map(CustomCover::Url),
                other => other,
            },
        }
    }
}

/// Trimmed, without blanks and repeats (ignoring case).
fn tidy_tags(tags: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in tags.iter().map(|t| t.trim()) {
        if !t.is_empty() && !out.iter().any(|x| x.to_lowercase() == t.to_lowercase()) {
            out.push(t.to_owned());
        }
    }
    out
}

/// `cover_file, cover_url` starting at column `i` (both NULL when there's no `manga_edit` row).
pub(crate) fn cover_from_row(r: &rusqlite::Row<'_>, i: usize) -> rusqlite::Result<Option<CustomCover>> {
    if r.get::<_, Option<bool>>(i)?.unwrap_or(false) {
        return Ok(Some(CustomCover::File));
    }
    Ok(r.get::<_, Option<String>>(i + 1)?.map(CustomCover::Url))
}

impl ProfileStore {
    /// What the Source says about a manga, without the person's edits.
    pub fn source_details(&self, manga_id: i64) -> Result<Option<MangaDetails>> {
        Ok(self
            .db
            .prepare_cached(
                "SELECT source, url, title, artist, author, description, genre, status, thumbnail_url FROM manga WHERE id = ?1",
            )?
            .query_row([manga_id], |r| {
                Ok(MangaDetails {
                    source: r.get(0)?,
                    url: r.get(1)?,
                    title: r.get(2)?,
                    artist: r.get(3)?,
                    author: r.get(4)?,
                    description: r.get(5)?,
                    genre: serde_json::from_str(&r.get::<_, String>(6)?).unwrap_or_default(),
                    status: r.get(7)?,
                    thumbnail_url: r.get(8)?,
                })
            })
            .optional()?)
    }

    /// The person's edits (all `None` when there are none).
    pub fn manga_edit(&self, manga_id: i64) -> Result<MangaEdit> {
        Ok(self
            .db
            .prepare_cached(
                "SELECT title, author, artist, description, genre, status, cover_file, cover_url FROM manga_edit WHERE manga_id = ?1",
            )?
            .query_row([manga_id], |r| {
                Ok(MangaEdit {
                    title: r.get(0)?,
                    author: r.get(1)?,
                    artist: r.get(2)?,
                    description: r.get(3)?,
                    genre: r.get::<_, Option<String>>(4)?.and_then(|g| serde_json::from_str(&g).ok()),
                    status: r.get(5)?,
                    cover: cover_from_row(r, 6)?,
                })
            })
            .optional()?
            .unwrap_or_default())
    }

    /// Replace the person's edits. Fields that say what the Source says aren't kept, and the
    /// picture of a cover that is gone or changed is deleted ([`Self::save_custom_cover`]
    /// stores the new one afterwards).
    pub fn set_manga_edit(&self, manga_id: i64, edit: &MangaEdit) -> Result<()> {
        let before = self.manga_edit(manga_id)?.cover;
        let after = self.write_edit(manga_id, edit.clone())?.cover;
        if before != after {
            self.remove_custom_covers(manga_id);
        }
        Ok(())
    }

    /// The row only, for use inside a transaction. Returns what was kept.
    pub(crate) fn write_edit(&self, manga_id: i64, edit: MangaEdit) -> Result<MangaEdit> {
        let Some(source) = self.source_details(manga_id)? else { return Ok(MangaEdit::default()) };
        let e = edit.cleaned(&source);
        if e.is_empty() {
            self.db.execute("DELETE FROM manga_edit WHERE manga_id = ?1", [manga_id])?;
            return Ok(e);
        }
        let genre = e.genre.as_ref().map(|g| serde_json::to_string(g).unwrap_or_else(|_| "[]".into()));
        let (file, url) = match &e.cover {
            Some(CustomCover::File) => (true, None),
            Some(CustomCover::Url(u)) => (false, Some(u)),
            None => (false, None),
        };
        self.db.execute(
            "INSERT OR REPLACE INTO manga_edit (manga_id, title, author, artist, description, genre, status, cover_file, cover_url)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![manga_id, e.title, e.author, e.artist, e.description, genre, e.status, file, url],
        )?;
        Ok(e)
    }

    /// Where a picked cover's picture is kept (it may not be there yet, or any more). A web
    /// picture's name has its address in it, so one that arrives after the person picked
    /// something else can't take the new cover's place.
    pub fn custom_cover_path(&self, manga_id: i64, cover: &CustomCover) -> PathBuf {
        let name = match cover {
            CustomCover::File => format!("{manga_id}.jpg"),
            CustomCover::Url(url) => {
                let hash: String = Sha256::digest(url.as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect();
                format!("{manga_id}-{hash}.jpg")
            }
        };
        self.dir.join("custom_covers").join(name)
    }

    pub fn save_custom_cover(&self, manga_id: i64, cover: &CustomCover, jpeg: &[u8]) -> Result<()> {
        let path = self.custom_cover_path(manga_id, cover);
        let tmp = path.with_extension("part");
        std::fs::create_dir_all(self.dir.join("custom_covers"))?;
        std::fs::write(&tmp, jpeg)?;
        Ok(std::fs::rename(&tmp, &path)?)
    }

    /// Delete every picture kept for this manga's cover.
    pub(crate) fn remove_custom_covers(&self, manga_id: i64) {
        let (file, web) = (format!("{manga_id}.jpg"), format!("{manga_id}-"));
        for f in std::fs::read_dir(self.dir.join("custom_covers")).into_iter().flatten().flatten() {
            let name = f.file_name();
            let name = name.to_string_lossy();
            if name == file.as_str() || name.starts_with(&web) {
                let _ = std::fs::remove_file(f.path());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DataDir, Profiles, library::SourceChapter};

    fn setup() -> (tempfile::TempDir, ProfileStore) {
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::new(dir.path().join("data"));
        let p = Profiles::open(data.clone()).unwrap().create("A", None).unwrap();
        (dir, ProfileStore::open(&data, p.id).unwrap())
    }

    fn details(title: &str) -> MangaDetails {
        MangaDetails {
            source: 1,
            url: format!("/{title}"),
            title: title.into(),
            artist: Some("Source Artist".into()),
            author: Some("Source Author".into()),
            description: Some("Source text".into()),
            genre: vec!["Action".into()],
            status: 1,
            thumbnail_url: Some("https://source/cover.jpg".into()),
        }
    }

    fn add(store: &ProfileStore, title: &str) -> i64 {
        let id = store.upsert_manga(&details(title)).unwrap();
        store.set_favorite(id, true).unwrap();
        id
    }

    fn full_edit() -> MangaEdit {
        MangaEdit {
            title: Some("My title".into()),
            author: Some("My author".into()),
            artist: Some("My artist".into()),
            description: Some("My text".into()),
            genre: Some(vec!["Drama".into(), "Slow".into()]),
            status: Some(2),
            cover: Some(CustomCover::Url("https://mine/cover.jpg".into())),
        }
    }

    #[test]
    fn edits_lie_over_the_source_and_survive_a_refresh() {
        let (_d, store) = setup();
        let id = add(&store, "Orig");
        store.set_manga_edit(id, &full_edit()).unwrap();
        // The Source changes its own info meanwhile.
        store.upsert_manga(&MangaDetails { description: Some("New source text".into()), status: 6, ..details("Orig") }).unwrap();

        let e = store.manga(id).unwrap().unwrap();
        assert_eq!((e.title.as_str(), e.source_title.as_str()), ("My title", "Orig"));
        assert_eq!((e.status, e.source_status), (2, 6));
        assert_eq!((e.author.as_deref(), e.artist.as_deref()), (Some("My author"), Some("My artist")));
        assert_eq!(e.description.as_deref(), Some("My text"));
        assert_eq!(e.genre, ["Drama", "Slow"]);
        assert_eq!(e.custom_cover, Some(CustomCover::Url("https://mine/cover.jpg".into())));
        assert_eq!(e.thumbnail_url.as_deref(), Some("https://source/cover.jpg"), "the Source's, to fall back on");
        assert_eq!(store.manga_edit(id).unwrap(), full_edit());

        // Undoing shows what the Source says now.
        store.set_manga_edit(id, &MangaEdit::default()).unwrap();
        let e = store.manga(id).unwrap().unwrap();
        assert_eq!((e.title.as_str(), e.description.as_deref(), e.status), ("Orig", Some("New source text"), 6));
        assert_eq!((e.genre, e.custom_cover), (vec!["Action".to_owned()], None));
    }

    #[test]
    fn blank_or_the_sources_own_value_is_no_edit() {
        let (_d, store) = setup();
        let id = add(&store, "Orig");
        store
            .set_manga_edit(
                id,
                &MangaEdit {
                    title: Some(" Orig ".into()),
                    author: Some("   ".into()),
                    artist: Some("Source Artist".into()),
                    description: Some(String::new()),
                    genre: Some(vec![" ".into(), String::new()]),
                    status: Some(0),
                    cover: Some(CustomCover::Url("https://source/cover.jpg".into())),
                },
            )
            .unwrap();
        assert!(store.manga_edit(id).unwrap().is_empty());
        let rows: i64 = store.db.query_row("SELECT COUNT(*) FROM manga_edit", [], |r| r.get(0)).unwrap();
        assert_eq!(rows, 0, "nothing edited, no row");
        // The Source renames it: the new name shows.
        store.db.execute("UPDATE manga SET title = 'Renamed' WHERE id = ?1", [id]).unwrap();
        assert_eq!(store.manga(id).unwrap().unwrap().title, "Renamed");
        // Tags are trimmed and repeated ones dropped.
        store.set_manga_edit(id, &MangaEdit { genre: Some(vec![" A".into(), "b".into(), "a".into()]), ..Default::default() }).unwrap();
        assert_eq!(store.manga_edit(id).unwrap().genre, Some(vec!["A".to_owned(), "b".to_owned()]));
        // A Source that repeats a tag doesn't make its own list look edited.
        let messy = MangaDetails { genre: vec!["Action".into(), " action".into()], ..details("Messy") };
        let id = store.upsert_manga(&messy).unwrap();
        store.set_manga_edit(id, &MangaEdit { genre: Some(messy.genre), ..Default::default() }).unwrap();
        assert!(store.manga_edit(id).unwrap().is_empty());
    }

    #[test]
    fn edited_titles_show_and_sort_everywhere() {
        let (_d, store) = setup();
        let (a, _m, z) = (add(&store, "Aaa"), add(&store, "Mmm"), add(&store, "Zzz"));
        store.set_manga_edit(a, &MangaEdit { title: Some("yyy".into()), ..Default::default() }).unwrap();
        let titles = |v: Vec<crate::LibraryEntry>| v.into_iter().map(|m| m.title).collect::<Vec<_>>();
        assert_eq!(titles(store.library().unwrap()), ["Mmm", "yyy", "Zzz"]);

        store.sync_chapters(a, &[SourceChapter { url: "c".into(), name: "c".into(), chapter_number: 1.0, ..Default::default() }]).unwrap();
        let ch = store.chapters(a).unwrap()[0].id;
        store.record_progress(ch, 0, true, 5000).unwrap();
        assert_eq!(store.history(10).unwrap()[0].title, "yyy");
        assert_eq!(store.reading_time_by_manga().unwrap(), [(a, "yyy".to_owned(), 5000)]);

        store.record_update_failure(z, "x").unwrap();
        store.record_update_failure(a, "x").unwrap();
        let failing: Vec<String> = store.update_failures().unwrap().into_iter().map(|f| f.title).collect();
        assert_eq!(failing, ["yyy", "Zzz"]);
    }

    #[test]
    fn edited_status_doesnt_stop_updates() {
        let (_d, store) = setup();
        let id = add(&store, "Orig");
        store.set_manga_edit(id, &MangaEdit { status: Some(2), ..Default::default() }).unwrap();
        store.record_update_failure(id, "HTTP 503").unwrap();
        assert_eq!(store.forget_unchecked_update_failures().unwrap(), 0, "the Source says Ongoing, so it's still checked");
        assert_eq!(store.update_failures().unwrap().len(), 1);
    }

    #[test]
    fn taking_the_cover_away_deletes_its_picture() {
        let (_d, store) = setup();
        let id = add(&store, "Orig");
        // Another manga whose id starts with the same digits keeps its own.
        let other: i64 = format!("{id}1").parse().unwrap();
        store.save_custom_cover(other, &CustomCover::File, b"other").unwrap();
        let file = CustomCover::File;
        let (one, two) = (CustomCover::Url("https://a/1.jpg".into()), CustomCover::Url("https://a/2.jpg".into()));
        let set = |title: Option<&str>, cover: Option<&CustomCover>| {
            store.set_manga_edit(id, &MangaEdit { title: title.map(Into::into), cover: cover.cloned(), ..Default::default() }).unwrap()
        };
        let kept = |c| std::fs::read(store.custom_cover_path(id, c)).ok();

        set(None, Some(&file));
        store.save_custom_cover(id, &file, b"jpeg").unwrap();
        set(Some("T"), Some(&file));
        assert_eq!(kept(&file).as_deref(), Some(&b"jpeg"[..]), "another edit keeps it");
        set(Some("T"), Some(&one));
        store.save_custom_cover(id, &one, b"one").unwrap();
        assert_eq!((kept(&file), kept(&one).as_deref()), (None, Some(&b"one"[..])));
        // A web picture still on its way when the cover changed can't become the new cover's.
        set(Some("T"), Some(&file));
        store.save_custom_cover(id, &file, b"mine").unwrap();
        store.save_custom_cover(id, &one, b"late").unwrap();
        assert_eq!(kept(&file).as_deref(), Some(&b"mine"[..]));
        set(Some("T"), Some(&two));
        assert_eq!((kept(&file), kept(&one), kept(&two)), (None, None, None));
        set(None, None);
        assert_eq!(std::fs::read(store.custom_cover_path(other, &file)).unwrap(), b"other");
    }
}
