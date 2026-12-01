//! Browse: the Profile's installed Sources, their Popular/Latest lists, and search.

use iced::{
    Alignment, Element, Length, Task,
    widget::{button, column, container, grid, row, scrollable, sensor, space, text, text_input},
};
use inkreel_core::library::MangaDetails;
use inkreel_runner::{Listing, MangaPage, RunnerManga};

use crate::{
    app::{App, CoverKey, Message, RunnerState, Screen, Session, Tab},
    screens::library::cover_view,
    ui,
};

pub struct State {
    pub source: Option<i64>,
    pub listing: Listing,
    pub query: String,
    pub results: Vec<RunnerManga>,
    pub page: u32,
    pub has_next: bool,
    pub loading: bool,
    pub error: Option<String>,
    pub filter: String,
}

impl Default for State {
    fn default() -> Self {
        Self {
            source: None,
            listing: Listing::Popular,
            query: String::new(),
            results: Vec::new(),
            page: 1,
            has_next: false,
            loading: false,
            error: None,
            filter: String::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Msg {
    PickSource(i64),
    Sources,
    Listing(Listing),
    Query(String),
    Search,
    Loaded(u32, Result<MangaPage, String>),
    More,
    Open(i64),
    Filter(String),
}

impl App {
    pub fn update_browse(&mut self, msg: Msg) -> Task<Message> {
        let (Screen::Browse(state), Some(s)) = (&mut self.screen, &mut self.session) else { return Task::none() };
        match msg {
            Msg::Sources => *state = State::default(),
            Msg::Filter(f) => state.filter = f,
            Msg::PickSource(id) => {
                state.source = Some(id);
                state.listing = Listing::Popular;
                return fetch(state, s, 1);
            }
            Msg::Listing(l) => {
                state.listing = l;
                if l != Listing::Search {
                    return fetch(state, s, 1);
                }
                state.results.clear();
            }
            Msg::Query(q) => state.query = q,
            Msg::Search => {
                if !state.query.trim().is_empty() {
                    state.listing = Listing::Search;
                    return fetch(state, s, 1);
                }
            }
            Msg::More => {
                if state.has_next && !state.loading {
                    let next = state.page + 1;
                    return fetch(state, s, next);
                }
            }
            Msg::Loaded(page, result) => {
                if page != state.page {
                    return Task::none();
                }
                state.loading = false;
                match result {
                    Ok(p) => {
                        state.has_next = p.has_next_page;
                        state.results.extend(p.mangas);
                    }
                    Err(e) => state.error = Some(e),
                }
            }
            Msg::Open(runner_id) => {
                let Some(m) = state.results.iter().find(|m| m.id == runner_id) else { return Task::none() };
                let details = MangaDetails {
                    source: m.source_id,
                    url: m.url.clone(),
                    title: m.title.clone(),
                    artist: m.artist.clone(),
                    author: m.author.clone(),
                    description: m.description.clone(),
                    genre: m.genre.clone(),
                    status: m.status,
                    thumbnail_url: m.thumbnail_url.clone(),
                };
                let id = match s.store.upsert_manga(&details) {
                    Ok(id) => id,
                    Err(e) => {
                        self.error(e.to_string());
                        return Task::none();
                    }
                };
                // Reuse the Browse cover for the manga page.
                if let Some(c) = s.covers.get(&CoverKey::Runner(runner_id)).cloned() {
                    s.covers.entry(CoverKey::Manga(id)).or_insert(c);
                }
                let back = std::mem::replace(&mut self.screen, Screen::Browse(State::default()));
                return self.open_manga(id, Some(Box::new(back)));
            }
        }
        Task::none()
    }
}

fn fetch(state: &mut State, s: &Session, page: u32) -> Task<Message> {
    let Some(source) = state.source else { return Task::none() };
    if page == 1 {
        state.results.clear();
    }
    state.page = page;
    state.loading = true;
    state.error = None;
    let runner = s.runner.clone();
    let listing = state.listing;
    let query = state.query.clone();
    Task::perform(
        async move {
            let c = runner.client().await?;
            let q = (listing == Listing::Search).then_some(query.as_str());
            c.browse(source, listing, page, q).await.map_err(|e| e.to_string())
        },
        move |r| Message::Browse(Msg::Loaded(page, r)),
    )
}

pub fn view<'a>(state: &'a State, s: &'a Session) -> Element<'a, Message> {
    match state.source {
        None => sources(state, s),
        Some(id) => listing(state, s, id),
    }
}

fn sources<'a>(state: &'a State, s: &'a Session) -> Element<'a, Message> {
    if s.sources.is_empty() {
        let msg = match &s.runner_state {
            RunnerState::Starting => "Starting Sources…",
            RunnerState::Failed(_) => "Sources couldn't start. Check that Java 21+ is installed.",
            _ => "No Sources installed yet. Add an Extension Repo and install Extensions first.",
        };
        return column![
            ui::empty_state("No Sources", msg),
            container(button("Go to Extensions").on_press(Message::Nav(Tab::Extensions)).style(button::primary))
                .width(Length::Fill)
                .align_x(Alignment::Center)
                .padding(20),
        ]
        .into();
    }
    let f = state.filter.to_lowercase();
    let mut by_lang: Vec<_> = s
        .sources
        .iter()
        .filter(|src| f.is_empty() || src.display_name.to_lowercase().contains(&f))
        .collect();
    by_lang.sort_by(|a, b| a.lang.cmp(&b.lang).then(a.name.cmp(&b.name)));
    let list = column(by_lang.into_iter().map(|src| {
        button(
            row![
                text(&src.name).size(16),
                ui::muted(src.lang.to_uppercase()),
                if src.is_nsfw() { ui::muted("18+") } else { ui::muted("") },
                space().width(Length::Fill),
                ui::muted("Open →"),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .on_press(Message::Browse(Msg::PickSource(src.id)))
        .style(button::text)
        .width(Length::Fill)
        .into()
    }))
    .spacing(2);
    column![
        container(
            row![
                ui::section_title("Sources"),
                space().width(Length::Fill),
                text_input("Filter Sources", &state.filter).on_input(|v| Message::Browse(Msg::Filter(v))).width(260)
            ]
            .align_y(Alignment::Center)
        )
        .padding([12, 20]),
        scrollable(container(list).padding([0, 20])).height(Length::Fill),
    ]
    .into()
}

fn listing<'a>(state: &'a State, s: &'a Session, source: i64) -> Element<'a, Message> {
    let src = s.sources.iter().find(|x| x.id == source);
    let supports_latest = src.is_some_and(|x| x.supports_latest);
    let tab = |label: &'static str, l: Listing| {
        let b = button(text(label).size(14)).on_press(Message::Browse(Msg::Listing(l))).padding([5, 12]);
        if state.listing == l { b.style(button::primary) } else { b.style(button::text) }
    };
    let mut tabs = row![tab("Popular", Listing::Popular)].spacing(4);
    if supports_latest {
        tabs = tabs.push(tab("Latest", Listing::Latest));
    }
    let toolbar = row![
        button("← Sources").on_press(Message::Browse(Msg::Sources)).style(button::text),
        text(src.map(|x| x.display_name.as_str()).unwrap_or("Source")).size(18),
        tabs,
        space().width(Length::Fill),
        text_input("Search this Source", &state.query)
            .on_input(|v| Message::Browse(Msg::Query(v)))
            .on_submit(Message::Browse(Msg::Search))
            .width(280),
        button("Search").on_press(Message::Browse(Msg::Search)).style(button::secondary),
    ]
    .spacing(10)
    .align_y(Alignment::Center);

    let body: Element<'a, Message> = if let Some(e) = &state.error {
        ui::empty_state("Couldn't load this Source", e)
    } else if state.results.is_empty() && state.loading {
        ui::empty_state("Loading…", "")
    } else if state.results.is_empty() {
        ui::empty_state("Nothing found", if state.listing == Listing::Search { "Try another search." } else { "" })
    } else {
        let in_library: std::collections::HashSet<(i64, &str)> =
            s.library.iter().map(|m| (m.source, m.url.as_str())).collect();
        let cards = state.results.iter().map(|m| {
            let key = CoverKey::Runner(m.id);
            let owned = in_library.contains(&(m.source_id, m.url.as_str()));
            let mut c = column![
                container(cover_view(s.cover(key), &m.title)).height(Length::Fill).width(Length::Fill),
                ui::card_title(&m.title),
            ]
            .spacing(6);
            if owned {
                c = c.push(ui::muted("In Library"));
            }
            sensor(button(c).on_press(Message::Browse(Msg::Open(m.id))).padding(0).style(button::text))
                .on_show(move |_| Message::WantCover(key))
                .anticipate(400)
                .into()
        });
        let more = if state.has_next {
            sensor(container(ui::muted(if state.loading { "Loading more…" } else { "" })).padding(20))
                .on_show(|_| Message::Browse(Msg::More))
                .into()
        } else {
            Element::from(space().height(20))
        };
        scrollable(
            column![grid(cards).fluid(170).spacing(14).height(grid::aspect_ratio(2, 3.6)), more]
                .padding(16)
                .align_x(Alignment::Center),
        )
        .height(Length::Fill)
        .into()
    };
    column![container(toolbar).padding([10, 16]), body].into()
}
