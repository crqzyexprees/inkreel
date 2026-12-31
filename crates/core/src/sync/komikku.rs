//! The bridge to a phone running Komikku: what to do with one chapter when Komikku's sync file
//! (`backup.proto`, not encrypted) and this Profile disagree.
//!
//! Komikku's own rule (`SyncService.mergeChapters`): each chapter has a `version` counter that
//! goes up by one per change; when merging, the phone takes the file's copy only if the file's
//! `version` is higher, and keeps its own on a tie. Inkreel can't change that rule, but it can
//! choose what it writes: when Inkreel's copy is the newer one it writes `version` one above
//! the phone's, so the phone takes it; when the phone's is newer Inkreel takes the phone's.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde_json::Value;

use super::store::{
    MangaRide, SEP, category_key, category_value, chapter_key, chapter_value, cmp_of, edit_key, edit_value, manga_key, manga_value, member_key,
    member_value, feed_key, feed_value, parts, saved_search_key, saved_search_value,
};
use super::{Reg, Stamp, State};

fn manga_custom_edit(m: &tachibk::BackupManga) -> Option<Vec<u8>> {
    let title = m.custom_title.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let author = m.custom_author.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let artist = m.custom_artist.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let description = m.custom_description.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let tags: Vec<&str> = m.custom_genre.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
    let genre = (!tags.is_empty()).then(|| serde_json::to_string(&tags).unwrap_or_else(|_| "[]".into()));
    let status = (m.custom_status != 0).then_some(m.custom_status as i64);
    let cover_url = m.custom_thumbnail_url.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if title.is_none()
        && author.is_none()
        && artist.is_none()
        && description.is_none()
        && genre.is_none()
        && status.is_none()
        && cover_url.is_none()
    {
        return None;
    }
    Some(edit_value(title, author, artist, description, genre.as_deref(), status, cover_url))
}

fn custom_patch_from(cmp: &Value) -> Option<tachibk::raw::CustomEditPatch> {
    let text = |i: usize| cmp.get(i).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned);
    let genre: Vec<String> = cmp
        .get(4)
        .and_then(Value::as_str)
        .and_then(|s| serde_json::from_str::<Vec<String>>(s).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect();
    let p = tachibk::raw::CustomEditPatch {
        title: text(0),
        author: text(1),
        artist: text(2),
        description: text(3),
        genre,
        status: cmp.get(5).and_then(Value::as_i64).unwrap_or(0) as i32,
        thumbnail_url: text(6),
    };
    (p != tachibk::raw::CustomEditPatch::default()).then_some(p)
}

fn manga_custom_patch(m: &tachibk::BackupManga) -> Option<tachibk::raw::CustomEditPatch> {
    manga_custom_edit(m).as_deref().and_then(cmp_of).and_then(|c| custom_patch_from(&c))
}

/// Komikku's file read as sync registers: what the phone changed since `base`, its last file
/// (all of it when there's none), and this Profile hasn't got. Stamps are the phone's own
/// times in the shared time (phone ms + `offset`; no time becomes 1, old news; nothing later
/// than `now`, so a phone clock running ahead can't drag the shared clock along).
///
/// Komikku's restore of a merged file stamps every chapter it touches with the phone's time
/// and keeps a bookmark either side has, but only a change made on the phone raises a
/// chapter's `version` (and the history's last read); its library time is set to the synced
/// one. So a chapter is news when its version or its last read went up since `base`, a manga's
/// Library state when its `favoriteModifiedAt` (seconds) did, a membership when it wasn't in
/// `base`; what this Profile never noted is news either way. Taking out of the Library raises a
/// manga's version too, so a Library change in the same second (Komikku's times are seconds)
/// is still news. A change to a value the phone had in `base` is stamped after that value, as
/// a change made on this computer is ([`State::set_local`]). `held` is this Profile's last
/// noted state: a category it already has keeps its value (Komikku's order isn't our sort).
pub fn phone_state(file: &tachibk::Backup, base: Option<&tachibk::Backup>, held: &State, offset: i64, now: u64) -> State {
    let at = |phone_ms: i64| -> Stamp {
        let time = if phone_ms <= 0 { 1 } else { (phone_ms as i128 + offset as i128).clamp(1, now.max(1) as i128) as u64 };
        Stamp { time, dev: KOMIKKU_DEV }
    };
    let now_stamp = Stamp { time: now, dev: KOMIKKU_DEV };
    let names = |b: &tachibk::Backup| -> HashMap<i64, String> {
        b.categories.iter().filter_map(|c| Some((c.order, c.name.clone()?))).collect()
    };
    let member_names = |m: &tachibk::BackupManga, names: &HashMap<i64, String>| -> BTreeSet<String> {
        m.categories.iter().filter_map(|o| names.get(o).cloned()).collect()
    };
    let last_read = |m: &tachibk::BackupManga, url: &str| -> i64 {
        m.history.iter().filter(|h| h.url.as_deref() == Some(url)).filter_map(|h| h.last_read).max().unwrap_or(0)
    };
    // What the phone had in its last file (nothing there: not had).
    let had = base.map(|b| phone_state(b, None, &State::default(), offset, now));
    let mut st = State::default();
    // `unchanged`: the phone has it as it was in its last file, from an earlier merge.
    let mut put = |key: String, mut stamp: Stamp, value: Option<Vec<u8>>, unchanged: bool| {
        let h = held.regs.get(&key);
        if h.is_some_and(|h| h.value == value) || (unchanged && h.is_some()) {
            return;
        }
        if let (Some(h), Some(had)) = (h, &had)
            && had.regs.get(&key).and_then(|r| r.value.as_ref()) == h.value.as_ref()
        {
            stamp.time = stamp.time.max(h.stamp.time.saturating_add(1));
        }
        st.merge_reg(&key, &Reg { stamp, value });
    };

    let file_names = names(file);
    let base_names = base.map(names).unwrap_or_default();
    // A part absent from the whole file (e.g. a Komikku sync option turned off) counts as not
    // sent, never as removals.
    let file_has_categories = !file.categories.is_empty() || file.manga.iter().any(|m| !m.categories.is_empty());
    let file_has_edits = file.manga.iter().any(|m| manga_custom_edit(m).is_some());
    let base_manga: HashMap<(i64, &str), &tachibk::BackupManga> =
        base.iter().flat_map(|b| &b.manga).filter_map(|m| Some(((m.source_id(), m.url.as_deref()?), m))).collect();
    for m in &file.manga {
        let (source, Some(url)) = (m.source_id(), m.url.as_deref()) else { continue };
        // The phone's merged manga are left alone until Sync carries merges: taken in as
        // plain manga they'd arrive without their Sources, and overwrite a merge made here.
        if source == crate::MERGED_SOURCE {
            continue;
        }
        let was = base_manga.get(&(source, url)).copied();
        let fav_s = m.favorite_modified_at.unwrap_or(0);
        let fav_at = at(fav_s.saturating_mul(1000));
        let fav_changed =
            was.is_none_or(|b| fav_s > b.favorite_modified_at.unwrap_or(0) || (m.is_favorite() != b.is_favorite() && m.version > b.version));
        let ride = MangaRide {
            title: m.title.clone(),
            artist: m.artist.clone(),
            author: m.author.clone(),
            description: m.description.clone(),
            genre: serde_json::to_string(&m.genre).unwrap_or_else(|_| "[]".into()),
            status: m.status as i64,
            thumbnail_url: m.thumbnail_url.clone(),
            date_added: m.date_added,
        };
        put(manga_key(source, url), fav_at, Some(manga_value(m.is_favorite(), &ride)), !fav_changed);
        for c in &m.chapters {
            let Some(curl) = c.url.as_deref() else { continue };
            let place = |m: &tachibk::BackupManga, c: &tachibk::BackupChapter| -> [i64; 5] {
                let h = m.history.iter().find(|h| h.url.as_deref() == Some(curl));
                let (last, dur) = h.map_or((0, 0), |h| (h.last_read.unwrap_or(0), h.read_duration));
                [c.read as i64, c.bookmark as i64, c.last_page_read, last, dur]
            };
            let mut cmp = place(m, c);
            let last = cmp[3];
            // A field as the phone had it in its last file wasn't changed there: this Profile's
            // value stands (Komikku keeps a bookmark either side has and the later reading
            // time, so its copy of one taken off or removed from History here isn't news).
            // And when every field the phone changed was as this Profile has it, the phone changed
            // it after seeing this Profile's value: its change is the later one, whatever its
            // clock (Komikku keeps a chapter's time in seconds).
            let key = chapter_key(source, url, curl);
            let mut after_ours = false;
            if let Some(b) = was
                && let Some(bc) = b.chapters.iter().find(|bc| bc.url.as_deref() == Some(curl))
                && let Some(ours) = held.regs.get(&key).and_then(|r| r.value.as_deref()).and_then(cmp_of)
            {
                let before = place(b, bc);
                let (mut changed, mut clash) = (false, false);
                for i in 0..5 {
                    let o = num(&ours, i);
                    if cmp[i] == before[i] {
                        cmp[i] = o;
                    } else {
                        changed = true;
                        clash |= o != before[i] && o != cmp[i];
                    }
                }
                after_ours = changed && !clash;
            }
            let mut stamp = at((c.last_modified_at.saturating_mul(1000)).max(last));
            if let Some(h) = held.regs.get(&key).filter(|_| after_ours) {
                stamp.time = stamp.time.max(h.stamp.time.saturating_add(1));
            }
            let v = chapter_value(
                cmp,
                c.name.as_deref().unwrap_or(curl),
                c.scanlator.as_deref(),
                c.chapter_number as f64,
                c.date_upload,
                c.source_order,
            );
            let unchanged = was.is_some_and(|b| {
                b.chapters.iter().any(|bc| bc.url.as_deref() == Some(curl) && bc.version >= c.version) && last_read(b, curl) >= last
            });
            put(key, stamp, Some(v), unchanged);
        }
        let had = was.map(|b| member_names(b, &base_names)).unwrap_or_default();
        let has = member_names(m, &file_names);
        for name in &has {
            put(member_key(source, url, name), fav_at, Some(member_value()), had.contains(name));
        }
        // Taken out of a category on the phone since its last file; not when this copy is behind
        // that file (Komikku uploads its own copy unmerged after a server's 304, and a phone
        // that didn't restore at its first sync lacks what the server had), and not when
        // categories are absent from the whole file (Komikku's Categories sync option off).
        let behind = was.is_some_and(|b| fav_s < b.favorite_modified_at.unwrap_or(0) || m.version < b.version);
        if file_has_categories {
            for name in had.difference(&has).filter(|_| !behind) {
                put(member_key(source, url, name), if fav_changed { fav_at } else { now_stamp }, None, false);
            }
        }
        // Edit info (Komikku's custom fields 602, 603, 800–805).
        let edit = manga_custom_edit(m);
        let was_edit = was.and_then(manga_custom_edit);
        let edit_at = at(m.last_modified_at.saturating_mul(1000).max(fav_s.saturating_mul(1000)));
        if edit.is_some() {
            let unchanged = was.is_some_and(|b| was_edit == edit && b.version >= m.version);
            put(edit_key(source, url), edit_at, edit, unchanged);
        } else if was_edit.is_some() && file_has_edits && !behind {
            put(edit_key(source, url), if edit_at.time > 1 { edit_at } else { now_stamp }, None, false);
        }
    }
    let base_has = |name: &str| base_names.values().any(|n| n == name);
    for c in &file.categories {
        let Some(name) = c.name.as_deref() else { continue };
        let key = category_key(name);
        let ours = held.regs.get(&key).and_then(|r| r.value.clone());
        let v = ours.unwrap_or_else(|| category_value(c.order, c.flags, c.hidden));
        put(key, at(c.last_modified_at.saturating_mul(1000)), Some(v), base_has(name));
    }
    // Saved searches (field 600). Absent from the file is never a deletion.
    let base_saved: HashMap<(i64, String), (&str, &str)> = base
        .iter()
        .flat_map(|b| &b.saved_searches)
        .map(|s| ((s.source, s.name.to_ascii_lowercase()), (s.query.as_str(), s.filter_list.as_str())))
        .collect();
    for s in &file.saved_searches {
        if s.name.trim().is_empty() {
            continue;
        }
        let k = saved_search_key(s.source, &s.name);
        let v = saved_search_value(&s.name, &s.query, &s.filter_list);
        let unchanged = base_saved.get(&(s.source, s.name.to_ascii_lowercase())) == Some(&(s.query.as_str(), s.filter_list.as_str()));
        put(k, now_stamp, Some(v), unchanged);
    }
    // Feeds (field 610). Komikku's sync doesn't merge them: every file it uploads after a merge
    // has none, so they're only in one uploaded as the phone had it (its first). Taken when
    // there, never a removal when not, and never sent (see `file_edits`). A Feed's place is
    // Inkreel's own: the phone's come after, in the file's order.
    let feed_name = |f: &tachibk::BackupFeed| f.saved_search.as_ref().map(|s| s.name.trim().to_owned());
    let base_feeds: HashSet<String> = base
        .iter()
        .flat_map(|b| &b.feeds)
        .map(|f| feed_key(f.source, f.is_global(), feed_name(f).as_deref()))
        .collect();
    let file_saved: HashSet<(i64, String)> = file.saved_searches.iter().map(|s| (s.source, s.name.to_ascii_lowercase())).collect();
    for (i, f) in file.feeds.iter().enumerate() {
        let name = feed_name(f);
        if name.as_deref() == Some("") {
            continue;
        }
        let key = feed_key(f.source, f.is_global(), name.as_deref());
        // Its last file says little: Komikku's merged uploads have no Feeds, its unmerged ones
        // do. So a Feed this Profile already knows, removed here or not, is never news; the
        // cost is that one removed here can't be brought back from the phone's file.
        let unchanged = base_feeds.contains(&key) || held.regs.contains_key(&key);
        // The Feed carries its own copy of its saved search, which field 600 needn't have.
        if let (Some(s), Some(name)) = (&f.saved_search, &name)
            && !file_saved.contains(&(f.source, name.to_ascii_lowercase()))
        {
            let filters = if s.filter_list.trim().is_empty() { "[]" } else { s.filter_list.as_str() };
            put(saved_search_key(f.source, name), now_stamp, Some(saved_search_value(name, &s.query, filters)), unchanged);
        }
        let ours = held.regs.get(&key).and_then(|r| r.value.clone());
        put(key, now_stamp, Some(ours.unwrap_or_else(|| feed_value(1000 + i as i64))), unchanged);
    }
    // A category gone from the phone's file isn't a deletion: Komikku's merge never drops one,
    // so it's a copy uploaded unmerged.
    st
}

/// The registers under `prefix`, with the rest of each key.
fn under<'a>(st: &'a State, prefix: String) -> impl Iterator<Item = (&'a str, &'a Reg)> + 'a {
    st.regs.range(prefix.clone()..).map_while(move |(k, r)| Some((k.strip_prefix(prefix.as_str())?, r)))
}

fn num(v: &Value, i: usize) -> i64 {
    v.get(i).and_then(Value::as_i64).unwrap_or(0)
}

/// A chapter only this Profile has, for Komikku's file (`at`: the phone's ms).
fn chapter_from(url: &str, cmp: &Value, ride: &Value, at: i64) -> tachibk::BackupChapter {
    tachibk::BackupChapter {
        url: Some(url.to_owned()),
        name: Some(ride.get(0).and_then(Value::as_str).unwrap_or(url).to_owned()),
        scanlator: ride.get(1).and_then(Value::as_str).map(str::to_owned),
        read: num(cmp, 0) != 0,
        bookmark: num(cmp, 1) != 0,
        last_page_read: num(cmp, 2),
        chapter_number: ride.get(2).and_then(Value::as_f64).unwrap_or(0.0) as f32,
        date_upload: num(ride, 3),
        source_order: num(ride, 4),
        date_fetch: at,
        last_modified_at: at / 1000,
        version: 1,
        ..Default::default()
    }
}

fn history_entry(url: &str, last: i64, dur: i64) -> tachibk::BackupHistory {
    tachibk::BackupHistory { url: Some(url.to_owned()), last_read: Some(last), read_duration: dur }
}

/// What `file` must be told so that Komikku's merge ends at `merged` (this Profile's state once
/// it has taken the phone's changes), as edits to the phone's own file. Only what differs is
/// edited, with Komikku's `version` and `favoriteModifiedAt` set so its merge takes it.
///
/// What Komikku's restore won't take isn't sent, so the file doesn't differ from this Profile
/// at every sync (and the phone's copy isn't then taken for a change made there): a category
/// removed here (its sync never removes one), a manga's last category taken away (an empty
/// list is ignored), a bookmark taken off (it keeps a bookmark either side has), a reading
/// time made earlier or removed from History (it keeps the later one). Those stay as they are
/// on the phone. Nor is a chapter the phone dropped put back, unless it was changed here.
pub fn file_edits(file: &tachibk::Backup, merged: &State, offset: i64) -> tachibk::raw::FileEdits {
    use tachibk::raw::{ChapterPatch, FileEdits, MangaPatch};
    let phone_ms = |t: u64| (t as i128 - offset as i128).clamp(0, i64::MAX as i128) as i64;
    let mut e = FileEdits::default();

    // Category orders: the file's, then the categories only this Profile has, after the largest.
    let mut orders: HashMap<String, i64> = file.categories.iter().filter_map(|c| Some((c.name.clone()?, c.order))).collect();
    let mut next = file.categories.iter().map(|c| c.order).max().map_or(1, |o| o + 1);
    for (name, reg) in under(merged, category_key("")) {
        let Some(cmp) = reg.value.as_deref().and_then(cmp_of) else { continue };
        if orders.contains_key(name) {
            continue;
        }
        e.add_categories.push(tachibk::BackupCategory { name: Some(name.to_owned()), order: next, flags: num(&cmp, 1), hidden: num(&cmp, 2) != 0, ..Default::default() });
        orders.insert(name.to_owned(), next);
        next += 1;
    }
    let file_names: HashMap<i64, &str> = file.categories.iter().filter_map(|c| Some((c.order, c.name.as_deref()?))).collect();
    // A manga's categories here (those Komikku can be told of), and the newest stamp among them.
    let members = |source: i64, url: &str| -> (BTreeSet<String>, u64) {
        let mut names = BTreeSet::new();
        let mut newest = 0;
        for (name, r) in under(merged, member_key(source, url, "")) {
            newest = newest.max(r.stamp.time);
            if r.value.is_some() && orders.contains_key(name) {
                names.insert(name.to_owned());
            }
        }
        (names, newest)
    };
    let order_of = |names: &BTreeSet<String>| -> Vec<i64> {
        let mut v: Vec<i64> = names.iter().filter_map(|n| orders.get(n).copied()).collect();
        v.sort_unstable();
        v
    };

    let mut in_file = HashSet::new();
    let file_has_chapters = file.manga.is_empty() || file.manga.iter().any(|m| !m.chapters.is_empty());
    for (mi, m) in file.manga.iter().enumerate() {
        let (source, Some(url)) = (m.source_id(), m.url.as_deref()) else { continue };
        in_file.insert((source, url));
        // Nothing here is said about the phone's merged manga (see `phone_state`).
        if source == crate::MERGED_SOURCE {
            continue;
        }
        let mut patch = MangaPatch { manga: mi, ..Default::default() };

        let mut file_chapters = HashSet::new();
        for (ci, c) in m.chapters.iter().enumerate() {
            let Some(curl) = c.url.as_deref() else { continue };
            file_chapters.insert(curl);
            let Some(reg) = merged.regs.get(&chapter_key(source, url, curl)) else { continue };
            let Some(cmp) = reg.value.as_deref().and_then(cmp_of) else { continue };
            let (read, bookmark, page) = (num(&cmp, 0) != 0, num(&cmp, 1) != 0 || c.bookmark, num(&cmp, 2));
            if (read, bookmark, page) != (c.read, c.bookmark, c.last_page_read) {
                let last_modified_at = phone_ms(reg.stamp.time) / 1000;
                e.chapters.push(ChapterPatch { manga: mi, chapter: ci, read, bookmark, last_page_read: page, last_modified_at, version: c.version + 1 });
            }
        }

        // Chapters only here, and the manga's history as this Profile has it.
        let file_history: BTreeMap<String, (i64, i64)> = m
            .history
            .iter()
            .filter_map(|h| Some((h.url.clone()?, (h.last_read.unwrap_or(0), h.read_duration))))
            .filter(|(_, (l, d))| *l != 0 || *d != 0)
            .collect();
        let mut history = file_history.clone();
        for (curl, reg) in under(merged, chapter_key(source, url, "")) {
            let Some((cmp, ride)) = reg.value.as_deref().and_then(parts) else { continue };
            // Only chapters read, bookmarked or marked on some computer go to the phone (its
            // Source gives it the rest); one from the phone that it no longer has, it dropped.
            // If Chapters sync is off on the phone (no manga has chapters), don't add chapters.
            let add = file_has_chapters && !file_chapters.contains(curl) && reg.stamp.dev != KOMIKKU_DEV && (0..5).any(|i| num(&cmp, i) != 0);
            if !file_chapters.contains(curl) && !add {
                continue;
            }
            let h = history.entry(curl.to_owned()).or_insert((0, 0));
            *h = (h.0.max(num(&cmp, 3)), h.1.max(num(&cmp, 4)));
            if *h == (0, 0) {
                history.remove(curl);
            }
            if add {
                e.add_chapters.push((mi, chapter_from(curl, &cmp, &ride, phone_ms(reg.stamp.time))));
            }
        }
        if history != file_history {
            patch.history = Some(history.iter().map(|(u, &(l, d))| history_entry(u, l, d)).collect());
            patch.version = Some(m.version + 1);
        }

        // Edit info (Komikku's custom fields 602, 603, 800–805). All-blank custom info isn't
        // sent because Komikku's restore ignores it (choice A).
        if let Some(custom) = merged.regs.get(&edit_key(source, url)).and_then(|r| r.value.as_deref()).and_then(cmp_of).and_then(|c| custom_patch_from(&c))
            && manga_custom_patch(m).as_ref() != Some(&custom)
        {
            patch.custom = Some(custom);
            patch.version = Some(patch.version.unwrap_or(m.version + 1));
        }

        // Library state: Komikku takes it from the side with the later favoriteModifiedAt.
        let mreg = merged.regs.get(&manga_key(source, url));
        let fav = mreg.and_then(|r| r.value.as_deref()).and_then(parts);
        let favorite = fav.as_ref().map_or(m.is_favorite(), |(c, _)| num(c, 0) != 0);
        let file_members: BTreeSet<String> = m.categories.iter().filter_map(|o| Some(file_names.get(o)?.to_string())).collect();
        let (names, member_at) = members(source, url);
        let move_to = (!names.is_empty() && names != file_members).then(|| order_of(&names));
        if favorite != m.is_favorite() || move_to.is_some() {
            // Komikku keeps it in seconds; one past the phone's so its merge takes this.
            let at = phone_ms(mreg.map_or(0, |r| r.stamp.time).max(member_at));
            patch.favorite = Some(favorite);
            patch.favorite_modified_at = Some((at / 1000).max(m.favorite_modified_at.unwrap_or(0) + 1));
            if favorite && !m.is_favorite() {
                patch.date_added = Some(fav.as_ref().map(|(_, r)| num(r, 7)).filter(|&d| d > 0).unwrap_or(at));
            }
            patch.categories = move_to;
        }
        if patch != (MangaPatch { manga: mi, ..Default::default() }) {
            e.manga.push(patch);
        }
    }

    // Library manga only this Profile has.
    for (rest, reg) in under(merged, format!("m{SEP}")) {
        let Some((source, url)) = rest.split_once(SEP).and_then(|(s, u)| Some((s.parse::<i64>().ok()?, u))) else { continue };
        if in_file.contains(&(source, url)) || source == crate::MERGED_SOURCE {
            continue;
        }
        let Some((cmp, ride)) = reg.value.as_deref().and_then(parts) else { continue };
        if num(&cmp, 0) == 0 {
            continue;
        }
        let text = |i: usize| ride.get(i).and_then(Value::as_str).map(str::to_owned);
        let (names, member_at) = members(source, url);
        let at = phone_ms(reg.stamp.time.max(member_at));
        let genre = text(4).map(|g| serde_json::from_str::<Vec<String>>(&g).unwrap_or_else(|_| g.split(", ").map(str::to_owned).collect()));
        let mut m = tachibk::BackupManga {
            source: Some(source),
            url: Some(url.to_owned()),
            title: text(0).unwrap_or_default(),
            artist: text(1),
            author: text(2),
            description: text(3),
            genre: genre.unwrap_or_default().into_iter().filter(|g| !g.is_empty()).collect(),
            status: num(&ride, 5) as i32,
            thumbnail_url: text(6),
            date_added: Some(num(&ride, 7)).filter(|&d| d > 0).unwrap_or(at),
            favorite: Some(true),
            favorite_modified_at: Some(at / 1000),
            last_modified_at: at / 1000,
            categories: order_of(&names),
            version: 1,
            ..Default::default()
        };
        for (curl, reg) in under(merged, chapter_key(source, url, "")) {
            let Some((cmp, ride)) = reg.value.as_deref().and_then(parts) else { continue };
            m.chapters.push(chapter_from(curl, &cmp, &ride, phone_ms(reg.stamp.time)));
            if num(&cmp, 3) != 0 || num(&cmp, 4) != 0 {
                m.history.push(history_entry(curl, num(&cmp, 3), num(&cmp, 4)));
            }
        }
        if let Some(custom) = merged.regs.get(&edit_key(source, url)).and_then(|r| r.value.as_deref()).and_then(cmp_of).and_then(|c| custom_patch_from(&c)) {
            m.custom_title = custom.title;
            m.custom_author = custom.author;
            m.custom_artist = custom.artist;
            m.custom_description = custom.description;
            m.custom_genre = custom.genre;
            m.custom_status = custom.status;
            m.custom_thumbnail_url = custom.thumbnail_url;
        }
        e.add_manga.push(m);
    }

    // Saved searches only this Profile has (field 600).
    let file_saved: HashSet<(i64, String)> = file
        .saved_searches
        .iter()
        .map(|s| (s.source, s.name.to_ascii_lowercase()))
        .collect();
    for (rest, reg) in under(merged, format!("s{SEP}")) {
        let Some((source, name_lower)) = rest.split_once(SEP).and_then(|(s, n)| Some((s.parse::<i64>().ok()?, n))) else { continue };
        if file_saved.contains(&(source, name_lower.to_owned())) {
            continue;
        }
        let Some(cmp) = reg.value.as_deref().and_then(cmp_of) else { continue };
        let name = cmp.get(0).and_then(Value::as_str).unwrap_or(name_lower);
        if name.trim().is_empty() {
            continue;
        }
        e.add_saved_searches.push(tachibk::BackupSavedSearch {
            source,
            name: name.to_owned(),
            query: cmp.get(1).and_then(Value::as_str).unwrap_or("").to_owned(),
            filter_list: cmp.get(2).and_then(Value::as_str).unwrap_or("[]").to_owned(),
        });
    }
    e
}

/// The device id Komikku's changes are stamped with here.
pub const KOMIKKU_DEV: u64 = 0;

/// What a phone's sync came to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BridgeReport {
    /// Changes the phone made that were taken here.
    pub taken: usize,
    /// Edits written into the phone's file: what it hadn't got.
    pub told: usize,
}

fn decode(bytes: &[u8]) -> crate::Result<tachibk::Backup> {
    if bytes.is_empty() { Ok(tachibk::Backup::default()) } else { Ok(tachibk::Backup::decode_bytes(bytes)?) }
}

/// What a phone sync will do before anything is written: used to pause for confirmation on the
/// first sync or when a single sync would remove more than 10 items from Inkreel.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BridgePreview {
    pub is_first: bool,
    pub adds_to_inkreel_manga: usize,
    pub adds_to_inkreel_categories: usize,
    pub adds_to_phone_manga: usize,
    pub places_from_phone: usize,
    pub places_to_phone: usize,
    pub removals_library: usize,
    pub removals_categories: usize,
    pub removals_edits: usize,
}

/// Above this many removals in one sync, pause and ask the person to confirm.
pub const REMOVAL_CONFIRM_THRESHOLD: usize = 10;

impl BridgePreview {
    pub fn has_large_removals(&self) -> bool {
        self.removals_library > REMOVAL_CONFIRM_THRESHOLD
            || self.removals_categories > REMOVAL_CONFIRM_THRESHOLD
            || self.removals_edits > REMOVAL_CONFIRM_THRESHOLD
    }

    pub fn needs_go(&self) -> bool {
        let first_has_work = self.is_first
            && (self.adds_to_inkreel_manga > 0
                || self.adds_to_inkreel_categories > 0
                || self.adds_to_phone_manga > 0
                || self.places_from_phone > 0
                || self.places_to_phone > 0
                || self.removals_library > 0);
        first_has_work || self.has_large_removals()
    }

    /// Short plain-language summary for Settings → Sync → Phone.
    pub fn summary(&self) -> String {
        let mut lines = Vec::new();
        if self.has_large_removals() {
            let mut parts = Vec::new();
            if self.removals_library > REMOVAL_CONFIRM_THRESHOLD {
                parts.push(format!("{} manga out of your Library", self.removals_library));
            }
            if self.removals_categories > REMOVAL_CONFIRM_THRESHOLD {
                parts.push(format!("categories cleared on {} manga", self.removals_categories));
            }
            if self.removals_edits > REMOVAL_CONFIRM_THRESHOLD {
                parts.push(format!("Edit info cleared on {} manga", self.removals_edits));
            }
            lines.push(format!("Large removal waiting for Go: {}", parts.join(", ")));
        } else if self.is_first {
            lines.push("First sync with the phone:".into());
        }
        if self.adds_to_inkreel_manga > 0 || self.adds_to_inkreel_categories > 0 {
            lines.push(format!(
                "Adds to Inkreel: {} manga, {} categories",
                self.adds_to_inkreel_manga, self.adds_to_inkreel_categories
            ));
        }
        if self.adds_to_phone_manga > 0 {
            lines.push(format!("Adds to the phone: {} manga", self.adds_to_phone_manga));
        }
        if self.places_from_phone > 0 || self.places_to_phone > 0 {
            lines.push(format!(
                "Reading places: {} taken from the phone, {} sent to it",
                self.places_from_phone, self.places_to_phone
            ));
        }
        lines.join("\n")
    }
}

/// Dry-run of [`bridge`]: simulates merging `file` with this Profile's state without writing
/// any phone changes to the database.
pub fn preview(store: &crate::ProfileStore, file: &[u8], base: Option<&[u8]>, wall_ms: u64) -> crate::Result<BridgePreview> {
    let phone = decode(file)?;
    let base_decoded = base.map(decode).transpose()?;
    let (_, held) = store.sync_capture(wall_ms)?;
    let mut clock = store.sync_clock()?;
    let (offset, now) = (clock.offset, clock.now(wall_ms));
    let news = phone_state(&phone, base_decoded.as_ref(), &held, offset, now);
    let mut merged = held.clone();
    let mut changed_keys = HashSet::new();
    for (k, r) in &news.regs {
        if merged.merge_reg(k, r) {
            changed_keys.insert(k.clone());
        }
    }
    let edits = file_edits(&phone, &merged, offset);

    let is_fav = |st: &State, k: &str| {
        st.regs
            .get(k)
            .and_then(|r| r.value.as_deref())
            .and_then(cmp_of)
            .is_some_and(|c| num(&c, 0) != 0)
    };
    let mut p = BridgePreview {
        is_first: base_decoded.is_none(),
        adds_to_phone_manga: edits.add_manga.len(),
        places_to_phone: edits.chapters.len() + edits.add_chapters.len(),
        ..Default::default()
    };
    for k in &changed_keys {
        if k.starts_with(&format!("m{SEP}")) {
            let was = is_fav(&held, k);
            let now_fav = is_fav(&merged, k);
            if !was && now_fav {
                p.adds_to_inkreel_manga += 1;
            } else if was && !now_fav {
                p.removals_library += 1;
            }
        } else if k.starts_with(&format!("k{SEP}")) {
            let was = held.regs.get(k).is_some_and(|r| r.value.is_some());
            let now_cat = merged.regs.get(k).is_some_and(|r| r.value.is_some());
            if !was && now_cat {
                p.adds_to_inkreel_categories += 1;
            }
        } else if k.starts_with(&format!("c{SEP}")) {
            p.places_from_phone += 1;
        } else if k.starts_with(&format!("e{SEP}")) {
            let was = held.regs.get(k).is_some_and(|r| r.value.is_some());
            let now_edit = merged.regs.get(k).is_some_and(|r| r.value.is_some());
            if was && !now_edit {
                p.removals_edits += 1;
            }
        }
    }
    // Count distinct manga whose categories were all cleared by this sync.
    let mut had_cats: HashSet<(String, String)> = HashSet::new();
    for (rest, r) in under(&held, format!("g{SEP}")) {
        if r.value.is_some() {
            let mut it = rest.split(SEP);
            if let (Some(s), Some(u)) = (it.next(), it.next()) {
                had_cats.insert((s.to_owned(), u.to_owned()));
            }
        }
    }
    let mut has_cats: HashSet<(String, String)> = HashSet::new();
    for (rest, r) in under(&merged, format!("g{SEP}")) {
        if r.value.is_some() {
            let mut it = rest.split(SEP);
            if let (Some(s), Some(u)) = (it.next(), it.next()) {
                has_cats.insert((s.to_owned(), u.to_owned()));
            }
        }
    }
    p.removals_categories = had_cats.difference(&has_cats).count();
    Ok(p)
}

/// Komikku's sync file `file` (as stored, gzip or not; empty: there's none yet) against this
/// Profile. `base`: the phone's file before this one (`None`: there was none). What the phone
/// changed since is taken here in one transaction ([`crate::ProfileStore::sync_merge`]), so it
/// also goes on to the other computers through the folder; what the phone hasn't got comes back
/// as its own file with only those fields edited ([`file_edits`]) and every other byte kept.
pub fn bridge(store: &crate::ProfileStore, file: &[u8], base: Option<&[u8]>, wall_ms: u64) -> crate::Result<(BridgeReport, Vec<u8>)> {
    let phone = decode(file)?;
    let base = base.map(decode).transpose()?;
    let held = store.sync_state()?;
    let mut clock = store.sync_clock()?;
    let (offset, now) = (clock.offset, clock.now(wall_ms));
    let news = phone_state(&phone, base.as_ref(), &held, offset, now);
    let (_, taken, merged) = store.sync_merge(&[news], wall_ms, None)?;
    let edits = file_edits(&phone, &merged, offset);
    let out = tachibk::raw::edit_file(file, &edits).ok_or_else(|| crate::Error::Sync("Komikku's file couldn't be read field by field".into()))?;
    let told = edits.chapters.len()
        + edits.manga.len()
        + edits.add_chapters.len()
        + edits.add_manga.len()
        + edits.add_categories.len()
        + edits.add_saved_searches.len();
    Ok((BridgeReport { taken, told }, out))
}

#[cfg(test)]
mod phone_state_tests {
    use super::*;
    use crate::sync::store::{category_key, category_value, chapter_key, cmp_of, manga_key, member_key};
    use crate::sync::{Reg, State};
    use tachibk::{Backup, BackupCategory, BackupChapter, BackupManga};

    const OFFSET: i64 = 5;
    const NOW: u64 = 9_000_000_000;

    fn manga(url: Option<&str>, chapters: Vec<BackupChapter>) -> BackupManga {
        BackupManga { source: Some(42), url: url.map(Into::into), title: "M".into(), chapters, ..Default::default() }
    }

    fn chapter(url: &str, page: i64, lmt_s: i64) -> BackupChapter {
        BackupChapter { url: Some(url.into()), last_page_read: page, last_modified_at: lmt_s, ..Default::default() }
    }

    fn category(name: &str, order: i64) -> BackupCategory {
        BackupCategory { name: Some(name.into()), order, ..Default::default() }
    }

    fn state(file: &Backup, base: Option<&Backup>, held: &State) -> State {
        phone_state(file, base, held, OFFSET, NOW)
    }

    #[test]
    fn phone_reading_becomes_chapter_registers() {
        let file = Backup { manga: vec![manga(Some("/m/1"), vec![chapter("/m/1/c/1", 7, 1000)])], ..Default::default() };
        let st = state(&file, None, &State::default());
        let r = &st.regs[&chapter_key(42, "/m/1", "/m/1/c/1")];
        assert_eq!(cmp_of(r.value.as_deref().unwrap()), Some(serde_json::json!([0, 0, 7, 0, 0])));
        assert_eq!((r.stamp.time, r.stamp.dev), (1_000_000 + OFFSET as u64, KOMIKKU_DEV));
    }

    #[test]
    fn history_joins_its_chapter() {
        let mut m = manga(Some("/m/1"), vec![chapter("/m/1/c/1", 7, 1000)]);
        m.history = vec![tachibk::BackupHistory { url: Some("/m/1/c/1".into()), last_read: Some(3_000_000), read_duration: 60_000 }];
        let st = state(&Backup { manga: vec![m], ..Default::default() }, None, &State::default());
        let r = &st.regs[&chapter_key(42, "/m/1", "/m/1/c/1")];
        assert_eq!(cmp_of(r.value.as_deref().unwrap()), Some(serde_json::json!([0, 0, 7, 3_000_000, 60_000])));
        assert_eq!(r.stamp.time, 3_000_000 + OFFSET as u64, "the later of the chapter's change and its reading");
    }

    #[test]
    fn library_state_rides_on_favorite_modified_at() {
        let mut m = manga(Some("/m/1"), vec![]);
        m.favorite = Some(true);
        m.favorite_modified_at = Some(2_000); // seconds, as Komikku keeps it
        let st = state(&Backup { manga: vec![m], ..Default::default() }, None, &State::default());
        let r = &st.regs[&manga_key(42, "/m/1")];
        assert_eq!(cmp_of(r.value.as_deref().unwrap()), Some(serde_json::json!([1])));
        assert_eq!(r.stamp.time, 2_000_000 + OFFSET as u64);
    }

    #[test]
    fn existing_category_keeps_inkreels_value() {
        let mut held = State::default();
        let ours = category_value(4, 0, false);
        held.regs.insert(category_key("Reading"), Reg { stamp: Stamp { time: 10, dev: 9 }, value: Some(ours.clone()) });
        let file = Backup { categories: vec![category("Reading", 1), category("Later", 2)], ..Default::default() };
        let st = state(&file, None, &held);
        assert!(!st.regs.contains_key(&category_key("Reading")), "Komikku's order isn't our sort: nothing to take");
        assert_eq!(st.regs[&category_key("Later")].value.as_deref(), Some(&category_value(2, 0, false)[..]));
    }

    /// Komikku's merge never drops a category, so one missing from the phone's file is a copy
    /// it uploaded unmerged (after a server's 304), not a deletion.
    #[test]
    fn category_gone_from_the_phones_file_is_not_a_removal() {
        let base = Backup { categories: vec![category("Later", 1)], ..Default::default() };
        let st = state(&Backup::default(), Some(&base), &State::default());
        assert!(!st.regs.contains_key(&category_key("Later")));
    }

    /// A manga behind the last file (an unmerged copy: its library time or version went down)
    /// isn't taken out of the categories it lacks.
    #[test]
    fn a_copy_behind_the_last_file_takes_out_of_no_category() {
        let base = one_manga();
        let file = after(&base, |f| {
            f.manga[0].categories = vec![];
            f.manga[0].favorite_modified_at = Some(1_000);
            f.manga[0].version = 1;
        });
        let st = state(&file, Some(&base), &noted(&base));
        assert!(!st.regs.contains_key(&member_key(42, "/m/1", "Reading")), "{:?}", st.regs.keys().collect::<Vec<_>>());
    }

    #[test]
    fn membership_and_its_removal() {
        let mut m = manga(Some("/m/1"), vec![]);
        m.favorite = Some(true);
        m.favorite_modified_at = Some(2_000);
        m.categories = vec![1];
        let file = Backup { manga: vec![m.clone()], categories: vec![category("Reading", 1), category("Later", 2)], ..Default::default() };
        let st = state(&file, None, &State::default());
        let r = &st.regs[&member_key(42, "/m/1", "Reading")];
        assert_eq!((r.value.is_some(), r.stamp.time), (true, 2_000_000 + OFFSET as u64));
        // The phone takes it out of Reading and puts it in Later.
        let mut moved = m;
        moved.categories = vec![2];
        moved.favorite_modified_at = Some(2_500);
        let next = Backup { manga: vec![moved], categories: file.categories.clone(), ..Default::default() };
        let st = state(&next, Some(&file), &State::default());
        let gone = &st.regs[&member_key(42, "/m/1", "Reading")];
        assert_eq!((gone.value.is_none(), gone.stamp.time), (true, 2_500_000 + OFFSET as u64));
        assert!(st.regs[&member_key(42, "/m/1", "Later")].value.is_some());
    }

    #[test]
    fn manga_without_url_is_skipped() {
        let file = Backup { manga: vec![manga(None, vec![chapter("/c", 3, 10)])], ..Default::default() };
        assert!(state(&file, None, &State::default()).regs.is_empty());
    }

    #[test]
    fn zero_phone_time_is_old_news() {
        let file = Backup { manga: vec![manga(Some("/m/1"), vec![chapter("/m/1/c/1", 7, 0)])], ..Default::default() };
        let st = state(&file, None, &State::default());
        assert_eq!(st.regs[&chapter_key(42, "/m/1", "/m/1/c/1")].stamp.time, 1);
    }

    /// A base: the phone's last file. `f` changes a copy of it into the new one.
    fn after(base: &Backup, f: impl FnOnce(&mut Backup)) -> Backup {
        let mut file = base.clone();
        f(&mut file);
        file
    }

    fn one_manga() -> Backup {
        let mut m = manga(Some("/m/1"), vec![BackupChapter { version: 3, ..chapter("/m/1/c/1", 5, 1000) }]);
        m.favorite = Some(true);
        m.favorite_modified_at = Some(2_000);
        m.categories = vec![1];
        m.history = vec![tachibk::BackupHistory { url: Some("/m/1/c/1".into()), last_read: Some(1_000_000), read_duration: 10 }];
        Backup { manga: vec![m], categories: vec![category("Reading", 1)], ..Default::default() }
    }

    /// Everything in `base`, as this Profile already noted it (from an earlier sync).
    fn noted(base: &Backup) -> State {
        let mut held = state(base, None, &State::default());
        for r in held.regs.values_mut() {
            r.value = Some(b"something else".to_vec());
        }
        held
    }

    /// Komikku keeps a bookmark either side has, and its restore stamps the chapter with the
    /// phone's time without raising its version: that isn't a change made on the phone.
    #[test]
    fn chapter_the_phone_did_not_change_is_not_news() {
        let base = one_manga();
        let file = after(&base, |f| {
            f.manga[0].chapters[0].bookmark = true;
            f.manga[0].chapters[0].last_modified_at = 8_000_000;
        });
        let st = state(&file, Some(&base), &noted(&base));
        assert!(!st.regs.contains_key(&chapter_key(42, "/m/1", "/m/1/c/1")));
    }

    #[test]
    fn chapter_the_phone_changed_is_news() {
        let base = one_manga();
        let file = after(&base, |f| {
            f.manga[0].chapters[0].last_page_read = 9;
            f.manga[0].chapters[0].version = 4;
        });
        let st = state(&file, Some(&base), &noted(&base));
        assert_eq!(cmp_of(st.regs[&chapter_key(42, "/m/1", "/m/1/c/1")].value.as_deref().unwrap()).unwrap()[2], 9);
    }

    #[test]
    fn reading_on_the_phone_is_news() {
        let base = one_manga();
        let file = after(&base, |f| f.manga[0].history[0].last_read = Some(3_000_000));
        let st = state(&file, Some(&base), &noted(&base));
        assert!(st.regs.contains_key(&chapter_key(42, "/m/1", "/m/1/c/1")));
    }

    #[test]
    fn library_state_unchanged_since_the_last_file_is_not_news() {
        let base = one_manga();
        let st = state(&base.clone(), Some(&base), &noted(&base));
        assert!(st.regs.is_empty(), "nothing the phone did: {:?}", st.regs.keys().collect::<Vec<_>>());
    }

    #[test]
    fn library_removal_on_the_phone_is_news() {
        let base = one_manga();
        let file = after(&base, |f| {
            f.manga[0].favorite = Some(false);
            f.manga[0].favorite_modified_at = Some(2_100);
        });
        let st = state(&file, Some(&base), &noted(&base));
        let r = &st.regs[&manga_key(42, "/m/1")];
        assert_eq!((cmp_of(r.value.as_deref().unwrap()), r.stamp.time), (Some(serde_json::json!([0])), 2_100_000 + OFFSET as u64));
    }

    /// Komikku keeps Library times in seconds: taken out in the same second it was added (which
    /// this Profile noted from the phone) is still news, and wins.
    #[test]
    fn library_removal_in_the_same_second_is_news() {
        let base = one_manga();
        let held = state(&base, None, &State::default());
        let file = after(&base, |f| {
            f.manga[0].favorite = Some(false);
            f.manga[0].version += 1;
        });
        let st = state(&file, Some(&base), &held);
        let r = &st.regs[&manga_key(42, "/m/1")];
        assert_eq!(cmp_of(r.value.as_deref().unwrap()), Some(serde_json::json!([0])));
        assert!(r.stamp > held.regs[&manga_key(42, "/m/1")].stamp, "after what the phone had seen");
    }

    #[test]
    fn what_this_profile_has_is_not_news() {
        let file = one_manga();
        let held = state(&file, None, &State::default());
        assert!(state(&file, None, &held).regs.is_empty());
    }

    /// A phone clock running ahead can't stamp the future (it would drag the shared clock along).
    #[test]
    fn phone_time_ahead_of_now_is_now() {
        let file = Backup { manga: vec![manga(Some("/m/1"), vec![chapter("/m/1/c/1", 7, 99_999_999_999)])], ..Default::default() };
        let st = state(&file, None, &State::default());
        assert_eq!(st.regs[&chapter_key(42, "/m/1", "/m/1/c/1")].stamp.time, NOW);
    }
}

#[cfg(test)]
mod file_edits_tests {
    use super::*;
    use crate::sync::store::{MangaRide, category_key, category_value, chapter_key, chapter_value, manga_key, manga_value, member_key, member_value};
    use crate::sync::{Reg, State};
    use tachibk::raw::{ChapterPatch, MangaPatch};
    use tachibk::{Backup, BackupCategory, BackupChapter, BackupHistory, BackupManga};

    const OFFSET: i64 = 5;

    fn put(st: &mut State, key: String, time: u64, value: Option<Vec<u8>>) {
        st.regs.insert(key, Reg { stamp: Stamp { time, dev: 7 }, value });
    }

    fn ride(title: &str) -> MangaRide {
        MangaRide { title: title.into(), genre: r#"["Action"]"#.into(), ..Default::default() }
    }

    fn place(page: i64, last: i64, dur: i64) -> Vec<u8> {
        chapter_value([0, 0, page, last, dur], "Ch", None, 1.0, 0, 0)
    }

    /// A phone with one favorite manga of one chapter (page 3, version 2) in "Reading" (order 3).
    fn phone() -> Backup {
        Backup {
            manga: vec![BackupManga {
                source: Some(42),
                url: Some("/m/1".into()),
                title: "M".into(),
                favorite: Some(true),
                favorite_modified_at: Some(1_000),
                categories: vec![3],
                version: 4,
                chapters: vec![BackupChapter { url: Some("/m/1/c/1".into()), name: Some("Ch".into()), last_page_read: 3, version: 2, last_modified_at: 1000, chapter_number: 1.0, ..Default::default() }],
                ..Default::default()
            }],
            categories: vec![BackupCategory { name: Some("Reading".into()), order: 3, ..Default::default() }],
            ..Default::default()
        }
    }

    /// What the phone says, as registers: each test changes it to what this Profile has.
    fn same_as(file: &Backup) -> State {
        phone_state(file, None, &State::default(), OFFSET, u64::MAX)
    }

    #[test]
    fn nothing_differs_nothing_edited() {
        let mut file = phone();
        file.manga[0].history = vec![BackupHistory { url: Some("/m/1/c/1".into()), last_read: Some(900_000), read_duration: 60 }];
        assert!(file_edits(&file, &same_as(&file), OFFSET).is_empty());
    }

    #[test]
    fn newer_place_here_is_written_one_version_up() {
        let file = phone();
        let mut merged = same_as(&file);
        put(&mut merged, chapter_key(42, "/m/1", "/m/1/c/1"), 2_000_005, Some(place(9, 0, 0)));
        let e = file_edits(&file, &merged, OFFSET);
        assert_eq!(e.chapters, vec![ChapterPatch { manga: 0, chapter: 0, read: false, bookmark: false, last_page_read: 9, last_modified_at: 2000, version: 3 }]);
        assert!(e.manga.is_empty() && e.add_chapters.is_empty() && e.add_manga.is_empty() && e.add_categories.is_empty());
    }

    #[test]
    fn history_here_replaces_the_mangas_one_version_up() {
        let file = phone();
        let mut merged = same_as(&file);
        put(&mut merged, chapter_key(42, "/m/1", "/m/1/c/1"), 2_000_005, Some(place(3, 1_999_000, 60_000)));
        let e = file_edits(&file, &merged, OFFSET);
        assert!(e.chapters.is_empty(), "the place is the same");
        let p = &e.manga[0];
        assert_eq!((p.version, p.favorite), (Some(5), None), "history comes with the manga that wins");
        assert_eq!(p.history, Some(vec![BackupHistory { url: Some("/m/1/c/1".into()), last_read: Some(1_999_000), read_duration: 60_000 }]));
    }

    #[test]
    fn library_removal_here_is_written_with_its_time() {
        let file = phone();
        let mut merged = same_as(&file);
        put(&mut merged, manga_key(42, "/m/1"), 3_000_005, Some(manga_value(false, &ride("M"))));
        put(&mut merged, member_key(42, "/m/1", "Reading"), 3_000_005, None);
        let e = file_edits(&file, &merged, OFFSET);
        assert_eq!(
            e.manga,
            vec![MangaPatch { manga: 0, favorite: Some(false), favorite_modified_at: Some(3_000), ..Default::default() }]
        );
    }

    /// Inkreel's change won at the same moment (by device id): Komikku must still take it.
    #[test]
    fn library_change_here_beats_the_phones_time() {
        let file = phone();
        let mut merged = same_as(&file);
        put(&mut merged, manga_key(42, "/m/1"), 1_000_000 + OFFSET as u64, Some(manga_value(false, &ride("M"))));
        assert_eq!(file_edits(&file, &merged, OFFSET).manga[0].favorite_modified_at, Some(1_001), "seconds, one past the phone's");
    }

    #[test]
    fn manga_only_here_is_added_to_the_file() {
        let file = Backup { categories: vec![BackupCategory { name: Some("Reading".into()), order: 3, ..Default::default() }], ..Default::default() };
        let mut merged = State::default();
        let mut r = ride("Here");
        r.date_added = 1_500_000;
        put(&mut merged, manga_key(7, "/here"), 2_000_005, Some(manga_value(true, &r)));
        put(&mut merged, chapter_key(7, "/here", "/here/1"), 2_100_005, Some(place(4, 2_100_000, 60_000)));
        put(&mut merged, category_key("Reading"), 10, Some(category_value(0, 0, false)));
        put(&mut merged, member_key(7, "/here", "Reading"), 2_000_005, Some(member_value()));
        put(&mut merged, manga_key(7, "/gone"), 2_000_005, Some(manga_value(false, &ride("Gone"))));
        let e = file_edits(&file, &merged, OFFSET);
        assert_eq!(e.add_manga.len(), 1, "only Library manga are added");
        let m = &e.add_manga[0];
        assert_eq!(
            (m.source, m.url.as_deref(), m.title.as_str(), m.favorite, m.favorite_modified_at, m.date_added),
            (Some(7), Some("/here"), "Here", Some(true), Some(2_000), 1_500_000)
        );
        assert_eq!((m.genre.clone(), m.categories.clone()), (vec!["Action".to_string()], vec![3]));
        let c = &m.chapters[..];
        assert_eq!(c.len(), 1);
        assert_eq!((c[0].url.as_deref(), c[0].name.as_deref(), c[0].last_page_read, c[0].version, c[0].chapter_number), (Some("/here/1"), Some("Ch"), 4, 1, 1.0));
        assert_eq!(m.history, [BackupHistory { url: Some("/here/1".into()), last_read: Some(2_100_000), read_duration: 60_000 }]);
        assert!(e.add_categories.is_empty(), "the phone has Reading");
    }

    #[test]
    fn chapter_only_here_is_added_to_its_manga() {
        let file = phone();
        let mut merged = same_as(&file);
        put(&mut merged, chapter_key(42, "/m/1", "/m/1/c/2"), 2_000_005, Some(chapter_value([1, 0, 0, 0, 0], "Two", Some("Team"), 2.0, 77, 1)));
        let e = file_edits(&file, &merged, OFFSET);
        let (mi, c) = &e.add_chapters[0];
        assert_eq!(
            (*mi, c.url.as_deref(), c.name.as_deref(), c.scanlator.as_deref(), c.read, c.chapter_number, c.date_upload, c.source_order, c.version),
            (0, Some("/m/1/c/2"), Some("Two"), Some("Team"), true, 2.0, 77, 1, 1)
        );
        assert_eq!(e.add_chapters.len(), 1);
        assert!(e.chapters.is_empty() && e.manga.is_empty());
    }

    #[test]
    fn category_only_here_is_added_after_the_others() {
        let file = phone();
        let mut merged = same_as(&file);
        put(&mut merged, category_key("Later"), 10, Some(category_value(1, 0, true)));
        put(&mut merged, member_key(42, "/m/1", "Later"), 2_000_005, Some(member_value()));
        let e = file_edits(&file, &merged, OFFSET);
        assert_eq!(e.add_categories, vec![BackupCategory { name: Some("Later".into()), order: 4, hidden: true, ..Default::default() }]);
        assert_eq!((e.manga[0].categories.clone(), e.manga[0].favorite), (Some(vec![3, 4]), Some(true)));
    }

    #[test]
    fn a_mangas_last_category_taken_away_isnt_sent() {
        let file = phone();
        let mut merged = same_as(&file);
        put(&mut merged, member_key(42, "/m/1", "Reading"), 2_000_005, None);
        assert!(file_edits(&file, &merged, OFFSET).is_empty());
    }

    #[test]
    fn a_bookmark_taken_off_isnt_sent() {
        let mut file = phone();
        file.manga[0].chapters[0].bookmark = true;
        let mut merged = same_as(&file);
        put(&mut merged, chapter_key(42, "/m/1", "/m/1/c/1"), 2_000_005, Some(place(3, 0, 0)));
        assert!(file_edits(&file, &merged, OFFSET).is_empty());
        put(&mut merged, chapter_key(42, "/m/1", "/m/1/c/1"), 2_000_005, Some(place(5, 0, 0)));
        assert!(file_edits(&file, &merged, OFFSET).chapters[0].bookmark, "kept with a new place");
    }

    #[test]
    fn a_reading_time_is_never_made_earlier() {
        let mut file = phone();
        file.manga[0].history = vec![BackupHistory { url: Some("/m/1/c/1".into()), last_read: Some(900_000), read_duration: 60 }];
        let mut merged = same_as(&file);
        put(&mut merged, chapter_key(42, "/m/1", "/m/1/c/1"), 2_000_005, Some(place(3, 0, 60)));
        assert!(file_edits(&file, &merged, OFFSET).is_empty(), "removed from History here");
    }

    #[test]
    fn a_chapter_the_phone_dropped_isnt_added_back() {
        let file = phone();
        let mut merged = same_as(&file);
        let key = chapter_key(42, "/m/1", "/m/1/c/2");
        merged.regs.insert(key.clone(), Reg { stamp: Stamp { time: 2_000_005, dev: KOMIKKU_DEV }, value: Some(chapter_value([1, 0, 0, 7, 9], "Two", None, 2.0, 0, 1)) });
        assert!(file_edits(&file, &merged, OFFSET).is_empty(), "not its history either");
        put(&mut merged, key, 2_000_005, Some(chapter_value([0, 0, 0, 0, 0], "Two", None, 2.0, 0, 1)));
        assert!(file_edits(&file, &merged, OFFSET).is_empty(), "nothing done to it here");
    }

    /// Komikku's sync never removes a category: a removal here isn't sent.
    #[test]
    fn category_removed_here_stays_on_the_phone() {
        let file = phone();
        let mut merged = same_as(&file);
        put(&mut merged, category_key("Reading"), 2_000_005, None);
        assert!(file_edits(&file, &merged, OFFSET).is_empty());
    }
}

#[cfg(test)]
mod bridge_tests {
    use super::*;
    use crate::library::{MangaDetails, SourceChapter};
    use crate::sync::SyncKey;
    use crate::sync::komikku_phone::StandInPhone;
    use crate::{DataDir, ProfileStore, Profiles};
    use prost::Message;
    use tachibk::{Backup, BackupChapter, BackupManga};

    fn wall() -> u64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64
    }

    fn profile() -> (tempfile::TempDir, ProfileStore) {
        let dir = tempfile::tempdir().unwrap();
        let profiles = Profiles::open(DataDir::new(dir.path())).unwrap();
        let p = profiles.create("Reader", None).unwrap();
        let store = profiles.open_store(p.id).unwrap();
        (dir, store)
    }

    /// One Profile and a phone that syncs with it, Inkreel being the server.
    struct Bench {
        _dir: tempfile::TempDir,
        store: ProfileStore,
        phone: StandInPhone,
        /// The phone's last upload, kept by the server.
        base: Option<Vec<u8>>,
        /// How far the phone's clock is from this computer's (ms).
        skew: i64,
    }

    fn bench() -> Bench {
        let (dir, store) = profile();
        let mut b = Bench { _dir: dir, store, phone: StandInPhone::default(), base: None, skew: 0 };
        b.tick();
        b
    }

    impl Bench {
        /// Time passes; the phone's clock reads it.
        fn tick(&mut self) {
            std::thread::sleep(std::time::Duration::from_millis(3));
            self.phone.now_ms = wall() as i64 + self.skew;
        }

        /// One Komikku sync: it downloads what the server serves now, merges, uploads. What
        /// was taken and told at the download and at the upload.
        fn round(&mut self) -> BridgeReport {
            self.tick();
            let (got, served) = match &self.base {
                Some(b) => bridge(&self.store, b, Some(b), wall()).unwrap(),
                None => bridge(&self.store, &[], None, wall()).unwrap(),
            };
            let served = (!served.is_empty()).then(|| Backup::decode_bytes(&served).unwrap());
            let up = self.phone.sync(served.as_ref()).encode_to_vec();
            let (put, _) = bridge(&self.store, &up, self.base.as_deref(), wall()).unwrap();
            self.base = Some(up);
            self.tick();
            BridgeReport { taken: got.taken + put.taken, told: got.told + put.told }
        }

        /// Rounds until a sync brings nothing either way (at most `n`).
        fn settle(&mut self, n: usize) {
            for _ in 0..n {
                if self.round() == BridgeReport::default() {
                    return;
                }
            }
            panic!("still syncing after {n} rounds");
        }
    }

    fn phone_manga(n: i64, chapters: i64) -> BackupManga {
        BackupManga {
            source: Some(42),
            url: Some(format!("/manga/{n}")),
            title: format!("Manga {n}"),
            version: 1,
            chapters: (0..chapters)
                .map(|c| BackupChapter {
                    url: Some(format!("/manga/{n}/ch/{c}")),
                    name: Some(format!("Chapter {c}")),
                    chapter_number: c as f32 + 0.5,
                    source_order: c,
                    version: 1,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    fn add_here(store: &ProfileStore, n: i64, chapters: i64) -> i64 {
        let id = store.upsert_manga(&MangaDetails { source: 42, url: format!("/manga/{n}"), title: format!("Manga {n}"), ..Default::default() }).unwrap();
        let list: Vec<SourceChapter> = (0..chapters)
            .map(|c| SourceChapter { url: format!("/manga/{n}/ch/{c}"), name: format!("Chapter {c}"), chapter_number: c as f64 + 0.5, source_order: c, ..Default::default() })
            .collect();
        store.sync_chapters(id, &list).unwrap();
        store.set_favorite(id, true).unwrap();
        id
    }

    fn chapter_here(store: &ProfileStore, n: i64, c: i64) -> crate::library::ChapterInfo {
        let m = store.find_manga(42, &format!("/manga/{n}")).unwrap().expect("the manga here");
        store.chapters(m).unwrap().into_iter().find(|ch| ch.url == format!("/manga/{n}/ch/{c}")).expect("the chapter here")
    }

    fn in_library_here(store: &ProfileStore, n: i64) -> bool {
        store.library().unwrap().iter().any(|e| e.url == format!("/manga/{n}") && e.favorite)
    }

    fn categories_here(store: &ProfileStore, n: i64) -> Vec<String> {
        let mut st = store
            .db
            .prepare("SELECT c.name FROM manga_category mc JOIN manga m ON m.id = mc.manga_id JOIN category c ON c.id = mc.category_id WHERE m.url = ?1 ORDER BY 1")
            .unwrap();
        st.query_map([format!("/manga/{n}")], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
    }

    /// Until Sync carries merged manga, the phone's are left alone: nothing of theirs is made,
    /// changed or removed here, and nothing of theirs is taken off the phone.
    #[test]
    fn the_phones_merged_manga_are_left_as_they_are() {
        let mut b = bench();
        // Here: manga 1 merged with manga 2.
        let (m1, m2) = (add_here(&b.store, 1, 2), add_here(&b.store, 2, 2));
        let merged = b.store.merge_manga(m1, m2).unwrap().id();
        // On the phone: its own merged manga at the same address, out of its Library, and
        // another one in its Library, in a category, with an edited title.
        b.phone.add(phone_manga(1, 2));
        let gone = BackupManga { source: Some(6969), url: Some("/manga/1".into()), title: "Phone's old merge".into(), favorite: Some(false), version: 3, ..Default::default() };
        b.phone.add(gone);
        b.phone.db.manga.last_mut().unwrap().favorite = Some(false);
        b.phone.add(BackupManga { source: Some(6969), url: Some("/manga/9".into()), title: "Phone's merge".into(), version: 1, ..Default::default() });
        b.phone.set_categories(6969, "/manga/9", &["Reading"]);
        b.settle(5);
        // The merge made here is as it was.
        let e = b.store.manga(merged).unwrap().unwrap();
        assert!(e.favorite, "the phone's entry at the same address took it out of the Library");
        assert_eq!(e.title, "Manga 1");
        assert_eq!(b.store.duplicates(merged).unwrap(), crate::Duplicates::ByPriority);
        assert!(b.store.find_manga(6969, "/manga/9").unwrap().is_none(), "the phone's merged manga isn't half-made here");
        // Later the phone adds a category: the first one must not be taken off it.
        b.phone.set_categories(6969, "/manga/9", &["Reading", "Later"]);
        b.settle(5);
        assert_eq!(b.phone.categories_of(6969, "/manga/9"), ["Later", "Reading"]);
        assert!(b.phone.is_favorite(6969, "/manga/9"));
    }

    /// The phone has manga 1 (3 chapters), and both sides have synced.
    fn paired() -> Bench {
        let mut b = bench();
        b.phone.add(phone_manga(1, 3));
        b.settle(4);
        assert!(in_library_here(&b.store, 1));
        b
    }

    #[test]
    fn first_contact_with_a_full_phone_and_an_empty_profile() {
        let mut b = bench();
        b.phone.add(phone_manga(1, 3));
        b.phone.set_categories(42, "/manga/1", &["Reading"]);
        b.tick();
        b.phone.read(42, "/manga/1", "/manga/1/ch/0", 3, false);
        let r = b.round();
        assert!(r.taken > 0, "{r:?}");
        assert!(in_library_here(&b.store, 1));
        assert_eq!(chapter_here(&b.store, 1, 0).last_page_read, 3);
        assert_eq!(categories_here(&b.store, 1), ["Reading"]);
        b.settle(3);
    }

    #[test]
    fn first_contact_with_an_empty_phone() {
        let mut b = bench();
        let m = add_here(&b.store, 1, 3);
        let ch = chapter_here(&b.store, 1, 2);
        b.store.record_progress(ch.id, 4, false, 60_000).unwrap();
        let cat = b.store.create_category("Reading").unwrap();
        b.store.set_manga_categories(m, &[cat]).unwrap();
        let r = b.round();
        assert!(r.told > 0, "{r:?}");
        assert!(b.phone.is_favorite(42, "/manga/1"));
        assert_eq!(b.phone.chapter(42, "/manga/1", "/manga/1/ch/2").unwrap().last_page_read, 4);
        assert_eq!(b.phone.categories_of(42, "/manga/1"), ["Reading"]);
        b.settle(3);
    }

    #[test]
    fn a_quiet_phone_takes_and_tells_nothing() {
        let mut b = paired();
        assert_eq!(b.round(), BridgeReport::default());
        assert_eq!(b.round(), BridgeReport::default());
    }

    #[test]
    fn phone_reads_computer_follows() {
        let mut b = paired();
        b.phone.read(42, "/manga/1", "/manga/1/ch/1", 7, false);
        let r = b.round();
        assert_eq!(r.taken, 1, "{r:?}");
        assert_eq!(chapter_here(&b.store, 1, 1).last_page_read, 7);
        b.phone.read(42, "/manga/1", "/manga/1/ch/1", 20, true);
        b.round();
        let ch = chapter_here(&b.store, 1, 1);
        assert_eq!((ch.last_page_read, ch.read), (20, true));
        b.settle(3);
        assert_eq!(chapter_here(&b.store, 1, 1).last_page_read, 20);
    }

    #[test]
    fn computer_reads_phone_follows() {
        let mut b = paired();
        let ch = chapter_here(&b.store, 1, 2);
        b.store.record_progress(ch.id, 9, false, 5_000).unwrap();
        let r = b.round();
        assert!(r.told > 0, "{r:?}");
        assert_eq!(b.phone.chapter(42, "/manga/1", "/manga/1/ch/2").unwrap().last_page_read, 9);
        b.settle(3);
        assert_eq!(chapter_here(&b.store, 1, 2).last_page_read, 9);
    }

    #[test]
    fn manga_added_on_the_phone_appears_here() {
        let mut b = paired();
        b.phone.add(phone_manga(2, 2));
        b.round();
        assert!(in_library_here(&b.store, 2));
        assert_eq!(chapter_here(&b.store, 2, 1).name, "Chapter 1");
        b.settle(3);
    }

    /// The manga and the chapters read here: the phone gets the rest from the Source.
    #[test]
    fn manga_added_here_appears_on_the_phone() {
        let mut b = paired();
        add_here(&b.store, 5, 2);
        let ch = chapter_here(&b.store, 5, 1);
        b.store.record_progress(ch.id, 3, false, 1_000).unwrap();
        b.round();
        assert!(b.phone.is_favorite(42, "/manga/5"));
        assert_eq!(b.phone.chapter(42, "/manga/5", "/manga/5/ch/1").unwrap().last_page_read, 3);
        b.settle(3);
        assert!(in_library_here(&b.store, 5));
    }

    #[test]
    fn library_removal_travels_both_ways() {
        let mut b = paired();
        b.phone.add(phone_manga(2, 1));
        b.settle(3);
        b.phone.set_favorite(42, "/manga/1", false);
        b.round();
        assert!(!in_library_here(&b.store, 1), "taken out on the phone");
        let two = b.store.find_manga(42, "/manga/2").unwrap().unwrap();
        b.store.set_favorite(two, false).unwrap();
        b.round();
        assert!(!b.phone.is_favorite(42, "/manga/2"), "taken out here");
        b.settle(3);
        assert!(!in_library_here(&b.store, 1) && !in_library_here(&b.store, 2));
        assert!(!b.phone.is_favorite(42, "/manga/1") && !b.phone.is_favorite(42, "/manga/2"));
    }

    #[test]
    fn category_membership_travels_both_ways() {
        let mut b = paired();
        b.phone.set_categories(42, "/manga/1", &["Reading"]);
        b.round();
        assert_eq!(categories_here(&b.store, 1), ["Reading"]);
        let later = b.store.create_category("Later").unwrap();
        let m = b.store.find_manga(42, "/manga/1").unwrap().unwrap();
        b.store.set_manga_categories(m, &[later]).unwrap();
        b.round();
        assert_eq!(b.phone.categories_of(42, "/manga/1"), ["Later"]);
        b.settle(3);
        assert_eq!(categories_here(&b.store, 1), ["Later"]);
    }

    /// Review focus 1: the phone's clock 2 h ahead. A change made here after this Profile has
    /// seen the phone's must still reach the phone, and stay.
    #[test]
    fn computer_change_after_seeing_the_phones_wins_whatever_the_phone_clock() {
        let mut b = bench();
        b.skew = 2 * 3600 * 1000;
        b.tick();
        b.phone.add(phone_manga(1, 3));
        b.settle(4);
        b.phone.read(42, "/manga/1", "/manga/1/ch/1", 5, false);
        b.round();
        assert_eq!(chapter_here(&b.store, 1, 1).last_page_read, 5);
        let ch = chapter_here(&b.store, 1, 1);
        b.store.record_progress(ch.id, 8, false, 1_000).unwrap();
        b.round();
        assert_eq!(b.phone.chapter(42, "/manga/1", "/manga/1/ch/1").unwrap().last_page_read, 8);
        let m = b.store.find_manga(42, "/manga/1").unwrap().unwrap();
        b.store.set_favorite(m, false).unwrap();
        b.round();
        assert!(!b.phone.is_favorite(42, "/manga/1"), "a Library change too, whatever the phone's time");
        b.settle(3);
        assert_eq!(chapter_here(&b.store, 1, 1).last_page_read, 8);
        assert!(!in_library_here(&b.store, 1));
    }

    fn last_read_here(store: &ProfileStore, n: i64, c: i64) -> i64 {
        store
            .db
            .query_row(
                "SELECT COALESCE(MAX(h.last_read), 0) FROM history h JOIN manga m ON m.id = h.manga_id WHERE m.url = ?1 AND h.chapter_url = ?2",
                [format!("/manga/{n}"), format!("/manga/{n}/ch/{c}")],
                |r| r.get(0),
            )
            .unwrap()
    }

    /// Komikku keeps a bookmark either side has: one removed here stays on the phone, but the
    /// phone's copy isn't a change made there, so it stays removed here, and the two settle.
    #[test]
    fn bookmark_removed_here_stays_removed_here() {
        let mut b = paired();
        b.phone.bookmark(42, "/manga/1", "/manga/1/ch/0", true);
        b.settle(4);
        let ch = chapter_here(&b.store, 1, 0);
        assert!(ch.bookmark);
        b.store.set_bookmark(ch.id, false).unwrap();
        b.settle(6);
        assert!(!chapter_here(&b.store, 1, 0).bookmark);
        // Reading that chapter on the phone doesn't put the bookmark back.
        b.phone.read(42, "/manga/1", "/manga/1/ch/0", 5, false);
        b.settle(6);
        let ch = chapter_here(&b.store, 1, 0);
        assert_eq!((ch.bookmark, ch.last_page_read), (false, 5));
        // Taking it off and putting it back on the phone does.
        b.phone.bookmark(42, "/manga/1", "/manga/1/ch/0", false);
        b.settle(6);
        b.phone.bookmark(42, "/manga/1", "/manga/1/ch/0", true);
        b.settle(6);
        assert!(chapter_here(&b.store, 1, 0).bookmark);
    }

    /// Komikku ignores an empty category list: a manga taken out of its only category here
    /// stays out here (the phone keeps it in), and the two settle.
    #[test]
    fn only_category_removed_here_stays_removed_here() {
        let mut b = paired();
        b.phone.set_categories(42, "/manga/1", &["Reading"]);
        b.settle(4);
        assert_eq!(categories_here(&b.store, 1), ["Reading"]);
        let m = b.store.find_manga(42, "/manga/1").unwrap().unwrap();
        b.store.set_manga_categories(m, &[]).unwrap();
        b.settle(6);
        assert!(categories_here(&b.store, 1).is_empty());
        b.phone.read(42, "/manga/1", "/manga/1/ch/0", 2, false);
        b.settle(6);
        assert!(categories_here(&b.store, 1).is_empty(), "reading on the phone isn't putting it back");
        // Moving it on the phone is a change made there.
        b.phone.set_categories(42, "/manga/1", &["Later"]);
        b.settle(6);
        assert_eq!(categories_here(&b.store, 1), ["Later"]);
    }

    #[test]
    fn category_deleted_here_settles() {
        let mut b = paired();
        b.phone.set_categories(42, "/manga/1", &["Reading"]);
        b.settle(4);
        let id = b.store.categories().unwrap().into_iter().find(|c| c.name == "Reading").unwrap().id;
        b.store.delete_category(id).unwrap();
        b.settle(6);
        assert!(categories_here(&b.store, 1).is_empty());
        assert!(!b.store.categories().unwrap().iter().any(|c| c.name == "Reading"));
    }

    /// Komikku keeps the later of two reading times: one removed from History here stays on
    /// the phone, and stays removed here until the chapter is read again.
    #[test]
    fn removed_from_history_here_stays_removed_here() {
        let mut b = paired();
        b.phone.read(42, "/manga/1", "/manga/1/ch/1", 4, false);
        b.settle(4);
        assert!(last_read_here(&b.store, 1, 1) > 0);
        let m = b.store.find_manga(42, "/manga/1").unwrap().unwrap();
        b.store.remove_from_history(m).unwrap();
        b.settle(6);
        assert_eq!(last_read_here(&b.store, 1, 1), 0);
        b.phone.bookmark(42, "/manga/1", "/manga/1/ch/1", true);
        b.settle(6);
        assert!(chapter_here(&b.store, 1, 1).bookmark);
        assert_eq!(last_read_here(&b.store, 1, 1), 0, "a bookmark isn't a reading");
        b.phone.read(42, "/manga/1", "/manga/1/ch/1", 6, false);
        b.settle(6);
        assert!(last_read_here(&b.store, 1, 1) > 0, "reading it again is");
    }

    /// Komikku's merge brings back a chapter the phone deleted from the server's copy (with any
    /// server), but its upload after a 304 is its own copy: a chapter missing there that came
    /// from the phone isn't put back by Inkreel.
    #[test]
    fn chapter_missing_from_the_phones_upload_isnt_put_back() {
        let b = paired();
        let mut up = b.phone.backup();
        up.manga[0].chapters.retain(|c| c.url.as_deref() != Some("/manga/1/ch/2"));
        let (r, out) = bridge(&b.store, &up.encode_to_vec(), b.base.as_deref(), wall()).unwrap();
        assert_eq!(r.told, 0, "{r:?}");
        let out = Backup::decode_bytes(&out).unwrap();
        assert!(!out.manga[0].chapters.iter().any(|c| c.url.as_deref() == Some("/manga/1/ch/2")));
    }

    /// A change made here while the two were apart, noted when it was made: the phone's later
    /// reading of the same chapter wins over it (the app notes changes early for this).
    #[test]
    fn a_change_noted_here_early_loses_to_a_later_reading_on_the_phone() {
        let mut b = paired();
        b.phone.read(42, "/manga/1", "/manga/1/ch/0", 4, false);
        b.settle(4);
        let ch = chapter_here(&b.store, 1, 0);
        b.store.set_chapters_read(&[ch.id], true).unwrap();
        b.store.sync_capture(wall()).unwrap();
        b.tick();
        b.phone.read(42, "/manga/1", "/manga/1/ch/0", 8, false);
        b.settle(6);
        assert_eq!(chapter_here(&b.store, 1, 0).last_page_read, 8);
    }

    #[test]
    fn unknown_fields_survive_rounds() {
        let mut b = paired();
        let mut unknown = vec![];
        prost::encoding::encode_key(7000, prost::encoding::WireType::LengthDelimited, &mut unknown);
        prost::encoding::encode_varint(5, &mut unknown);
        unknown.extend_from_slice(b"kmk\xff\x00");
        for i in 0..3 {
            let ch = chapter_here(&b.store, 1, i);
            b.store.record_progress(ch.id, 10 + i, false, 1_000).unwrap();
            let mut up = b.phone.backup().encode_to_vec();
            up.extend_from_slice(&unknown);
            let (r, out) = bridge(&b.store, &up, b.base.as_deref(), wall()).unwrap();
            assert!(r.told > 0, "something to tell: {r:?}");
            let kept: Vec<&[u8]> = tachibk::raw::fields(&out).unwrap().into_iter().filter(|f| f.number == 7000).map(|f| f.whole).collect();
            assert_eq!(kept, [&unknown[..]]);
            b.base = Some(up);
            b.tick();
        }
    }

    #[test]
    fn taken_from_the_phone_goes_on_through_the_folder() {
        let mut b = paired();
        let (_d2, other) = profile();
        let (folder, key) = (tempfile::tempdir().unwrap(), SyncKey::generate());
        b.store.sync_with_folder(folder.path(), &key).unwrap();
        other.sync_with_folder(folder.path(), &key).unwrap();
        assert!(in_library_here(&other, 1));
        b.phone.read(42, "/manga/1", "/manga/1/ch/2", 6, false);
        b.round();
        b.store.sync_with_folder(folder.path(), &key).unwrap();
        other.sync_with_folder(folder.path(), &key).unwrap();
        assert_eq!(chapter_here(&other, 1, 2).last_page_read, 6);
    }

    #[test]
    fn edit_info_travels_both_ways_and_all_blank_reset_settles() {
        let mut b = paired();
        // Phone edits Manga 1's title and tags.
        let pm = b.phone.db.manga.iter_mut().find(|m| m.url.as_deref() == Some("/manga/1")).unwrap();
        pm.custom_title = Some("Phone Title".into());
        pm.custom_genre = vec!["Sci-Fi".into(), "Mystery".into()];
        pm.custom_status = 2;
        pm.version += 1;
        b.settle(4);
        let id = b.store.find_manga(42, "/manga/1").unwrap().unwrap();
        let edit = b.store.manga_edit(id).unwrap();
        assert_eq!(edit.title.as_deref(), Some("Phone Title"));
        assert_eq!(edit.genre.as_deref(), Some(&["Sci-Fi".to_owned(), "Mystery".to_owned()][..]));
        assert_eq!(edit.status, Some(2));

        // Inkreel edits Manga 1's title to a new one -> travels to the phone.
        b.tick();
        b.store
            .set_manga_edit(
                id,
                &crate::edit::MangaEdit {
                    title: Some("Inkreel Title".into()),
                    author: Some("Inkreel Author".into()),
                    ..Default::default()
                },
            )
            .unwrap();
        let (_, out) = bridge(&b.store, &b.phone.backup().encode_to_vec(), b.base.as_deref(), wall()).unwrap();
        let decoded = Backup::decode_bytes(&out).unwrap();
        let dm = decoded.manga.iter().find(|m| m.url.as_deref() == Some("/manga/1")).unwrap();
        assert_eq!(dm.custom_title.as_deref(), Some("Inkreel Title"));
        assert_eq!(dm.custom_author.as_deref(), Some("Inkreel Author"));
        assert!(dm.custom_genre.is_empty());

        // Choice A: clearing all Edit info in Inkreel isn't sent (Komikku ignores all-blank
        // custom info) and doesn't get undone when the phone uploads its copy again.
        b.tick();
        b.store.set_manga_edit(id, &crate::edit::MangaEdit::default()).unwrap();
        let (r, out) = bridge(&b.store, &b.phone.backup().encode_to_vec(), b.base.as_deref(), wall()).unwrap();
        assert_eq!(r.taken, 0, "phone's unchanged custom edit isn't taken back");
        assert_eq!(r.told, 0, "all-blank reset isn't sent");
        assert!(b.store.manga_edit(id).unwrap().is_empty());
        let decoded = Backup::decode_bytes(&out).unwrap();
        let dm = decoded.manga.iter().find(|m| m.url.as_deref() == Some("/manga/1")).unwrap();
        assert_eq!(dm.custom_title.as_deref(), Some("Phone Title"));
    }

    #[test]
    fn saved_searches_travel_both_ways() {
        let mut b = paired();
        // Phone adds a saved search -> arrives in Inkreel.
        b.phone.db.saved_searches.push(tachibk::BackupSavedSearch {
            source: 42,
            name: "Phone Search".into(),
            query: "mecha".into(),
            filter_list: "[]".into(),
        });
        let (r, _) = bridge(&b.store, &b.phone.backup().encode_to_vec(), b.base.as_deref(), wall()).unwrap();
        assert!(r.taken > 0);
        let list = b.store.saved_searches(42).unwrap();
        assert!(list.iter().any(|s| s.name == "Phone Search" && s.query == "mecha"));

        // Inkreel adds a saved search -> added to field 600 of the phone's file.
        b.store.save_search(42, "Laptop Search", "fantasy", "[]").unwrap();
        let (r, out) = bridge(&b.store, &b.phone.backup().encode_to_vec(), b.base.as_deref(), wall()).unwrap();
        assert!(r.told > 0);
        let decoded = Backup::decode_bytes(&out).unwrap();
        assert!(decoded.saved_searches.iter().any(|s| s.name == "Laptop Search" && s.query == "fantasy"));
    }

    /// Komikku's own sync never merges Feeds (its upload leaves field 610 empty), so they
    /// only show up in a file the phone uploaded unmerged, like its first one. Taken when there.
    #[test]
    fn feeds_in_the_phones_file_are_taken_and_none_are_sent() {
        let mut b = paired();
        let search = tachibk::BackupSavedSearch { source: 42, name: "Phone Search".into(), query: "mecha".into(), filter_list: "[]".into() };
        b.phone.db.feeds = vec![
            tachibk::BackupFeed { source: 42, global: None, saved_search: None },
            // Its saved search isn't in field 600: the feed's own copy is used.
            tachibk::BackupFeed { source: 42, global: Some(true), saved_search: Some(search) },
            tachibk::BackupFeed { source: 7, global: Some(false), saved_search: None },
            tachibk::BackupFeed { source: 8, global: Some(true), saved_search: Some(tachibk::BackupSavedSearch { name: " ".into(), ..Default::default() }) },
        ];
        let mine = b.store.add_feed(99, None, true).unwrap().unwrap();
        let file = b.phone.backup().encode_to_vec();
        let (r, out) = bridge(&b.store, &file, b.base.as_deref(), wall()).unwrap();
        assert!(r.taken > 0);
        let feeds = b.store.all_feeds().unwrap();
        let list: Vec<_> = feeds.iter().map(|f| (f.source, f.saved.as_ref().map(|s| s.query.as_str()), f.global)).collect();
        assert_eq!(list, [(99, None, true), (42, None, true), (42, Some("mecha"), true), (7, None, false)], "the phone's after Inkreel's, in the file's order");
        assert_eq!(Backup::decode_bytes(&out).unwrap().feeds.len(), 4, "Inkreel's own Feed isn't sent: Komikku would drop it at its next upload");

        // (The Feed's saved search was added to the file's field 600, as any saved search is.)
        assert!(r.told == 1 && Backup::decode_bytes(&out).unwrap().saved_searches.iter().any(|s| s.name == "Phone Search"), "{r:?}");
        let file = out;
        // The same file again is no news; Inkreel's own order stays.
        b.store.move_feed(mine, false).unwrap();
        let (r, _) = bridge(&b.store, &file, Some(&file), wall()).unwrap();
        assert_eq!((r.taken, r.told), (0, 0), "{r:?}");
        assert_eq!(b.store.all_feeds().unwrap()[0].source, 42);

        // A Feed removed here stays removed while the phone's file still lists it; a file
        // without Feeds (every merged upload) removes none.
        let gone = b.store.feeds().unwrap().iter().find(|f| f.source == 42 && f.saved.is_none()).unwrap().id;
        b.store.remove_feed(gone).unwrap();
        bridge(&b.store, &file, Some(&file), wall()).unwrap();
        assert_eq!(b.store.all_feeds().unwrap().len(), 3);
        let mut without = Backup::decode_bytes(&file).unwrap();
        without.feeds.clear();
        let (r, _) = bridge(&b.store, &without.encode_to_vec(), Some(&file), wall()).unwrap();
        assert_eq!(r.taken, 0, "{r:?}");
        assert_eq!(b.store.all_feeds().unwrap().len(), 3);
    }

    /// Komikku's merged uploads have no Feeds and its unmerged ones do, so its last file says
    /// nothing about whether a Feed is news.
    #[test]
    fn a_feed_removed_here_stays_removed_when_the_phone_uploads_unmerged_again() {
        let mut b = paired();
        b.phone.db.feeds = vec![tachibk::BackupFeed { source: 42, global: Some(true), saved_search: None }];
        let with = b.phone.backup().encode_to_vec();
        let mut m = Backup::decode_bytes(&with).unwrap();
        m.feeds.clear();
        let without = m.encode_to_vec();
        b.store.phone_take(Some(&with), wall()).unwrap();
        assert_eq!(b.store.feeds().unwrap().len(), 1);
        b.store.phone_take(Some(&without), wall()).unwrap();
        assert_eq!(b.store.feeds().unwrap().len(), 1);
        let id = b.store.feeds().unwrap()[0].id;
        b.store.remove_feed(id).unwrap();
        b.store.phone_take(None, wall()).unwrap();
        assert_eq!(b.store.feeds().unwrap().len(), 0);
        b.tick();
        let _ = b.store.phone_take(Some(&with), wall()).unwrap();
        assert_eq!(b.store.feeds().unwrap().len(), 0, "removed here");
    }

    #[test]
    fn absent_parts_in_phone_file_are_never_removals() {
        let mut b = paired();
        b.phone.set_categories(42, "/manga/1", &["Reading"]);
        b.phone.db.manga[0].custom_title = Some("Edited".into());
        b.phone.db.manga[0].version += 1;
        b.settle(4);
        let id = b.store.find_manga(42, "/manga/1").unwrap().unwrap();
        assert_eq!(categories_here(&b.store, 1), ["Reading"]);
        assert_eq!(b.store.manga_edit(id).unwrap().title.as_deref(), Some("Edited"));

        // Simulate Komikku uploading with Categories, Edit info, and Chapters sync options off.
        let mut up = b.phone.backup();
        up.categories.clear();
        for m in &mut up.manga {
            m.categories.clear();
            m.custom_title = None;
            m.chapters.clear();
        }
        let (r, out) = bridge(&b.store, &up.encode_to_vec(), b.base.as_deref(), wall()).unwrap();
        assert_eq!(r.taken, 0, "absent parts must not remove anything in Inkreel: {r:?}");
        assert_eq!(categories_here(&b.store, 1), ["Reading"]);
        assert_eq!(b.store.manga_edit(id).unwrap().title.as_deref(), Some("Edited"));
        let decoded = Backup::decode_bytes(&out).unwrap();
        assert!(decoded.manga[0].chapters.is_empty(), "chapters not written when Chapters sync is off");
    }

    #[test]
    fn preview_flags_first_sync_and_more_than_ten_removals() {
        let (_d, store) = profile();
        add_here(&store, 1, 2);
        let up = Backup { manga: vec![phone_manga(2, 2)], ..Default::default() }.encode_to_vec();
        // First sync (base = None) with differences -> needs Go.
        let p = preview(&store, &up, None, wall()).unwrap();
        assert!(p.is_first && p.needs_go(), "{p:?}");
        assert_eq!((p.adds_to_inkreel_manga, p.adds_to_phone_manga), (1, 1));
        assert!(p.summary().contains("First sync with the phone"));

        // Seed 12 library manga on both sides, then have the phone remove 11 of them.
        let (_d2, store2) = profile();
        let mut base_manga = Vec::new();
        for i in 1..=12 {
            base_manga.push(phone_manga(i, 1));
        }
        let base_bytes = Backup { manga: base_manga.clone(), ..Default::default() }.encode_to_vec();
        store2.phone_take(Some(&base_bytes), wall()).unwrap();

        let mut after = base_manga;
        for m in after.iter_mut().take(11) {
            m.favorite = Some(false);
            m.favorite_modified_at = Some(m.favorite_modified_at.unwrap_or(0) + 10);
            m.version += 1;
        }
        let up2 = Backup { manga: after, ..Default::default() }.encode_to_vec();
        let p2 = store2.phone_preview(&up2, wall() + 20_000).unwrap();
        assert!(!p2.is_first);
        assert_eq!(p2.removals_library, 11);
        assert!(p2.has_large_removals() && p2.needs_go(), "{p2:?}");
        assert!(p2.summary().contains("11 manga out of your Library"));
    }
}
