//! A merged manga's Sources: the panel on its page (order, Info, updates, Remove, Unmerge,
//! duplicates) and what its buttons do.

use iced::{
    Alignment, Element, Length, Task,
    widget::{button, checkbox, column, pick_list, row, space},
};
use inkreel_core::{Duplicates, MergeSource, ProfileStore};

use crate::{
    app::{App, CoverKey, Message, Screen, Session},
    screens::{browse::Merging, manga},
    ui,
};

/// What the panel asks before doing.
#[derive(Clone, Debug, PartialEq)]
pub enum Confirm {
    /// The Source to take out, and its name for the question.
    Remove(i64, String),
    Unmerge,
}

/// On a merged manga's page.
#[derive(Clone, Debug, Default)]
pub struct Panel {
    pub sources: Vec<MergeSource>,
    pub mode: Duplicates,
    pub open: bool,
    pub confirm: Option<Confirm>,
}

impl Panel {
    /// `None`: not a merged manga.
    pub fn load(store: &ProfileStore, manga_id: i64) -> Option<Self> {
        if !store.is_merged(manga_id).unwrap_or(false) {
            return None;
        }
        Some(Self {
            sources: store.merge_sources(manga_id).unwrap_or_default(),
            mode: store.duplicates(manga_id).unwrap_or_default(),
            open: false,
            confirm: None,
        })
    }

    /// After a change: what's saved now, the panel as open as it was.
    pub fn reload(&mut self, store: &ProfileStore, manga_id: i64) {
        self.sources = store.merge_sources(manga_id).unwrap_or_default();
        self.mode = store.duplicates(manga_id).unwrap_or_default();
    }

    /// The Source a chapter comes from.
    pub fn source_of(&self, manga_id: i64) -> Option<i64> {
        self.sources.iter().find(|s| s.manga_id == Some(manga_id)).map(|s| s.source)
    }
}

#[derive(Clone, Debug)]
pub enum Msg {
    /// Show or hide the panel.
    Toggle,
    Mode(Duplicates),
    Up(i64),
    Down(i64),
    Info(i64),
    Updates(i64, bool),
    /// Open a Source's own page (the manga's id).
    OpenSource(i64),
    AskRemove(i64),
    AskUnmerge,
    Cancel,
    Confirmed,
    /// Search every Source for the same manga, to merge it in (the page's Merge button, and
    /// the panel's "Add a Source").
    Add,
    /// A result clicked in that search.
    Picked(inkreel_runner::RunnerManga),
    /// "Merge … into …?" answered yes.
    MergeConfirmed,
}

impl App {
    pub fn update_merge(&mut self, msg: Msg) -> Task<Message> {
        if matches!(self.screen, Screen::Browse(_)) {
            return self.update_merge_pick(msg);
        }
        let (Screen::Manga(state), Some(s)) = (&mut self.screen, &mut self.session) else { return Task::none() };
        if let Msg::Add = msg {
            if state.entry.source == 0 || state.in_merged.is_some() {
                return Task::none();
            }
            let into = state.entry.id;
            // The manga itself and the Sources it has can't be picked.
            let mut taken: std::collections::HashSet<(i64, String)> = [(state.entry.source, state.entry.url.clone())].into();
            taken.extend(state.merge.iter().flat_map(|p| &p.sources).map(|x| (x.source, x.url.clone())));
            let query = state.entry.source_title.clone();
            return self.search_all_for(query, Some(Merging { into, taken, pick: None, note: None, refused: false }));
        }
        let merged = state.entry.id;
        let Some(panel) = &mut state.merge else { return Task::none() };
        let done = match msg {
            Msg::Toggle => {
                panel.open = !panel.open;
                panel.confirm = None;
                return Task::none();
            }
            Msg::Cancel => {
                panel.confirm = None;
                return Task::none();
            }
            Msg::AskUnmerge => {
                panel.confirm = Some(Confirm::Unmerge);
                return Task::none();
            }
            Msg::AskRemove(reference) => {
                if panel.sources.len() <= 1 {
                    self.toast("A merged manga keeps at least one Source. Unmerge it instead.");
                    return Task::none();
                }
                if let Some(src) = panel.sources.iter().find(|x| x.ref_id == reference) {
                    panel.confirm = Some(Confirm::Remove(reference, s.source_name(src.source)));
                }
                return Task::none();
            }
            Msg::OpenSource(id) => return self.open_manga_own(id, None),
            Msg::Add | Msg::Picked(_) | Msg::MergeConfirmed => return Task::none(),
            Msg::Mode(mode) => s.store.set_duplicates(merged, mode),
            Msg::Up(reference) => s.store.move_merge_source(reference, true),
            Msg::Down(reference) => s.store.move_merge_source(reference, false),
            Msg::Updates(reference, on) => s.store.set_merge_updates(reference, on),
            Msg::Info(reference) => {
                let done = s.store.set_merge_info(reference);
                // Its cover is the Info Source's: fetch it again.
                let _ = std::fs::remove_file(s.store.covers_dir().join(format!("{merged}.jpg")));
                s.covers.remove(&CoverKey::Manga(merged));
                state.reload(&s.store);
                s.reload_library();
                if let Err(e) = done {
                    self.error(e.to_string());
                }
                return Task::done(Message::WantCover(CoverKey::Manga(merged)));
            }
            Msg::Confirmed => match panel.confirm.take() {
                Some(Confirm::Remove(reference, _)) => match s.store.remove_merge_source(reference) {
                    Ok(true) => {
                        let _ = std::fs::remove_file(s.store.covers_dir().join(format!("{merged}.jpg")));
                        s.covers.remove(&CoverKey::Manga(merged));
                        state.reload(&s.store);
                        s.reload_library();
                        return Task::done(Message::WantCover(CoverKey::Manga(merged)));
                    }
                    Ok(false) => {
                        self.toast("A merged manga keeps at least one Source. Unmerge it instead.");
                        return Task::none();
                    }
                    Err(e) => Err(e),
                },
                Some(Confirm::Unmerge) => {
                    if let Err(e) = s.store.unmerge(merged) {
                        self.error(e.to_string());
                        return Task::none();
                    }
                    let _ = std::fs::remove_file(s.store.covers_dir().join(format!("{merged}.jpg")));
                    s.covers.remove(&CoverKey::Manga(merged));
                    // The page is of a manga that's gone: back to where it was opened from.
                    let task = self.update_manga(manga::Msg::Back);
                    self.toast("Unmerged. Its Sources are separate manga again.");
                    return task;
                }
                None => return Task::none(),
            },
        };
        if let Err(e) = done {
            self.error(e.to_string());
            return Task::none();
        }
        state.reload(&s.store);
        s.reload_library();
        Task::none()
    }
}

impl App {
    /// In the Search all a Merge button opened: a result picked, the question answered.
    fn update_merge_pick(&mut self, msg: Msg) -> Task<Message> {
        let (Screen::Browse(state), Some(s)) = (&mut self.screen, &mut self.session) else { return Task::none() };
        let Some(merging) = state.global_back.as_mut().and_then(|b| b.merging.as_mut()) else { return Task::none() };
        let into = merging.into;
        match msg {
            Msg::Picked(m) => {
                if !merging.taken.contains(&(m.source_id, m.url.clone())) {
                    let picked = m.title.clone();
                    let (source, url) = (m.source_id, m.url.clone());
                    merging.pick = Some(m);
                    let title = state.global_back.as_ref().map(|b| b.title.clone()).unwrap_or_default();
                    let earlier = s.store.earlier_merge(into).ok().flatten();
                    // Already a Source of another merged manga: said now, not after the yes.
                    let elsewhere = s
                        .store
                        .find_manga(source, &url)
                        .ok()
                        .flatten()
                        .and_then(|id| s.store.merged_elsewhere(into, id).ok().flatten())
                        .and_then(|id| s.store.manga(id).ok().flatten());
                    let merging = state.global_back.as_mut().and_then(|b| b.merging.as_mut()).expect("checked above");
                    merging.refused = elsewhere.is_some();
                    if let Some(other) = elsewhere {
                        merging.note = Some(format!("{picked} is already part of {}: remove it there first.", other.title));
                        return Task::none();
                    }
                    merging.note = earlier.map(|e| match e {
                        inkreel_core::Earlier::Back => format!("{title} is out of the Library: it comes back to it, with its Sources and this one."),
                        inkreel_core::Earlier::Reused => format!("{title} already has a merged manga in the Library: both are added to it."),
                        inkreel_core::Earlier::Replaced(n) => format!(
                            "An earlier merged manga of {title}, taken out of the Library, is replaced by this one: its {}, edits and categories go.",
                            if n == 1 { "Source".to_owned() } else { format!("{n} Sources") }
                        ),
                    });
                }
            }
            Msg::Cancel => {
                merging.pick = None;
                merging.note = None;
                merging.refused = false;
            }
            Msg::MergeConfirmed => {
                if merging.refused {
                    return Task::none();
                }
                let Some(m) = merging.pick.take() else { return Task::none() };
                // Keep the result as a manga, as opening it would.
                let saved = s.store.upsert_manga(&inkreel_core::library::MangaDetails {
                    source: m.source_id,
                    url: m.url.clone(),
                    title: m.title.clone(),
                    artist: m.artist.clone(),
                    author: m.author.clone(),
                    description: m.description.clone(),
                    genre: m.genre.clone(),
                    status: m.status,
                    thumbnail_url: m.thumbnail_url.clone(),
                });
                let done = saved.and_then(|id| {
                    s.reuse_cover(m.id, id);
                    s.store.merge_manga(into, id)
                });
                let outcome = match done {
                    Ok(outcome) => outcome,
                    Err(e) => {
                        // "Already part of …": stay, so another result can be picked.
                        self.error(e.to_string());
                        return Task::none();
                    }
                };
                // The merged manga's cover is the manga's it was made from.
                if let inkreel_core::Merged::New(id) = outcome {
                    if let Some(c) = s.covers.get(&CoverKey::Manga(into)).cloned() {
                        s.covers.insert(CoverKey::Manga(id), c);
                    }
                }
                let source = s.source_name(m.source_id);
                // Back to the page, which is the merged manga's from now on.
                let _ = self.update_browse(crate::screens::browse::Msg::CloseGlobal);
                let back = match std::mem::replace(&mut self.screen, Screen::Library(Default::default())) {
                    Screen::Manga(page) => page.back,
                    other => Box::new(other),
                };
                let task = self.open_manga_own(outcome.id(), Some(back));
                if let Screen::Manga(page) = &mut self.screen
                    && let Some(panel) = &mut page.merge
                {
                    panel.open = true;
                }
                self.toast(match outcome {
                    inkreel_core::Merged::Already(_) => format!("{source} is already one of its Sources."),
                    _ => format!("Merged with {source}."),
                });
                return task;
            }
            _ => {}
        }
        Task::none()
    }
}

/// Over the results of a Search all opened to merge: what to do, and the question once a
/// result is clicked. Nothing for an ordinary Search all.
pub fn picking<'a>(back: Option<&'a crate::screens::browse::GlobalBack>, s: &'a Session) -> Element<'a, Message> {
    let Some((back, merging)) = back.and_then(|b| Some((b, b.merging.as_ref()?))) else { return space().height(0).into() };
    match &merging.pick {
        None => ui::muted(format!("Pick the same manga on another Source to merge it with {}.", back.title)).into(),
        Some(m) => ui::card(
            row![
                column![ui::text(format!("Merge {} ({}) into {}?", m.title, s.source_name(m.source_id), back.title)).size(15)]
                    .push(merging.note.as_ref().map(|note| ui::muted(note.as_str()).size(13)))
                    .spacing(4)
                    .width(Length::Fill),
                button(ui::text("Merge").size(14)).on_press_maybe((!merging.refused).then_some(Message::Merge(Msg::MergeConfirmed))).style(ui::primary),
                button(ui::text("Cancel").size(14)).on_press(Message::Merge(Msg::Cancel)).style(ui::secondary),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .into(),
    }
}

/// "Merged: MangaDex, Weeb Central", for under the title.
pub fn line(panel: &Panel, s: &Session) -> String {
    let names: Vec<String> = panel.sources.iter().map(|x| s.source_name(x.source)).collect();
    format!("Merged: {}", names.join(", "))
}

pub fn view<'a>(panel: &'a Panel, title: &'a str, s: &'a Session) -> Element<'a, Message> {
    let m = |msg: Msg| Message::Merge(msg);
    let small = |label: &'a str, msg: Option<Msg>| button(ui::text(label).size(13)).on_press_maybe(msg.map(Message::Merge)).padding([3, 8]).style(ui::ghost);
    let mut rows = column![].spacing(6);
    let last = panel.sources.len().saturating_sub(1);
    for (i, src) in panel.sources.iter().enumerate() {
        let reference = src.ref_id;
        let name = s.source_name(src.source);
        let what = match src.manga_id {
            Some(_) if src.chapters == 1 => format!("{}  ·  1 chapter", src.title),
            Some(_) => format!("{}  ·  {} chapters", src.title, src.chapters),
            // It was deleted here, or hasn't come over from another device yet.
            None => "This manga isn't on this computer".to_owned(),
        };
        let info: Element<'a, Message> = if src.info {
            ui::text("Info ✓").size(13).color(ui::look().accent).into()
        } else {
            iced::widget::tooltip(
                small("Info", src.manga_id.map(|_| Msg::Info(reference))),
                iced::widget::container(ui::text("Use this Source's title, cover and details").size(13)).padding([4, 8]).style(ui::surface),
                iced::widget::tooltip::Position::Bottom,
            )
            .into()
        };
        rows = rows.push(
            row![
                small("↑", (i > 0).then_some(Msg::Up(reference))),
                small("↓", (i < last).then_some(Msg::Down(reference))),
                column![ui::text(name).size(14), ui::muted(what).size(12)].spacing(1).width(Length::Fill),
                info,
                checkbox(src.updates)
                    .font(ui::look().font)
                    .label("Check for new chapters")
                    .text_size(13)
                    .on_toggle(move |on| Message::Merge(Msg::Updates(reference, on))),
                small("Open", src.manga_id.map(Msg::OpenSource)),
                small("Remove", Some(Msg::AskRemove(reference))),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
    }
    let mut body = column![
        row![
            ui::text("Sources").size(16),
            ui::muted("The first one wins when two have the same chapter."),
            space().width(Length::Fill),
            ui::muted("Duplicates"),
            pick_list(&Duplicates::ALL[..], Some(panel.mode), move |d| m(Msg::Mode(d))).style(ui::select).font(ui::look().font).text_size(13),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
        rows,
    ]
    .spacing(12);
    body = body.push(match &panel.confirm {
        Some(Confirm::Remove(_, name)) => row![
            ui::text(format!("Remove {name} from this merged manga? It stays in the Library as its own manga.")).size(14).width(Length::Fill),
            button(ui::text("Remove").size(14)).on_press(m(Msg::Confirmed)).style(ui::danger),
            button(ui::text("Cancel").size(14)).on_press(m(Msg::Cancel)).style(ui::secondary),
        ],
        Some(Confirm::Unmerge) => row![
            ui::text(format!(
                "Unmerge {title}? Its Sources become separate manga again. Edits and categories given to the merged manga go with it; what you've read stays."
            ))
            .size(14)
            .width(Length::Fill),
            button(ui::text("Unmerge").size(14)).on_press(m(Msg::Confirmed)).style(ui::danger),
            button(ui::text("Cancel").size(14)).on_press(m(Msg::Cancel)).style(ui::secondary),
        ],
        None => row![
            button(ui::text("Add a Source").size(14)).on_press(m(Msg::Add)).style(ui::secondary),
            space().width(Length::Fill),
            button(ui::text("Unmerge").size(14)).on_press(m(Msg::AskUnmerge)).style(ui::secondary),
        ],
    }
    .spacing(8)
    .align_y(Alignment::Center));
    ui::card(body).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use inkreel_core::library::SourceChapter;

    fn page(app: &App) -> &manga::State {
        match &app.screen {
            Screen::Manga(m) => m,
            _ => panic!("not on a manga's page"),
        }
    }

    fn chapters(app: &App, manga: i64, numbers: &[f64]) {
        let list: Vec<SourceChapter> = numbers
            .iter()
            .enumerate()
            .map(|(i, n)| SourceChapter {
                url: format!("/{manga}/{n}"),
                name: format!("{manga}:{n}"),
                scanlator: None,
                date_upload: 0,
                chapter_number: *n,
                source_order: i as i64,
            })
            .collect();
        app.session.as_ref().unwrap().store.sync_chapters(manga, &list).unwrap();
    }

    /// A (Source 1: chapters 2, 1) and B (Source 2: chapters 3, 2), merged; its id, A's, B's.
    fn merged(app: &mut App) -> (i64, i64, i64) {
        app.test_sources();
        let (a, b) = (app.test_manga_on(1, "A"), app.test_manga_on(2, "B"));
        chapters(app, a, &[2.0, 1.0]);
        chapters(app, b, &[3.0, 2.0]);
        let s = app.session.as_mut().unwrap();
        s.store.set_favorite(a, true).unwrap();
        let m = s.store.merge_manga(a, b).unwrap().id();
        s.reload_library();
        (m, a, b)
    }

    fn names(app: &App) -> Vec<String> {
        page(app).chapters.iter().map(|c| c.name.clone()).collect()
    }

    #[test]
    fn opening_a_source_opens_its_merged_manga() {
        let (_dir, mut app) = App::for_test();
        let (m, a, b) = merged(&mut app);
        let _ = app.open_manga(b, None);
        assert_eq!(page(&app).entry.id, m);
        assert!(page(&app).merge.is_some());
        assert_eq!(line(page(&app).merge.as_ref().unwrap(), app.session.as_ref().unwrap()), "Merged: Test (EN), Source 2");
        assert_eq!(names(&app), [format!("{b}:3"), format!("{a}:2"), format!("{a}:1")]);
        // The panel's Open goes to the Source's own page, and Back comes back.
        let _ = app.update_merge(Msg::OpenSource(b));
        assert_eq!(page(&app).entry.id, b);
        assert!(page(&app).merge.is_none());
        let _ = app.update_manga(manga::Msg::Back);
        assert_eq!(page(&app).entry.id, m);
        // Out of the Library, its Sources still open it.
        let _ = app.update_manga(manga::Msg::ToggleLibrary);
        let _ = app.update_manga(manga::Msg::Back);
        let _ = app.open_manga(b, None);
        assert_eq!(page(&app).entry.id, m);
    }

    #[test]
    fn the_panel_reorders_and_the_list_follows() {
        let (_dir, mut app) = App::for_test();
        let (m, a, b) = merged(&mut app);
        let _ = app.open_manga(m, None);
        let b_ref = page(&app).merge.as_ref().unwrap().sources[1].ref_id;
        let _ = app.update_merge(Msg::Up(b_ref));
        assert_eq!(names(&app), [format!("{b}:3"), format!("{b}:2"), format!("{a}:1")]);
        assert_eq!(page(&app).merge.as_ref().unwrap().sources[0].ref_id, b_ref);
        let _ = app.update_merge(Msg::Mode(Duplicates::All));
        assert_eq!(names(&app).len(), 4);
        assert_eq!(app.session.as_ref().unwrap().library.iter().find(|e| e.id == m).unwrap().total_chapters, 4);
        // Info: the merged manga takes B's title.
        let _ = app.update_merge(Msg::Info(b_ref));
        assert_eq!(page(&app).entry.title, "B");
        let _ = app.update_merge(Msg::Updates(b_ref, false));
        assert!(!page(&app).merge.as_ref().unwrap().sources[0].updates);
        // Marking read on the merged page marks the hidden copy too.
        let _ = app.update_merge(Msg::Mode(Duplicates::ByPriority));
        let b2 = page(&app).chapters[1].id;
        let _ = app.update_manga(manga::Msg::MarkRead(b2, true));
        let store = &app.session.as_ref().unwrap().store;
        assert!(store.chapters(a).unwrap().iter().find(|c| c.chapter_number == 2.0).unwrap().read);
    }

    #[test]
    fn removing_the_last_source_is_refused_and_unmerge_asks_first() {
        let (_dir, mut app) = App::for_test();
        let (m, a, b) = merged(&mut app);
        let _ = app.open_manga(m, None);
        let refs: Vec<i64> = page(&app).merge.as_ref().unwrap().sources.iter().map(|x| x.ref_id).collect();
        // Remove asks, and Cancel leaves it.
        let _ = app.update_merge(Msg::AskRemove(refs[1]));
        assert_eq!(page(&app).merge.as_ref().unwrap().confirm, Some(Confirm::Remove(refs[1], "Source 2".into())));
        let _ = app.update_merge(Msg::Cancel);
        assert_eq!(page(&app).merge.as_ref().unwrap().sources.len(), 2);
        let _ = app.update_merge(Msg::AskRemove(refs[1]));
        let _ = app.update_merge(Msg::Confirmed);
        assert_eq!(page(&app).merge.as_ref().unwrap().sources.len(), 1);
        assert_eq!(names(&app), [format!("{a}:2"), format!("{a}:1")]);
        // B is a plain Library manga again.
        assert!(app.session.as_ref().unwrap().library.iter().any(|e| e.id == b));
        // The last one stays.
        let _ = app.update_merge(Msg::AskRemove(refs[0]));
        assert_eq!(page(&app).merge.as_ref().unwrap().confirm, None);
        assert!(app.toast.is_some());
        // Unmerge asks first, then the page closes and the manga is back.
        let _ = app.update_merge(Msg::AskUnmerge);
        assert_eq!(page(&app).merge.as_ref().unwrap().confirm, Some(Confirm::Unmerge));
        assert!(app.session.as_ref().unwrap().store.manga(m).unwrap().is_some());
        let _ = app.update_merge(Msg::Confirmed);
        assert!(matches!(app.screen, Screen::Library(_)));
        let s = app.session.as_ref().unwrap();
        assert!(!s.store.manga(m).unwrap().unwrap().favorite && s.store.merge_sources(m).unwrap().is_empty());
        assert!(s.library.iter().any(|e| e.id == a) && s.library.iter().any(|e| e.id == b));
    }

    #[test]
    fn a_refresh_of_a_merged_manga_waits_for_every_source() {
        let (_dir, mut app) = App::for_test();
        let (m, a, b) = merged(&mut app);
        let _ = app.open_manga(m, None);
        assert!(page(&app).loading);
        assert_eq!(page(&app).refreshing, [a, b]);
        // A's chapters arrive (one more than before): shown at once, still waiting for B.
        chapters(&app, a, &[4.0, 2.0, 1.0]);
        let _ = app.update_manga(manga::Msg::Refreshed(a, Ok(1)));
        assert!(page(&app).loading);
        assert_eq!(names(&app)[0], format!("{a}:4"));
        let _ = app.update_manga(manga::Msg::Refreshed(b, Err("boom".into())));
        assert!(!page(&app).loading);
        assert_eq!(page(&app).error.as_deref(), Some("Source 2: boom"));
        // A Source with "Check for new chapters" off isn't asked.
        let b_ref = page(&app).merge.as_ref().unwrap().sources[1].ref_id;
        let _ = app.update_merge(Msg::Updates(b_ref, false));
        let _ = app.update_manga(manga::Msg::Refresh(true));
        assert_eq!(page(&app).refreshing, [a]);
        let _ = app.update_manga(manga::Msg::Refreshed(a, Ok(0)));
        assert!(!page(&app).loading && page(&app).error.is_none());
    }

    // ---- merging from a manga's page ---------------------------------------------------------

    fn found(source: i64, title: &str) -> inkreel_runner::RunnerManga {
        serde_json::from_value(serde_json::json!({
            "id": 900 + source, "sourceId": source.to_string(), "url": format!("/{title}"), "title": title,
        }))
        .unwrap()
    }

    fn merging(app: &App) -> &Merging {
        match &app.screen {
            Screen::Browse(b) => b.global_back.as_ref().unwrap().merging.as_ref().unwrap(),
            _ => panic!("not in the search"),
        }
    }

    /// A's page (Source 1, in the Library) with its Merge search open.
    fn picking_for_a(app: &mut App) -> i64 {
        app.test_sources();
        let a = app.test_manga("A");
        app.session.as_ref().unwrap().store.set_favorite(a, true).unwrap();
        let _ = app.open_manga(a, None);
        let _ = app.update_merge(Msg::Add);
        a
    }

    #[test]
    fn picking_a_result_asks_and_then_merges() {
        let (_dir, mut app) = App::for_test();
        let a = picking_for_a(&mut app);
        assert_eq!(merging(&app).into, a);
        let _ = app.update_merge(Msg::Picked(found(2, "A on two")));
        assert_eq!(merging(&app).pick.as_ref().map(|m| m.title.as_str()), Some("A on two"));
        assert!(app.session.as_ref().unwrap().store.merged_for(a).unwrap().is_none(), "nothing merged before the yes");
        let _ = app.update_merge(Msg::MergeConfirmed);
        // The page is the merged manga's, with both Sources, opened from where A's was.
        let p = page(&app);
        let s = app.session.as_ref().unwrap();
        assert_eq!(s.store.merged_for(a).unwrap(), Some(p.entry.id));
        let panel = p.merge.as_ref().unwrap();
        assert_eq!(panel.sources.iter().map(|x| x.title.as_str()).collect::<Vec<_>>(), ["A", "A on two"]);
        assert!(panel.open && p.loading);
        assert!(matches!(*p.back, Screen::Library(_)));
        assert_eq!(s.library.iter().map(|e| e.id).collect::<Vec<_>>(), [p.entry.id], "one Library entry");
        // "Add a Source" on the merged page adds a third; what it has can't be picked.
        let m = p.entry.id;
        let _ = app.update_merge(Msg::Add);
        assert_eq!(merging(&app).into, m);
        assert_eq!(merging(&app).taken.len(), 3);
        let _ = app.update_merge(Msg::Picked(found(2, "A on two")));
        assert!(merging(&app).pick.is_none());
        let _ = app.update_merge(Msg::Picked(found(3, "A on three")));
        let _ = app.update_merge(Msg::MergeConfirmed);
        assert_eq!(page(&app).entry.id, m);
        assert_eq!(page(&app).merge.as_ref().unwrap().sources.len(), 3);
    }

    #[test]
    fn the_manga_itself_cannot_be_picked() {
        let (_dir, mut app) = App::for_test();
        let a = picking_for_a(&mut app);
        let _ = app.update_merge(Msg::Picked(found(1, "A")));
        assert!(merging(&app).pick.is_none());
        let _ = app.update_merge(Msg::MergeConfirmed);
        assert!(matches!(app.screen, Screen::Browse(_)));
        // A Source of a merged manga has no Merge of its own.
        let _ = app.update_merge(Msg::Picked(found(2, "A on two")));
        let _ = app.update_merge(Msg::MergeConfirmed);
        let _ = app.update_merge(Msg::OpenSource(a));
        assert!(page(&app).in_merged.is_some());
        let _ = app.update_merge(Msg::Add);
        assert!(matches!(app.screen, Screen::Manga(_)));
        // One that's part of another merged manga is refused, and the search stays.
        let _ = app.update_manga(manga::Msg::Back);
        let _ = app.update_manga(manga::Msg::Back);
        let c = app.test_manga_on(3, "C");
        app.session.as_ref().unwrap().store.set_favorite(c, true).unwrap();
        let _ = app.open_manga(c, None);
        let _ = app.update_merge(Msg::Add);
        let _ = app.update_merge(Msg::Picked(found(2, "A on two")));
        // Said with the question, with no Merge to press.
        assert!(merging(&app).refused);
        assert_eq!(merging(&app).note.as_deref(), Some("A on two is already part of A: remove it there first."));
        let _ = app.update_merge(Msg::MergeConfirmed);
        assert!(matches!(app.screen, Screen::Browse(_)));
        assert_eq!(app.session.as_ref().unwrap().store.merged_for(c).unwrap(), None, "nothing merged");
    }

    #[test]
    fn cancel_leaves_everything_as_it_was() {
        let (_dir, mut app) = App::for_test();
        let a = picking_for_a(&mut app);
        let _ = app.update_merge(Msg::Picked(found(2, "A on two")));
        let _ = app.update_merge(Msg::Cancel);
        assert!(merging(&app).pick.is_none());
        // Back out of the search: A's page, unmerged, and the result wasn't kept in the Library.
        let _ = app.update_browse(crate::screens::browse::Msg::CloseGlobal);
        assert_eq!(page(&app).entry.id, a);
        assert!(page(&app).merge.is_none());
        let s = app.session.as_ref().unwrap();
        assert_eq!(s.library.iter().map(|e| e.id).collect::<Vec<_>>(), [a]);
        assert!(s.store.merged_for(a).unwrap().is_none());
    }

    #[test]
    fn the_reader_takes_the_source_from_the_chapter() {
        let (_dir, mut app) = App::for_test();
        let (m, a, b) = merged(&mut app);
        let _ = app.open_manga(m, None);
        let p = page(&app);
        // The page's manga is Source 6969, which no chapter can be read from.
        assert_eq!(p.entry.source, inkreel_core::MERGED_SOURCE);
        assert_eq!(crate::screens::reader::origin(p, b), (2, "/B".to_owned(), "B".to_owned()));
        assert_eq!(crate::screens::reader::origin(p, a), (1, "/A".to_owned(), "A".to_owned()));
        // A plain manga's chapters come from the manga.
        let _ = app.update_merge(Msg::OpenSource(a));
        assert_eq!(crate::screens::reader::origin(page(&app), a), (1, "/A".to_owned(), "A".to_owned()));
        let _ = app.update_manga(manga::Msg::Back);
        // A chapter hidden behind another's copy (B's 2 behind A's 2) opens as the one shown.
        let s = app.session.as_ref().unwrap();
        let b2 = s.store.chapters(b).unwrap().into_iter().find(|c| c.chapter_number == 2.0).unwrap().id;
        let a2 = s.store.chapters(a).unwrap().into_iter().find(|c| c.chapter_number == 2.0).unwrap().id;
        let _ = app.open_reader(b2);
        let Screen::Reader(r) = &app.screen else { panic!("the reader") };
        assert_eq!((r.chapter.id, r.manga.chapters.len()), (a2, 3));
    }

    // ---- found by review ----------------------------------------------------------------------

    #[test]
    fn similar_titles_on_a_merged_manga_asks_its_info_source() {
        let (_dir, mut app) = App::for_test();
        let (m, _a, _b) = merged(&mut app);
        let _ = app.open_manga(m, None);
        let _ = app.update_similar(crate::similar::Msg::Toggle);
        // Source 6969 has no Extension; the Info Source (Source 1) has.
        assert!(matches!(page(&app).similar.source, crate::similar::Row::Loading), "it asked the Info Source");
    }

    #[test]
    fn next_and_previous_hold_when_the_chapter_being_read_becomes_a_hidden_copy() {
        let (_dir, mut app) = App::for_test();
        let (m, a, b) = merged(&mut app);
        let s = app.session.as_ref().unwrap();
        let of = |manga: i64, n: f64| s.store.chapters(manga).unwrap().into_iter().find(|c| c.chapter_number == n).unwrap().id;
        let (b3, b2, a2, a1) = (of(b, 3.0), of(b, 2.0), of(a, 2.0), of(a, 1.0));
        // B first: B's 2 is the one shown, and it's opened.
        let b_ref = s.store.merge_sources(m).unwrap()[1].ref_id;
        s.store.move_merge_source(b_ref, true).unwrap();
        let _ = app.open_manga(m, None);
        let _ = app.open_reader(b2);
        // While it's read the order changes (as a refresh can change the list): A's 2 is shown now.
        let s = app.session.as_ref().unwrap();
        s.store.move_merge_source(b_ref, false).unwrap();
        let Screen::Reader(r) = &mut app.screen else { panic!("the reader") };
        r.manga.chapters = s.store.chapters_shown(m).unwrap();
        assert_eq!(r.manga.chapters.iter().map(|c| c.id).collect::<Vec<_>>(), [b3, a2, a1]);
        assert_eq!((r.newer_chapter(), r.older_chapter()), (Some(b3), Some(a1)));
    }

    #[test]
    fn a_download_of_a_hidden_copy_is_what_the_reader_opens() {
        let (dir, mut app) = App::for_test();
        let (m, a, b) = merged(&mut app);
        let s = app.session.as_ref().unwrap();
        let of = |manga: i64, n: f64| s.store.chapters(manga).unwrap().into_iter().find(|c| c.chapter_number == n).unwrap().id;
        let (a2, b2, b3) = (of(a, 2.0), of(b, 2.0), of(b, 3.0));
        let file = dir.path().join("b2.cbz");
        std::fs::write(&file, b"cbz").unwrap();
        s.store.record_download(b2, &file, 3, 10).unwrap();
        let _ = app.open_manga(m, None);
        let s = app.session.as_ref().unwrap();
        // A's 2 is shown, B's downloaded 2 is behind it.
        assert_eq!(crate::screens::reader::download_of(&s.store, page(&app), a2), Some(file));
        assert_eq!(crate::screens::reader::download_of(&s.store, page(&app), b3), None);
    }

    #[test]
    fn the_question_says_when_an_earlier_merged_manga_is_reused_or_replaced() {
        let (_dir, mut app) = App::for_test();
        let a = picking_for_a(&mut app);
        let _ = app.update_merge(Msg::Picked(found(2, "A on two")));
        assert_eq!(merging(&app).note, None);
        let _ = app.update_merge(Msg::MergeConfirmed);
        // A is taken out of its merged manga (which lives on with the other Source).
        let m = page(&app).entry.id;
        let a_ref = page(&app).merge.as_ref().unwrap().sources[0].ref_id;
        let s = app.session.as_mut().unwrap();
        // (a third Source, so A can be removed)
        let c = s.store.upsert_manga(&inkreel_core::library::MangaDetails { source: 3, url: "/C".into(), title: "C".into(), ..Default::default() }).unwrap();
        s.store.merge_manga(m, c).unwrap();
        assert!(s.store.remove_merge_source(a_ref).unwrap());
        let _ = app.update_manga(manga::Msg::Back);
        // Merging A again, while that one is in the Library: it's added to it.
        let _ = app.open_manga(a, None);
        let _ = app.update_merge(Msg::Add);
        let _ = app.update_merge(Msg::Picked(found(4, "A on four")));
        assert_eq!(merging(&app).note.as_deref(), Some("A already has a merged manga in the Library: both are added to it."));
        // Out of the Library: it's replaced, and the question says what goes with it.
        app.session.as_ref().unwrap().store.set_favorite(m, false).unwrap();
        let _ = app.update_merge(Msg::Cancel);
        let _ = app.update_merge(Msg::Picked(found(4, "A on four")));
        assert_eq!(
            merging(&app).note.as_deref(),
            Some("An earlier merged manga of A, taken out of the Library, is replaced by this one: its 2 Sources, edits and categories go.")
        );
    }

    #[test]
    fn the_question_refuses_a_result_that_is_part_of_another_merged_manga() {
        let (_dir, mut app) = App::for_test();
        let _ = picking_for_a(&mut app);
        let _ = app.update_merge(Msg::Picked(found(2, "A on two")));
        let _ = app.update_merge(Msg::MergeConfirmed);
        let m = page(&app).entry.id;
        // D merged with E elsewhere.
        let s = app.session.as_mut().unwrap();
        let (d, e) = (
            s.store.upsert_manga(&inkreel_core::library::MangaDetails { source: 3, url: "/D".into(), title: "D".into(), ..Default::default() }).unwrap(),
            s.store.upsert_manga(&inkreel_core::library::MangaDetails { source: 4, url: "/E".into(), title: "E".into(), ..Default::default() }).unwrap(),
        );
        s.store.merge_manga(d, e).unwrap();
        let _ = app.update_merge(Msg::Add);
        let _ = app.update_merge(Msg::Picked(found(4, "E")));
        assert!(merging(&app).refused);
        assert_eq!(merging(&app).note.as_deref(), Some("E is already part of D: remove it there first."));
        let _ = app.update_merge(Msg::MergeConfirmed);
        assert_eq!(app.session.as_ref().unwrap().store.merge_sources(m).unwrap().len(), 2, "nothing merged");
        assert!(matches!(app.screen, Screen::Browse(_)), "still picking");
        // Another result can be.
        let _ = app.update_merge(Msg::Cancel);
        let _ = app.update_merge(Msg::Picked(found(5, "A on five")));
        assert!(!merging(&app).refused);
    }

    #[test]
    fn a_merged_manga_out_of_the_library_is_reached_through_its_sources() {
        let (_dir, mut app) = App::for_test();
        let a = picking_for_a(&mut app);
        let _ = app.update_merge(Msg::Picked(found(2, "A on two")));
        let _ = app.update_merge(Msg::MergeConfirmed);
        let m = page(&app).entry.id;
        // Out of the Library, with its Sources.
        let _ = app.update_manga(manga::Msg::ToggleLibrary);
        let s = app.session.as_ref().unwrap();
        assert!(s.library.is_empty() && s.library_all.is_empty());
        // A Source opens it (as from History or Browse), and the question says it comes back.
        let _ = app.update_manga(manga::Msg::Back);
        let _ = app.open_manga(a, None);
        assert_eq!(page(&app).entry.id, m);
        let _ = app.update_merge(Msg::Add);
        let _ = app.update_merge(Msg::Picked(found(3, "A on three")));
        assert_eq!(merging(&app).note.as_deref(), Some("A is out of the Library: it comes back to it, with its Sources and this one."));
        let _ = app.update_merge(Msg::Cancel);
        let _ = app.update_browse(crate::screens::browse::Msg::CloseGlobal);
        // In Library puts it back whole.
        let _ = app.open_manga(a, None);
        let _ = app.update_manga(manga::Msg::ToggleLibrary);
        let s = app.session.as_ref().unwrap();
        assert_eq!(s.library.iter().map(|e| e.id).collect::<Vec<_>>(), [m]);
        assert_eq!(s.library_all.len(), 3);
    }

    #[test]
    fn the_chapter_list_counts_a_hidden_copys_download_and_bookmarks() {
        let (dir, mut app) = App::for_test();
        let (m, a, b) = merged(&mut app);
        let s = app.session.as_ref().unwrap();
        let of = |manga: i64, n: f64| s.store.chapters(manga).unwrap().into_iter().find(|c| c.chapter_number == n).unwrap().id;
        let (a2, b2) = (of(a, 2.0), of(b, 2.0));
        let file = dir.path().join("b2.cbz");
        std::fs::write(&file, b"cbz").unwrap();
        s.store.record_download(b2, &file, 3, 10).unwrap();
        s.store.set_page_bookmark("chapter", b2, 2, true).unwrap();
        let _ = app.open_manga(m, None);
        let view = page(&app).view.cycle(inkreel_core::chapter_view::ChapterFilter::Downloaded);
        if let Screen::Manga(p) = &mut app.screen {
            p.view = view;
        }
        assert_eq!(page(&app).shown_chapters().into_iter().map(|c| c.id).collect::<Vec<_>>(), [a2], "A's 2 stands for B's downloaded 2");
        assert_eq!(page(&app).bookmarks_on(a2), 1);
        // That bookmark opens B's 2 (its page is of that copy), and the list stays one 2.
        let _ = app.open_reader_at(b2, Some(2));
        let Screen::Reader(r) = &app.screen else { panic!("the reader") };
        assert_eq!(r.chapter.id, b2);
        assert_eq!(r.manga.chapters.iter().filter(|c| c.chapter_number == 2.0).count(), 1);
    }

    #[test]
    fn home_shows_a_merged_manga_once_when_its_sources_are_shown_too() {
        let (_dir, mut app) = App::for_test();
        let (m, _a, _b) = merged(&mut app);
        let s = app.session.as_mut().unwrap();
        s.store.set_setting(inkreel_core::library::SHOW_MERGED_SOURCES_KEY, "1").unwrap();
        s.reload_library();
        assert_eq!(s.library.len(), 3);
        let home = crate::screens::home::State::load(&s.store, &s.library);
        assert_eq!(home.fresh.iter().map(|e| e.id).collect::<Vec<_>>(), [m]);
    }

    #[test]
    fn similar_titles_name_the_info_source() {
        let (_dir, mut app) = App::for_test();
        let (m, _a, _b) = merged(&mut app);
        let _ = app.open_manga(m, None);
        let _ = app.update_similar(crate::similar::Msg::Toggle);
        assert_eq!(page(&app).similar.asked_on, Some(1));
    }

    #[test]
    fn library_search_finds_a_merged_manga_by_its_sources() {
        let (_dir, mut app) = App::for_test();
        let (m, _a, _b) = merged(&mut app);
        let s = app.session.as_ref().unwrap();
        let found = |q: &str| -> Vec<i64> {
            let q = crate::library_search::Query::parse(q);
            s.library.iter().zip(s.library_text()).filter(|(_, t)| q.matches(t)).map(|(e, _)| e.id).collect()
        };
        assert_eq!(found("source:test"), [m]);
        assert_eq!(found("source:\"source 2\""), [m]);
        assert!(found("6969").is_empty());
    }

    #[test]
    fn a_source_out_of_the_library_of_a_merged_manga_in_it_counts_as_in_the_library() {
        let (_dir, mut app) = App::for_test();
        let (_m, _a, b) = merged(&mut app);
        let s = app.session.as_mut().unwrap();
        s.store.set_favorite(b, false).unwrap();
        s.reload_library();
        assert!(s.in_library_keys().contains(&(2, "/B")), "its page opens the merged manga in the Library");
    }

    #[test]
    fn a_merged_mangas_sort_menu_says_merged_order() {
        use crate::screens::manga::{sort_choices, SortChoice};
        use inkreel_core::chapter_view::ChapterSort;
        assert_eq!(sort_choices(true)[0].to_string(), "Merged order");
        assert_eq!(sort_choices(false)[0].to_string(), "Source order");
        assert_eq!(SortChoice(ChapterSort::Number, true).to_string(), "Chapter number");
    }

    #[test]
    fn a_sources_own_page_names_its_merged_manga_and_can_open_it() {
        let (_dir, mut app) = App::for_test();
        let (m, a, _b) = merged(&mut app);
        // Opened from the merged manga's panel: back is the merged manga, and OpenMerged returns there.
        let _ = app.open_manga(m, None);
        let _ = app.update_merge(Msg::OpenSource(a));
        assert_eq!(page(&app).entry.id, a);
        assert_eq!(page(&app).in_merged, Some((m, "A".to_owned())));
        let _ = app.update_manga(manga::Msg::OpenMerged(m));
        assert_eq!(page(&app).entry.id, m);
        // Opened directly (e.g. from the Library when Sources are shown): OpenMerged still opens it.
        let _ = app.open_manga_own(a, None);
        assert_eq!(page(&app).in_merged, Some((m, "A".to_owned())));
        let _ = app.update_manga(manga::Msg::OpenMerged(m));
        assert_eq!(page(&app).entry.id, m);
    }

    #[test]
    fn reader_shows_a_chapters_source_on_a_merged_manga_when_the_setting_is_on() {
        let (_dir, mut app) = App::for_test();
        let (m, a, _b) = merged(&mut app);
        let ch = app.session.as_ref().unwrap().store.chapters(a).unwrap()[0].id;
        // On by default on a merged manga.
        let _ = app.open_manga(m, None);
        let _ = app.open_reader_at(ch, None);
        let Screen::Reader(r) = &app.screen else { panic!("the reader") };
        let s = app.session.as_ref().unwrap();
        assert_eq!(crate::screens::reader::chapter_subtitle(r, s), format!("{} · {}", r.chapter.name, s.source_name(1)));
        // Setting off hides the Source name.
        app.session.as_ref().unwrap().store.set_setting(crate::screens::reader::SHOW_SOURCE_KEY, "0").unwrap();
        let _ = app.open_manga(m, None);
        let _ = app.open_reader_at(ch, None);
        let Screen::Reader(r) = &app.screen else { panic!("the reader") };
        let s = app.session.as_ref().unwrap();
        assert_eq!(crate::screens::reader::chapter_subtitle(r, s), r.chapter.name);
        // Plain (non-merged) manga never appends the Source name even when the setting is on.
        app.session.as_ref().unwrap().store.set_setting(crate::screens::reader::SHOW_SOURCE_KEY, "1").unwrap();
        let _ = app.open_manga_own(a, None);
        let _ = app.open_reader_at(ch, None);
        let Screen::Reader(r) = &app.screen else { panic!("the reader") };
        let s = app.session.as_ref().unwrap();
        assert_eq!(crate::screens::reader::chapter_subtitle(r, s), r.chapter.name);
    }
}
