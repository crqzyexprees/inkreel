//! Browse: the Profile's installed Sources, their Popular/Latest lists, and search.

use iced::{
    Alignment, Element, Length, Task,
    widget::{button, column, container, grid, image, pick_list, row, scrollable, sensor, space, text},
};
use inkreel_core::library::MangaDetails;
use inkreel_runner::{Listing, MangaPage, RunnerManga};

use crate::{
    app::{App, CoverKey, CoverState, Message, RunnerState, Screen, Session, Tab, icon_key},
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
    /// "Search all sources": the box, and the results once searched.
    pub global_query: String,
    pub global: Option<crate::screens::search::Global>,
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
            global_query: String::new(),
            global: None,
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
    Lang(LangChoice),
    GlobalQuery(String),
    GlobalSearch,
    CloseGlobal,
    OpenFound(i64),
}

/// Profile setting: the language Browse and Extensions show ("" = all).
pub const LANG_KEY: &str = "source_lang";

/// A language in the Browse / Extensions dropdown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LangChoice(pub String);

impl std::fmt::Display for LangChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.0.is_empty() { f.write_str("All languages") } else { f.write_str(&lang_name(&self.0)) }
    }
}

/// The dropdown's choices: all languages, then the given codes by name (English first).
pub fn lang_choices<'a>(codes: impl Iterator<Item = &'a str>) -> Vec<LangChoice> {
    let mut v: Vec<String> = codes.filter(|c| !is_multi(c)).map(str::to_owned).collect::<std::collections::HashSet<_>>().into_iter().collect();
    v.sort_by_key(|c| (c != "en", lang_name(c)));
    std::iter::once(LangChoice(String::new())).chain(v.into_iter().map(LangChoice)).collect()
}

/// Sources/Extensions that cover many languages ("all", "multi").
pub fn is_multi(code: &str) -> bool {
    matches!(code, "all" | "multi" | "localsourcelang")
}

/// Whether something in language `code` shows when `chosen` is selected ("" = everything).
pub fn lang_matches(code: &str, chosen: &str) -> bool {
    chosen.is_empty() || code == chosen || is_multi(code)
}

/// A readable language name for a Mihon language code.
pub fn lang_name(code: &str) -> String {
    let name = match code {
        "all" | "multi" => "Multiple languages",
        "localsourcelang" => "Local",
        "en" => "English",
        "es" => "Spanish",
        "es-419" => "Spanish (Latin America)",
        "pt" => "Portuguese",
        "pt-BR" => "Portuguese (Brazil)",
        "fr" => "French",
        "de" => "German",
        "it" => "Italian",
        "ja" => "Japanese",
        "ko" => "Korean",
        "zh" => "Chinese",
        "zh-Hans" => "Chinese (Simplified)",
        "zh-Hant" => "Chinese (Traditional)",
        "ru" => "Russian",
        "uk" => "Ukrainian",
        "pl" => "Polish",
        "cs" => "Czech",
        "tr" => "Turkish",
        "ar" => "Arabic",
        "fa" => "Persian",
        "he" => "Hebrew",
        "hi" => "Hindi",
        "bn" => "Bengali",
        "id" => "Indonesian",
        "ms" => "Malay",
        "vi" => "Vietnamese",
        "th" => "Thai",
        "fil" | "tl" => "Filipino",
        "nl" => "Dutch",
        "sv" => "Swedish",
        "da" => "Danish",
        "no" | "nb" => "Norwegian",
        "fi" => "Finnish",
        "hu" => "Hungarian",
        "ro" => "Romanian",
        "el" => "Greek",
        "bg" => "Bulgarian",
        "ca" => "Catalan",
        "my" => "Burmese",
        "mn" => "Mongolian",
        other => return other.to_uppercase(),
    };
    name.to_owned()
}

/// A Source / Extension icon, or its first letter while it loads.
pub fn source_icon<'a>(s: &'a Session, url: &str, name: &str, size: f32) -> Element<'a, Message> {
    let key = icon_key(url);
    let inner: Element<'a, Message> = match s.cover(key) {
        Some(CoverState::Ready(h, _)) => image(h.clone()).width(size).height(size).border_radius(size * 0.22).into(),
        _ => container(text(name.chars().next().unwrap_or('?').to_uppercase().to_string()).size(size * 0.45).font(ui::SEMIBOLD))
            .width(size)
            .height(size)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(move |_| container::Style {
                background: Some(ui::SURFACE_HI.into()),
                text_color: Some(ui::TEXT_DIM),
                border: iced::Border { radius: (size * 0.22).into(), ..Default::default() },
                ..Default::default()
            })
            .into(),
    };
    if url.is_empty() {
        return inner;
    }
    sensor(inner).key(key).on_show(move |_| Message::WantCover(key)).anticipate(300).into()
}

impl App {
    pub fn update_browse(&mut self, msg: Msg) -> Task<Message> {
        let (Screen::Browse(state), Some(s)) = (&mut self.screen, &mut self.session) else { return Task::none() };
        match msg {
            Msg::Sources => {
                // Back from a Source to the list, keeping any search-all results.
                let (gq, g) = (std::mem::take(&mut state.global_query), state.global.take());
                *state = State { global_query: gq, global: g, ..State::default() };
            }
            Msg::GlobalQuery(q) => state.global_query = q,
            Msg::GlobalSearch => {
                if state.global_query.trim().is_empty() {
                    state.global = None;
                    return Task::none();
                }
                let g = state.global.get_or_insert_with(Default::default);
                return g.start(s, &state.global_query, None);
            }
            Msg::CloseGlobal => {
                state.global = None;
                state.global_query.clear();
            }
            Msg::OpenFound(runner_id) => {
                let Some(m) = state.global.as_ref().and_then(|g| g.manga(runner_id)).cloned() else { return Task::none() };
                return self.open_found(m);
            }
            Msg::Filter(f) => state.filter = f,
            Msg::Lang(LangChoice(l)) => {
                let _ = s.store.set_setting(LANG_KEY, &l);
                s.source_lang = l;
            }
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
                let Some(m) = state.results.iter().find(|m| m.id == runner_id).cloned() else { return Task::none() };
                return self.open_found(m);
            }
        }
        Task::none()
    }

    /// Open a manga from Browse results on its page (stored, not yet in the Library).
    fn open_found(&mut self, m: RunnerManga) -> Task<Message> {
        let Some(s) = &mut self.session else { return Task::none() };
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
        if let Some(c) = s.covers.get(&CoverKey::Runner(m.id)).cloned() {
            s.covers.entry(CoverKey::Manga(id)).or_insert(c);
        }
        let back = std::mem::replace(&mut self.screen, Screen::Browse(State::default()));
        self.open_manga(id, Some(Box::new(back)))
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
            container(button("Go to Extensions").on_press(Message::Nav(Tab::Extensions)).style(ui::primary))
                .width(Length::Fill)
                .align_x(Alignment::Center)
                .padding(20),
        ]
        .into();
    }
    let f = state.filter.to_lowercase();
    let chosen = s.source_lang.as_str();
    // One row per Source name (MangaDex has dozens of languages), in the chosen language.
    let mut groups: std::collections::BTreeMap<String, Vec<&inkreel_runner::SourceInfo>> = Default::default();
    for src in s.sources.iter().filter(|x| lang_matches(&x.lang, chosen)) {
        if f.is_empty() || src.name.to_lowercase().contains(&f) {
            groups.entry(src.name.to_lowercase()).or_default().push(src);
        }
    }
    let rows = groups.into_values().map(|mut variants| -> Element<'a, Message> {
        // The chosen language first, then multi-language, then the rest by name.
        variants.sort_by_key(|v| (v.lang != chosen, !is_multi(&v.lang), lang_name(&v.lang)));
        let main = variants[0];
        let mut chips = row![].spacing(4).align_y(Alignment::Center);
        if variants.len() > 1 {
            for v in variants.iter().take(8) {
                chips = chips.push(
                    button(text(if is_multi(&v.lang) { "All".to_owned() } else { v.lang.to_uppercase() }).size(11))
                        .on_press(Message::Browse(Msg::PickSource(v.id)))
                        .padding([2, 8])
                        .style(ui::chip(false)),
                );
            }
            if variants.len() > 8 {
                chips = chips.push(ui::muted(format!("+{} more", variants.len() - 8)).size(12));
            }
        } else if chosen.is_empty() || is_multi(&main.lang) {
            chips = chips.push(ui::muted(lang_name(&main.lang)).size(12));
        }
        let mut name_row = row![text(&main.name).size(16)].spacing(8).align_y(Alignment::Center);
        if variants.iter().any(|v| v.is_nsfw()) {
            name_row = name_row.push(ui::badge("18+".into()));
        }
        button(
            row![
                source_icon(s, &main.icon_url, &main.name, 40.0),
                column![name_row, chips].spacing(4),
                space().width(Length::Fill),
                ui::muted("Open →"),
            ]
            .spacing(14)
            .align_y(Alignment::Center),
        )
        .on_press(Message::Browse(Msg::PickSource(main.id)))
        .padding([8, 10])
        .style(ui::ghost)
        .width(Length::Fill)
        .into()
    });
    let mut list = column(rows).spacing(2);
    if !chosen.is_empty() && !s.sources.iter().any(|x| lang_matches(&x.lang, chosen)) {
        list = list.push(ui::muted("No installed Sources in this language. Pick another language, or install one in Extensions."));
    }
    let choices = lang_choices(s.sources.iter().map(|x| x.lang.as_str()));
    let search_all = row![
        ui::text_input("Search all sources for a title…", &state.global_query)
            .on_input(|v| Message::Browse(Msg::GlobalQuery(v)))
            .on_submit(Message::Browse(Msg::GlobalSearch))
            .size(16)
            .padding([9, 14]),
        button("Search all").on_press(Message::Browse(Msg::GlobalSearch)).style(ui::primary),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    let below: Element<'a, Message> = match &state.global {
        Some(g) => {
            let waiting = g.waiting();
            let found = g.rows.iter().filter(|r| matches!(&r.status, crate::screens::search::Status::Done(m) if !m.is_empty())).count();
            column![
                row![
                    text(format!("Results for “{}”", g.query)).size(18),
                    ui::muted(if waiting > 0 { format!("{found} Sources with matches · {waiting} still searching") } else { format!("{found} of {} Sources have matches", g.rows.len()) }),
                    space().width(Length::Fill),
                    button("× Back to Sources").on_press(Message::Browse(Msg::CloseGlobal)).style(ui::ghost),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
                crate::screens::search::view(g, s, |id| Message::Browse(Msg::OpenFound(id)), None),
            ]
            .spacing(10)
            .into()
        }
        None => list.into(),
    };
    column![
        container(search_all).padding(iced::Padding { top: 14.0, right: 20.0, bottom: 0.0, left: 20.0 }),
        container(
            row![
                ui::section_title(if state.global.is_some() { "Search" } else { "Sources" }),
                space().width(Length::Fill),
                pick_list(choices, Some(LangChoice(s.source_lang.clone())), |l| Message::Browse(Msg::Lang(l)))
                    .style(ui::select)
                    .text_size(14),
                ui::text_input("Filter Sources", &state.filter).on_input(|v| Message::Browse(Msg::Filter(v))).width(240)
            ]
            .spacing(10)
            .align_y(Alignment::Center)
        )
        .padding([12, 20]),
        scrollable(container(below).padding([0, 20])).height(Length::Fill),
    ]
    .into()
}

fn listing<'a>(state: &'a State, s: &'a Session, source: i64) -> Element<'a, Message> {
    let src = s.sources.iter().find(|x| x.id == source);
    let supports_latest = src.is_some_and(|x| x.supports_latest);
    let tab = |label: &'static str, l: Listing| {
        let b = button(text(label).size(14)).on_press(Message::Browse(Msg::Listing(l))).padding([5, 12]);
        if state.listing == l { b.style(ui::primary) } else { b.style(ui::ghost) }
    };
    let mut tabs = row![tab("Popular", Listing::Popular)].spacing(4);
    if supports_latest {
        tabs = tabs.push(tab("Latest", Listing::Latest));
    }
    let toolbar = row![
        button("← Sources").on_press(Message::Browse(Msg::Sources)).style(ui::ghost),
        src.map_or_else(|| Element::from(space().width(0)), |x| source_icon(s, &x.icon_url, &x.name, 30.0)),
        text(src.map(|x| x.name.as_str()).unwrap_or("Source")).size(18),
        ui::muted(src.map(|x| lang_name(&x.lang)).unwrap_or_default()),
        tabs,
        space().width(Length::Fill),
        ui::text_input("Search this Source", &state.query)
            .on_input(|v| Message::Browse(Msg::Query(v)))
            .on_submit(Message::Browse(Msg::Search))
            .width(280),
        button("Search").on_press(Message::Browse(Msg::Search)).style(ui::secondary),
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
            sensor(button(c).on_press(Message::Browse(Msg::Open(m.id))).padding(0).style(ui::ghost))
                .key(key).on_show(move |_| Message::WantCover(key))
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
