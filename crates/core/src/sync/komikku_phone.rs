//! A stand-in for a phone running Komikku's sync (v1.14.3), for the bridge's tests and the
//! bridge example: Komikku's merge (`SyncService.mergeSyncData`), what its sync then restores
//! (`SyncManager.syncData`, `MangaRestorer` with `isSync`), and what its database's triggers do
//! (`mangas.sq`, `chapters.sq`). Only what decides where each change ends up; not Komikku.
//!
//! The phone's database is kept as a backup: `categories` of a manga are orders in
//! `db.categories`, `favorite_modified_at` is seconds, `date_added` and history are milliseconds,
//! a chapter's `last_modified_at` is seconds.

use std::collections::{HashMap, HashSet};

use tachibk::{Backup, BackupCategory, BackupChapter, BackupHistory, BackupManga};

fn key(m: &BackupManga) -> (i64, String) {
    (m.source_id(), m.url.clone().unwrap_or_default())
}

/// Komikku's `mergeSyncData(local = phone, remote = file)`: the file it uploads.
pub fn komikku_merge(phone: &Backup, file: &Backup) -> Backup {
    let categories = merge_categories(&phone.categories, &file.categories);
    let order_by_name: HashMap<&str, i64> = categories.iter().filter_map(|c| Some((c.name.as_deref()?, c.order))).collect();
    // `updateCategories`: a manga's orders, read in its own side's categories, as the merged orders.
    let remap = |m: &mut BackupManga, cats: &[BackupCategory]| {
        let name_by_order: HashMap<i64, &str> = cats.iter().filter_map(|c| Some((c.order, c.name.as_deref()?))).collect();
        m.categories = m.categories.iter().filter_map(|o| order_by_name.get(name_by_order.get(o)?).copied()).collect();
    };
    let local: HashMap<_, &BackupManga> = phone.manga.iter().map(|m| (key(m), m)).collect();
    let remote: HashMap<_, &BackupManga> = file.manga.iter().map(|m| (key(m), m)).collect();
    let mut seen = HashSet::new();
    let mut manga = Vec::new();
    for k in phone.manga.iter().chain(&file.manga).map(key) {
        if !seen.insert(k.clone()) {
            continue;
        }
        manga.push(match (local.get(&k), remote.get(&k)) {
            (Some(l), None) => {
                let mut m = (*l).clone();
                remap(&mut m, &phone.categories);
                m
            }
            (None, Some(r)) => {
                let mut m = (*r).clone();
                remap(&mut m, &file.categories);
                m
            }
            (Some(l), Some(r)) => {
                let local_wins = l.version >= r.version;
                let (mut merged, merged_cats, other, other_cats) =
                    if local_wins { ((*l).clone(), &phone.categories, *r, &file.categories) } else { ((*r).clone(), &file.categories, *l, &phone.categories) };
                merged.chapters = merge_chapters(&l.chapters, &r.chapters);
                remap(&mut merged, merged_cats);
                // KMK: the Library state comes from the side that changed it last.
                if other.favorite_modified_at.unwrap_or(0) > merged.favorite_modified_at.unwrap_or(0) {
                    merged.favorite = other.favorite;
                    merged.favorite_modified_at = other.favorite_modified_at;
                    merged.date_added = other.date_added;
                    let mut o = other.clone();
                    remap(&mut o, other_cats);
                    merged.categories = o.categories;
                }
                merged
            }
            (None, None) => unreachable!(),
        });
    }
    Backup { manga, categories, ..phone.clone() }
}

fn merge_chapters(local: &[BackupChapter], remote: &[BackupChapter]) -> Vec<BackupChapter> {
    let url = |c: &BackupChapter| c.url.clone().unwrap_or_default();
    let l: HashMap<_, &BackupChapter> = local.iter().map(|c| (url(c), c)).collect();
    let r: HashMap<_, &BackupChapter> = remote.iter().map(|c| (url(c), c)).collect();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for u in local.iter().chain(remote).map(url) {
        if !seen.insert(u.clone()) {
            continue;
        }
        out.push(match (l.get(&u), r.get(&u)) {
            (Some(a), None) => (*a).clone(),
            (None, Some(b)) => (*b).clone(),
            (Some(a), Some(b)) if a.version >= b.version => {
                let mut c = (*a).clone();
                if local.len() < remote.len() {
                    c.source_order = b.source_order;
                }
                c
            }
            (Some(_), Some(b)) => (*b).clone(),
            (None, None) => unreachable!(),
        });
    }
    out
}

/// Union by name; the larger order wins. A category is never removed.
fn merge_categories(local: &[BackupCategory], remote: &[BackupCategory]) -> Vec<BackupCategory> {
    let r: HashMap<_, &BackupCategory> = remote.iter().map(|c| (c.name.clone(), c)).collect();
    let mut out: Vec<BackupCategory> = Vec::new();
    for c in local {
        if out.iter().any(|o| o.name == c.name) {
            continue;
        }
        out.push(match r.get(&c.name) {
            Some(rc) if c.order <= rc.order => (*rc).clone(),
            _ => c.clone(),
        });
    }
    for c in remote {
        if !out.iter().any(|o| o.name == c.name) {
            out.push(c.clone());
        }
    }
    out
}

/// A phone with Komikku's WebDAV sync on.
#[derive(Clone, Debug, Default)]
pub struct StandInPhone {
    /// The phone's database.
    pub db: Backup,
    /// Komikku's `lastSyncTimestamp` is set.
    pub synced: bool,
    /// The phone's clock, in milliseconds.
    pub now_ms: i64,
}

impl StandInPhone {
    fn now_s(&self) -> i64 {
        self.now_ms / 1000
    }

    fn find(&mut self, source: i64, url: &str) -> Option<&mut BackupManga> {
        self.db.manga.iter_mut().find(|m| m.source_id() == source && m.url.as_deref() == Some(url))
    }

    /// What Komikku sends: the entries with a Library time (`getMangasWithFavoriteTimestamp`).
    pub fn backup(&self) -> Backup {
        let mut b = self.db.clone();
        b.manga.retain(|m| m.favorite_modified_at.is_some());
        b
    }

    /// One sync. `served`: the server's file (`None`: there's none, 404). Returns the file the
    /// phone uploads, and restores what it took as Komikku does.
    pub fn sync(&mut self, served: Option<&Backup>) -> Backup {
        let local = self.backup();
        let Some(remote) = served else {
            self.synced = true;
            return local;
        };
        let merged = komikku_merge(&local, remote);
        if merged.manga.is_empty() {
            return merged; // "No data found on remote server."
        }
        if !self.synced && !local.manga.is_empty() {
            self.synced = true;
            return merged; // A first sync only updates the server's file.
        }
        self.restore(&merged);
        self.synced = true;
        merged
    }

    fn restore(&mut self, merged: &Backup) {
        // Categories by name; one the phone hasn't got goes after its last.
        for c in &merged.categories {
            if !self.db.categories.iter().any(|d| d.name == c.name) {
                let order = self.db.categories.iter().map(|d| d.order).max().map_or(0, |o| o + 1);
                self.db.categories.push(BackupCategory { order, ..c.clone() });
            }
        }
        let name_by_order: HashMap<i64, Option<String>> = merged.categories.iter().map(|c| (c.order, c.name.clone())).collect();
        let db_order: HashMap<Option<String>, i64> = self.db.categories.iter().map(|c| (c.name.clone(), c.order)).collect();
        let now_s = self.now_s();
        for rm in &merged.manga {
            let (source, url) = key(rm);
            if !rm.is_favorite() {
                // `updateNonFavorites`: out of the Library, with the synced time.
                if let Some(d) = self.find(source, &url)
                    && d.is_favorite()
                {
                    d.favorite = Some(false);
                    d.favorite_modified_at = rm.favorite_modified_at.or(Some(now_s));
                }
                continue;
            }
            let orders: Vec<i64> = rm.categories.iter().filter_map(|o| db_order.get(name_by_order.get(o)?).copied()).collect();
            let i = match self.db.manga.iter().position(|m| key(m) == (source, url.clone())) {
                Some(i) => {
                    let d = &self.db.manga[i];
                    let differs = d.version != rm.version
                        || d.favorite != rm.favorite
                        || d.chapters.len() != rm.chapters.len()
                        || rm.chapters.iter().any(|c| !d.chapters.iter().any(|dc| dc.url == c.url && dc.version == c.version))
                        || d.categories.iter().collect::<HashSet<_>>() != rm.categories.iter().collect::<HashSet<_>>();
                    if !differs {
                        continue;
                    }
                    let d = &mut self.db.manga[i];
                    let date_added = if !d.is_favorite() { rm.date_added } else { d.date_added };
                    if rm.version > d.version {
                        let (chapters, history, categories) = (std::mem::take(&mut d.chapters), std::mem::take(&mut d.history), d.categories.clone());
                        // A merged manga's references are only ever added to (`MangaRestorer`).
                        let mut refs = std::mem::take(&mut d.merged_manga_references);
                        for r in &rm.merged_manga_references {
                            if !refs.iter().any(|x| x.merge_url == r.merge_url && x.manga_url == r.manga_url) {
                                refs.push(r.clone());
                            }
                        }
                        *d = BackupManga { chapters, history, categories, merged_manga_references: refs, ..rm.clone() };
                    }
                    d.favorite = Some(true);
                    d.date_added = date_added;
                    i
                }
                None => {
                    self.db.manga.push(BackupManga { chapters: vec![], history: vec![], categories: vec![], ..rm.clone() });
                    self.db.manga.len() - 1
                }
            };
            let d = &mut self.db.manga[i];
            d.favorite_modified_at = rm.favorite_modified_at.or(d.favorite_modified_at).or(Some(d.date_added / 1000));
            for c in &rm.chapters {
                match d.chapters.iter_mut().find(|dc| dc.url == c.url) {
                    None => d.chapters.push(BackupChapter { last_modified_at: 0, ..c.clone() }),
                    Some(dc) => {
                        let same = (dc.read, dc.bookmark, dc.last_page_read, &dc.name, &dc.scanlator, dc.chapter_number, dc.source_order)
                            == (c.read, c.bookmark, c.last_page_read, &c.name, &c.scanlator, c.chapter_number, c.source_order);
                        if same && dc.version == c.version {
                            continue;
                        }
                        if !same {
                            dc.bookmark = c.bookmark || dc.bookmark;
                            dc.read = c.read;
                            dc.last_page_read = c.last_page_read;
                            dc.source_order = dc.source_order.max(c.source_order);
                            dc.date_upload = dc.date_upload.min(c.date_upload);
                        }
                        dc.version = c.version;
                        dc.last_modified_at = now_s; // the trigger
                    }
                }
            }
            // An empty list leaves the manga's categories as they were.
            if !orders.is_empty() {
                d.categories = orders;
            }
            for h in &rm.history {
                if !d.chapters.iter().any(|c| c.url == h.url) {
                    continue;
                }
                match d.history.iter_mut().find(|dh| dh.url == h.url) {
                    Some(dh) => {
                        dh.last_read = Some(dh.last_read.unwrap_or(0).max(h.last_read.unwrap_or(0)));
                        dh.read_duration = dh.read_duration.max(h.read_duration);
                    }
                    None => d.history.push(h.clone()),
                }
            }
        }
        // A reference whose manga the phone doesn't have is skipped (`MangaRestorer`).
        let have: HashSet<(i64, String)> = self.db.manga.iter().map(key).collect();
        for m in self.db.manga.iter_mut().filter(|m| m.source_id() == 6969) {
            m.merged_manga_references.retain(|r| r.manga_source_id == 6969 || have.contains(&(r.manga_source_id, r.manga_url.clone())));
        }
    }

    /// Reading on the phone: the chapter's place, its version and the manga's go up, and its
    /// history has the time.
    pub fn read(&mut self, source: i64, manga_url: &str, chapter_url: &str, page: i64, finished: bool) {
        let (now_ms, now_s) = (self.now_ms, self.now_s());
        let m = self.find(source, manga_url).expect("a manga on the phone");
        let c = m.chapters.iter_mut().find(|c| c.url.as_deref() == Some(chapter_url)).expect("a chapter on the phone");
        c.last_page_read = page;
        c.read = finished;
        c.version += 1;
        c.last_modified_at = now_s;
        m.version += 1;
        match m.history.iter_mut().find(|h| h.url.as_deref() == Some(chapter_url)) {
            Some(h) => {
                h.last_read = Some(now_ms);
                h.read_duration += 1_000;
            }
            None => m.history.push(BackupHistory { url: Some(chapter_url.into()), last_read: Some(now_ms), read_duration: 1_000 }),
        }
    }

    /// Bookmarking a chapter on the phone.
    pub fn bookmark(&mut self, source: i64, manga_url: &str, chapter_url: &str, on: bool) {
        let now_s = self.now_s();
        let m = self.find(source, manga_url).expect("a manga on the phone");
        let c = m.chapters.iter_mut().find(|c| c.url.as_deref() == Some(chapter_url)).expect("a chapter on the phone");
        c.bookmark = on;
        c.version += 1;
        c.last_modified_at = now_s;
        m.version += 1;
    }

    /// Adding to (or taking out of) the Library on the phone.
    pub fn set_favorite(&mut self, source: i64, url: &str, favorite: bool) {
        let (now_ms, now_s) = (self.now_ms, self.now_s());
        let m = self.find(source, url).expect("a manga on the phone");
        if m.is_favorite() != favorite {
            m.favorite = Some(favorite);
            m.favorite_modified_at = Some(now_s);
            m.version += 1;
            if favorite {
                m.date_added = now_ms;
            }
        }
    }

    /// A manga found in a Source and added to the Library on the phone.
    pub fn add(&mut self, manga: BackupManga) {
        let (now_ms, now_s) = (self.now_ms, self.now_s());
        self.db.manga.push(BackupManga { favorite: Some(true), date_added: now_ms, favorite_modified_at: Some(now_s), ..manga });
    }

    /// The manga's categories on the phone (made if missing). Komikku changes no time or
    /// version for this.
    pub fn set_categories(&mut self, source: i64, url: &str, names: &[&str]) {
        let mut orders = Vec::new();
        for n in names {
            let order = match self.db.categories.iter().find(|c| c.name.as_deref() == Some(n)) {
                Some(c) => c.order,
                None => {
                    let order = self.db.categories.iter().map(|c| c.order).max().map_or(0, |o| o + 1);
                    self.db.categories.push(BackupCategory { name: Some((*n).into()), order, ..Default::default() });
                    order
                }
            };
            orders.push(order);
        }
        self.find(source, url).expect("a manga on the phone").categories = orders;
    }

    /// The manga's chapter, as the phone has it.
    pub fn chapter(&self, source: i64, manga_url: &str, chapter_url: &str) -> Option<&BackupChapter> {
        self.db.manga.iter().find(|m| m.source_id() == source && m.url.as_deref() == Some(manga_url))?.chapters.iter().find(|c| c.url.as_deref() == Some(chapter_url))
    }

    /// The names of the manga's categories on the phone.
    pub fn categories_of(&self, source: i64, url: &str) -> Vec<String> {
        let Some(m) = self.db.manga.iter().find(|m| m.source_id() == source && m.url.as_deref() == Some(url)) else { return vec![] };
        let mut v: Vec<String> = m.categories.iter().filter_map(|o| self.db.categories.iter().find(|c| c.order == *o)?.name.clone()).collect();
        v.sort();
        v
    }

    pub fn is_favorite(&self, source: i64, url: &str) -> bool {
        self.db.manga.iter().any(|m| m.source_id() == source && m.url.as_deref() == Some(url) && m.is_favorite())
    }
}
