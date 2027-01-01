//! Migrate a manga to another Source: search the others for it, pick the match, and carry
//! over read chapters, progress, categories and Trackers (see `inkreel_core::migrate`).

use iced::{
    Alignment, Element, Length, Task,
    widget::{button, checkbox, column, container, row, scrollable, space},
};
use inkreel_core::{
    LibraryEntry, ProfileStore,
    library::{MangaDetails, SourceChapter},
    migrate::{MigrateOptions, MigrateReport},
};
use inkreel_runner::RunnerManga;

use crate::{
    app::{App, CoverKey, Message, Screen},
    screens::{browse::source_icon, library::cover_view, search},
    ui,
};

pub struct State {
    pub from: LibraryEntry,
    pub back: Box<Screen>,
    pub query: String,
    pub search: search::Global,
    pub picked: Option<RunnerManga>,
    pub opts: MigrateOptions,
    pub busy: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub enum Msg {
    Query(String),
    Search,
    Pick(i64),
    Unpick,
    Chapters(bool),
    Categories(bool),
    Tracking(bool),
    /// Run it: `true` takes the old one out of the Library, `false` keeps both.
    Go(bool),
    Done(Result<(i64, MigrateReport), String>),
    Back,
}

impl App {
    /// Open Migrate for a manga, searching the other Sources for its title straight away.
    pub fn open_migrate(&mut self, from: LibraryEntry, back: Box<Screen>) -> Task<Message> {
        let Some(s) = &self.session else { return Task::none() };
        let mut search = search::Global::default();
        let task = search.start(s, &from.source_title, Some(from.source));
        self.screen = Screen::Migrate(State {
            query: from.source_title.clone(),
            from,
            back,
            search,
            picked: None,
            opts: MigrateOptions::default(),
            busy: false,
            error: None,
        });
        task
    }

    pub fn update_migrate(&mut self, msg: Msg) -> Task<Message> {
        let (Screen::Migrate(state), Some(s)) = (&mut self.screen, &mut self.session) else { return Task::none() };
        match msg {
            Msg::Query(q) => state.query = q,
            Msg::Search => {
                state.picked = None;
                return state.search.start(s, &state.query, Some(state.from.source));
            }
            Msg::Pick(id) => {
                state.picked = state.search.manga(id).cloned();
                state.error = None;
            }
            Msg::Unpick => state.picked = None,
            Msg::Chapters(on) => state.opts.chapters = on,
            Msg::Categories(on) => state.opts.categories = on,
            Msg::Tracking(on) => state.opts.tracking = on,
            Msg::Go(remove_old) => {
                let Some(target) = state.picked.clone() else { return Task::none() };
                if state.busy {
                    return Task::none();
                }
                state.busy = true;
                state.error = None;
                let opts = MigrateOptions { remove_old, ..state.opts };
                let (runner, data, profile, from) = (s.runner.clone(), self.data.clone(), s.profile.id, state.from.id);
                return Task::perform(
                    async move {
                        let c = runner.client().await?;
                        let m = c.resolve_manga(target.source_id, &target.url, &target.title).await.map_err(|e| e.to_string())?;
                        let (m, chapters) = c.fetch_manga(m.id, true, true).await.map_err(|e| e.to_string())?;
                        tokio::task::spawn_blocking(move || {
                            let store = ProfileStore::open(&data, profile).map_err(|e| e.to_string())?;
                            let to = store
                                .upsert_manga(&MangaDetails {
                                    source: m.source_id,
                                    url: m.url,
                                    title: m.title,
                                    artist: m.artist,
                                    author: m.author,
                                    description: m.description,
                                    genre: m.genre,
                                    status: m.status,
                                    thumbnail_url: m.thumbnail_url,
                                })
                                .map_err(|e| e.to_string())?;
                            if to == from {
                                return Err("That's the same manga".to_owned());
                            }
                            let chapters: Vec<SourceChapter> = chapters
                                .into_iter()
                                .map(|c| SourceChapter {
                                    url: c.url,
                                    name: c.name,
                                    scanlator: c.scanlator,
                                    date_upload: c.upload_date,
                                    chapter_number: c.chapter_number,
                                    source_order: c.source_order,
                                })
                                .collect();
                            store.sync_chapters(to, &chapters).map_err(|e| e.to_string())?;
                            let report = store.migrate_manga(from, to, opts).map_err(|e| e.to_string())?;
                            Ok((to, report))
                        })
                        .await
                        .map_err(|e| e.to_string())?
                    },
                    |r| Message::Migrate(Msg::Done(r)),
                );
            }
            Msg::Done(result) => {
                state.busy = false;
                match result {
                    Ok((to, report)) => {
                        // Both may look different now: picked covers move along (Edit info). So
                        // may the merged manga it's a Source of (its Info Source's picture).
                        s.covers.remove(&CoverKey::Manga(to));
                        s.covers.remove(&CoverKey::Manga(state.from.id));
                        if let Ok(Some(merged)) = s.store.merged_for(to) {
                            s.covers.remove(&CoverKey::Manga(merged));
                        }
                        if let Some(p) = &state.picked {
                            s.reuse_cover(p.id, to);
                        }
                        s.reload_library();
                        let mut note = format!("Moved to {}", s.source_name(state.picked.as_ref().map_or(0, |p| p.source_id)));
                        if report.chapters_read > 0 {
                            note.push_str(&format!(": {} chapters marked read", report.chapters_read));
                        }
                        if report.unmatched_read > 0 {
                            note.push_str(&format!(" ({} read chapters have no match there)", report.unmatched_read));
                        }
                        // Back from the new manga goes to the Library as this Profile left it.
                        let under = std::mem::replace(&mut *state.back, Screen::Library(Default::default()));
                        s.keep_tab_states(under);
                        let library = s.take_library_view();
                        self.toast(note);
                        return self.open_manga(to, Some(Box::new(Screen::Library(library))));
                    }
                    Err(e) => state.error = Some(e),
                }
            }
            Msg::Back => {
                let back = std::mem::replace(&mut state.back, Box::new(Screen::Library(Default::default())));
                // Back to the manga page, refreshed (nothing changed, but keep it current).
                self.screen = *back;
                if let (Screen::Manga(m), Some(s)) = (&mut self.screen, &self.session) {
                    m.reload(&s.store);
                }
            }
        }
        Task::none()
    }
}

pub fn view<'a>(state: &'a State, s: &'a crate::app::Session) -> Element<'a, Message> {
    let from = &state.from;
    let read = s.store.chapters(from.id).map(|c| c.iter().filter(|c| c.read).count()).unwrap_or(0);
    let header = row![
        button(ui::text("← Back")).on_press(Message::Migrate(Msg::Back)).style(ui::ghost),
        container(cover_view(s.cover(CoverKey::Manga(from.id)), &from.title)).width(44).height(64),
        column![
            ui::text(format!("Migrate “{}”", from.title)).size(20),
            ui::muted(format!("Now on {} · {} of {} chapters read", s.source_name(from.source), read, from.total_chapters)),
        ]
        .spacing(4),
        space().width(Length::Fill),
        ui::text_input("Search for", &state.query)
            .on_input(|v| Message::Migrate(Msg::Query(v)))
            .on_submit(Message::Migrate(Msg::Search))
            .width(300),
        button(ui::text("Search")).on_press(Message::Migrate(Msg::Search)).style(ui::secondary),
    ]
    .spacing(12)
    .align_y(Alignment::Center);

    let waiting = state.search.waiting();
    let hint = if waiting > 0 {
        format!("Searching your other Sources… {waiting} to go. Pick the match to move to.")
    } else {
        "Pick the match to move to. Not here? Try a shorter or different title.".to_owned()
    };
    let results = search::view(&state.search, s, |id| Message::Migrate(Msg::Pick(id)), state.picked.as_ref().map(|p| p.id), None);

    let mut body = column![container(header).padding([12, 20])];
    if let Some(p) = &state.picked {
        body = body.push(container(confirm(state, s, p)).padding([0, 20]));
    } else {
        body = body.push(container(ui::muted(hint)).padding([0, 20]));
    }
    body.push(scrollable(container(results).padding([8, 20])).height(Length::Fill)).spacing(8).into()
}

fn confirm<'a>(state: &'a State, s: &'a crate::app::Session, p: &'a RunnerManga) -> Element<'a, Message> {
    let src = s.sources.iter().find(|x| x.id == p.source_id);
    let target = row![
        src.map_or_else(|| Element::from(space().width(0)), |x| source_icon(s, &x.icon_url, &x.name, 24.0)),
        ui::text(format!("{} on {}", p.title, s.source_name(p.source_id))).size(16).font(ui::look().semibold),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    let busy = state.busy;
    let go = |label: &'a str, remove: bool, style: fn(&iced::Theme, button::Status) -> button::Style| {
        button(ui::text(label).size(14)).on_press_maybe((!busy).then_some(Message::Migrate(Msg::Go(remove)))).style(style)
    };
    let mut col = column![
        target,
        row![
            checkbox(state.opts.chapters).font(ui::look().font).label("Read chapters & progress").on_toggle(|v| Message::Migrate(Msg::Chapters(v))),
            checkbox(state.opts.categories).font(ui::look().font).label("Categories").on_toggle(|v| Message::Migrate(Msg::Categories(v))),
            checkbox(state.opts.tracking).font(ui::look().font).label("Trackers").on_toggle(|v| Message::Migrate(Msg::Tracking(v))),
        ]
        .spacing(20),
        row![
            go(if busy { "Moving…" } else { "Migrate" }, true, ui::primary),
            go("Copy (keep both)", false, ui::secondary),
            button(ui::text("Cancel").size(14)).on_press_maybe((!busy).then_some(Message::Migrate(Msg::Unpick))).style(ui::ghost),
            ui::muted("Migrate swaps it in your Library. Copy adds the new one and keeps the old one too."),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    ]
    .spacing(12);
    if let Some(e) = &state.error {
        col = col.push(ui::text(format!("Couldn't migrate: {e}")).size(14).color(ui::look().danger));
    }
    ui::card(col).into()
}
