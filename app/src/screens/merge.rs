//! A merged manga's Sources: the panel on its page (order, Info, updates, Remove, Unmerge,
//! duplicates) and what its buttons do.

use iced::{
    Alignment, Element, Length, Task,
    widget::{button, checkbox, column, pick_list, row, space},
};
use inkreel_core::{Duplicates, MergeSource, ProfileStore};

use crate::{
    app::{App, CoverKey, Message, Screen, Session},
    screens::manga,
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
}

impl App {
    pub fn update_merge(&mut self, msg: Msg) -> Task<Message> {
        let (Screen::Manga(state), Some(s)) = (&mut self.screen, &mut self.session) else { return Task::none() };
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
        None => row![space().width(Length::Fill), button(ui::text("Unmerge").size(14)).on_press(m(Msg::AskUnmerge)).style(ui::secondary)],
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
        // Out of the Library, its Sources open as themselves.
        let _ = app.update_manga(manga::Msg::ToggleLibrary);
        let _ = app.update_manga(manga::Msg::Back);
        let _ = app.open_manga(b, None);
        assert_eq!(page(&app).entry.id, b);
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
        assert!(s.store.manga(m).unwrap().is_none());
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
}
