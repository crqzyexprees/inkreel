//! The Library: the open Profile's manga, by category, with covers and unread counts.

use iced::{
    Alignment, Element, Length, Task, Theme,
    widget::{button, column, container, grid, image, mouse_area, row, scrollable, sensor, space, stack},
};
use inkreel_core::{Category, LibraryEntry, ProfileStore};

use crate::{
    app::{App, CoverKey, CoverState, Message, Screen, Session},
    library_search::{self, Query, SearchText},
    screens::manga,
    ui,
};

#[derive(Default)]
pub struct State {
    /// `None` = all.
    pub category: Option<i64>,
    pub search: String,
    /// The list of what can be typed in the search box is open.
    pub search_help: bool,
    pub sort: Sort,
    /// Hidden categories are shown for now (until the Profile is closed).
    pub show_hidden: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Title,
    LastRead,
    Unread,
    Added,
}

/// The search box (Ctrl+F focuses it).
pub const SEARCH_ID: &str = "library-search";

/// Profile setting holding the Library filters, like `unread=1,downloaded=-1`.
pub const FILTER_KEY: &str = "library_filter";
/// Profile settings holding the category tab last chosen (a category id, "" = All) and the sort.
pub const CATEGORY_KEY: &str = "library_category";
pub const SORT_KEY: &str = "library_sort";

impl State {
    /// The Library as this Profile last left it: category and sort (the search isn't kept).
    pub fn load(store: &ProfileStore, categories: &[Category]) -> Self {
        let category = store.setting(CATEGORY_KEY).ok().flatten().and_then(|v| v.parse::<i64>().ok());
        let sort = store.setting(SORT_KEY).ok().flatten().and_then(|v| Sort::from_key(&v)).unwrap_or_default();
        let mut state = Self { category, sort, ..Default::default() };
        state.settle(categories);
        state
    }

    /// An open tab that has been deleted or hidden since falls back to All.
    pub fn settle(&mut self, categories: &[Category]) {
        if self.category.is_some_and(|id| !categories.iter().any(|c| c.id == id && (self.show_hidden || !c.hidden))) {
            self.category = None;
        }
    }
}

impl Sort {
    const ALL: [Sort; 4] = [Sort::Title, Sort::LastRead, Sort::Unread, Sort::Added];

    fn key(self) -> &'static str {
        match self {
            Sort::Title => "title",
            Sort::LastRead => "last_read",
            Sort::Unread => "unread",
            Sort::Added => "added",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.key() == key)
    }
}

/// Mihon's Library filters, each ignored, required (✓) or excluded (✕).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    Unread,
    Started,
    Downloaded,
    Bookmarked,
    Completed,
}

impl Filter {
    pub const ALL: [Filter; 5] = [Filter::Unread, Filter::Started, Filter::Downloaded, Filter::Bookmarked, Filter::Completed];

    fn key(self) -> &'static str {
        match self {
            Filter::Unread => "unread",
            Filter::Started => "started",
            Filter::Downloaded => "downloaded",
            Filter::Bookmarked => "bookmarked",
            Filter::Completed => "completed",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Filter::Unread => "Unread",
            Filter::Started => "Started",
            Filter::Downloaded => "Downloaded",
            Filter::Bookmarked => "Bookmarked",
            Filter::Completed => "Completed",
        }
    }

    fn holds(self, m: &LibraryEntry) -> bool {
        match self {
            Filter::Unread => m.unread_chapters > 0,
            Filter::Started => m.started,
            Filter::Downloaded => m.downloaded_chapters > 0,
            Filter::Bookmarked => m.bookmarked_chapters > 0,
            Filter::Completed => m.status == 2,
        }
    }
}

/// Per filter: 0 = ignored, 1 = only manga it holds for, -1 = only manga it doesn't.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Filters([i8; 5]);

impl Filters {
    pub fn load(store: &ProfileStore) -> Self {
        let mut f = Self::default();
        let saved = store.setting(FILTER_KEY).ok().flatten().unwrap_or_default();
        for part in saved.split(',') {
            if let Some((k, v)) = part.split_once('=')
                && let Some(i) = Filter::ALL.iter().position(|x| x.key() == k)
            {
                f.0[i] = v.parse::<i8>().unwrap_or(0).clamp(-1, 1);
            }
        }
        f
    }

    fn save(&self, store: &ProfileStore) {
        let v: Vec<String> =
            Filter::ALL.iter().zip(self.0).filter(|(_, v)| *v != 0).map(|(f, v)| format!("{}={v}", f.key())).collect();
        let _ = store.set_setting(FILTER_KEY, &v.join(","));
    }

    pub fn get(&self, f: Filter) -> i8 {
        self.0[f as usize]
    }

    /// Ignored → ✓ → ✕ → ignored.
    fn cycle(&mut self, f: Filter) {
        let v = &mut self.0[f as usize];
        *v = match *v {
            0 => 1,
            1 => -1,
            _ => 0,
        };
    }

    pub fn active(&self) -> bool {
        self.0.iter().any(|v| *v != 0)
    }

    pub fn matches(&self, m: &LibraryEntry) -> bool {
        Filter::ALL.iter().all(|&f| match self.get(f) {
            1 => f.holds(m),
            -1 => !f.holds(m),
            _ => true,
        })
    }
}

#[derive(Clone, Debug)]
pub enum Msg {
    Filter(Filter),
    ClearFilters,
    Category(Option<i64>),
    Search(String),
    SearchHelp,
    ShowHidden(bool),
    Sort(Sort),
    Open(i64),
    UpdateNow,
}

impl App {
    pub fn update_library(&mut self, msg: Msg) -> Task<Message> {
        let Screen::Library(state) = &mut self.screen else { return Task::none() };
        match msg {
            Msg::Filter(f) => {
                if let Some(s) = &mut self.session {
                    s.library_filters.cycle(f);
                    s.library_filters.save(&s.store);
                }
            }
            Msg::ClearFilters => {
                if let Some(s) = &mut self.session {
                    s.library_filters = Filters::default();
                    s.library_filters.save(&s.store);
                }
            }
            Msg::Category(c) => {
                state.category = c;
                if let Some(s) = &self.session {
                    let _ = s.store.set_setting(CATEGORY_KEY, &c.map(|id| id.to_string()).unwrap_or_default());
                }
            }
            Msg::Search(s) => state.search = s,
            Msg::SearchHelp => state.search_help = !state.search_help,
            Msg::ShowHidden(on) => {
                state.show_hidden = on;
                if let Some(s) = &self.session {
                    state.settle(&s.categories);
                }
            }
            Msg::Sort(sort) => {
                state.sort = sort;
                if let Some(s) = &self.session {
                    let _ = s.store.set_setting(SORT_KEY, sort.key());
                }
            }
            // What's in the Library list opens as itself (a merged manga's Sources are only
            // in it when the person asked to see them).
            Msg::Open(id) => return self.open_manga_own(id, None),
            Msg::UpdateNow => return self.start_library_update(),
        }
        Task::none()
    }

    /// Open a manga's page. A Source of a merged manga in the Library opens the merged manga.
    pub fn open_manga(&mut self, id: i64, back: Option<Box<Screen>>) -> Task<Message> {
        let merged = self.session.as_ref().and_then(|s| s.store.merged_for(id).ok().flatten());
        self.open_manga_own(merged.unwrap_or(id), back)
    }

    /// Open this very manga's page, also when it's a Source of a merged manga.
    pub fn open_manga_own(&mut self, id: i64, back: Option<Box<Screen>>) -> Task<Message> {
        let Some(s) = &self.session else { return Task::none() };
        let Ok(Some(entry)) = s.store.manga(id) else {
            self.error("That manga is no longer here");
            return Task::none();
        };
        let back = back.unwrap_or_else(|| {
            Box::new(std::mem::replace(&mut self.screen, Screen::Library(State::default())))
        });
        let similar_now = entry.source != 0 && crate::similar::auto_load(&s.store);
        self.screen = Screen::Manga(manga::State::new(entry, back, &s.store));
        let mut tasks = vec![self.update_manga(manga::Msg::Refresh(false)), Task::done(Message::WantCover(CoverKey::Manga(id)))];
        // "Load Similar titles when a manga's page opens".
        if similar_now {
            tasks.push(self.update_similar(crate::similar::Msg::Toggle));
        }
        Task::batch(tasks)
    }
}

/// In hidden categories and no others.
fn only_hidden(m: &LibraryEntry, categories: &[Category]) -> bool {
    !m.categories.is_empty() && !categories.iter().any(|c| !c.hidden && m.categories.contains(&c.id))
}

fn visible<'a>(state: &State, show_hidden: bool, s: &'a Session) -> Vec<&'a LibraryEntry> {
    let text = if state.search.trim().is_empty() { &[] } else { s.library_text() };
    list(state, show_hidden, &s.library, text, &s.categories, &s.library_filters)
}

/// The manga to show, in order. `text` goes with `library`, and is only looked at for a search.
fn list<'a>(
    state: &State,
    show_hidden: bool,
    library: &'a [LibraryEntry],
    text: &[SearchText],
    categories: &[Category],
    filters: &Filters,
) -> Vec<&'a LibraryEntry> {
    let query = Query::parse(&state.search);
    let mut list: Vec<(&LibraryEntry, bool)> = library
        .iter()
        .enumerate()
        .filter(|(_, m)| state.category.is_none_or(|c| m.categories.contains(&c)))
        .filter(|(_, m)| show_hidden || !only_hidden(m, categories))
        .filter(|(_, m)| filters.matches(m))
        .filter(|(i, _)| query.is_empty() || text.get(*i).is_some_and(|t| query.matches(t)))
        .map(|(i, m)| (m, text.get(i).is_some_and(|t| query.in_title(t))))
        .collect();
    match state.sort {
        Sort::Title => {}
        Sort::LastRead => list.sort_by_key(|(m, _)| std::cmp::Reverse(m.last_read)),
        Sort::Unread => list.sort_by_key(|(m, _)| std::cmp::Reverse(m.unread_chapters)),
        Sort::Added => list.sort_by_key(|(m, _)| std::cmp::Reverse(m.date_added)),
    }
    list.sort_by_key(|(_, in_title)| !in_title);
    list.into_iter().map(|(m, _)| m).collect()
}

/// What can be typed in the search box.
fn search_help<'a>() -> Element<'a, Message> {
    let lines = library_search::HELP
        .iter()
        .map(|(typed, means)| row![ui::text(*typed).size(13).width(170), ui::muted(*means).size(13).width(Length::Fill)].spacing(12).into());
    ui::card(column(lines).spacing(6)).width(Length::Fill).into()
}

pub fn view<'a>(state: &'a State, s: &'a Session, fx: &'a crate::fx::Fx) -> Element<'a, Message> {
    // Counts follow the filters (not the search), so they show where the unread etc. are.
    let shown: Vec<&LibraryEntry> = s
        .library
        .iter()
        .filter(|m| s.library_filters.matches(m) && (state.show_hidden || !only_hidden(m, &s.categories)))
        .collect();
    let mut tabs = row![category_button("All".into(), None, state.category, shown.len())].spacing(6);
    for c in s.categories.iter().filter(|c| state.show_hidden || !c.hidden) {
        let count = shown.iter().filter(|m| m.categories.contains(&c.id)).count();
        tabs = tabs.push(category_button(c.name.trim().to_owned(), Some(c.id), state.category, count));
    }
    let sort_btn = |label: &'static str, sort: Sort| {
        button(ui::text(label).size(13)).on_press(Message::Library(Msg::Sort(sort))).padding([5, 12]).style(ui::chip(state.sort == sort))
    };
    let header = row![
        ui::heading("Library"),
        space().width(Length::Fill),
        ui::text_input("Search Library", &state.search).id(SEARCH_ID).on_input(|v| Message::Library(Msg::Search(v))).width(260),
        button(ui::text("?").size(13)).on_press(Message::Library(Msg::SearchHelp)).padding([8, 12]).style(ui::chip(state.search_help)),
        button(ui::text(if s.update.progress.is_some() { "Cancel check" } else { "Check for new chapters" }).size(13))
            .on_press(if s.update.progress.is_some() {
                Message::Update(crate::update::Msg::Cancel)
            } else {
                Message::Library(Msg::UpdateNow)
            })
            .style(ui::secondary)
            .padding([8, 14]),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    let filters = row![
        scrollable(tabs).direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::new().width(3).scroller_width(3))).width(Length::Fill),
        ui::muted("Sort"),
        sort_btn("A–Z", Sort::Title),
        sort_btn("Last read", Sort::LastRead),
        sort_btn("Unread", Sort::Unread),
        sort_btn("Added", Sort::Added),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    let mut filter_row = row![ui::muted("Show")].spacing(6).align_y(Alignment::Center);
    for f in Filter::ALL {
        filter_row = filter_row.push(filter_chip(f, s.library_filters.get(f)));
    }
    if s.categories.iter().any(|c| c.hidden) {
        filter_row = filter_row.push(
            button(ui::text("Hidden").size(13))
                .on_press(Message::Library(Msg::ShowHidden(!state.show_hidden)))
                .padding([4, 10])
                .style(ui::chip(state.show_hidden)),
        );
    }
    if s.library_filters.active() {
        filter_row = filter_row.push(
            button(ui::text("Clear").size(13)).on_press(Message::Library(Msg::ClearFilters)).padding([4, 10]).style(ui::ghost),
        );
    }

    // What Library Update couldn't do: failing manga, and manga it can't check at all.
    let mut notices = column![].spacing(6);
    let failing = s.failing().len();
    if failing > 0 {
        let label = if failing == 1 { "1 manga is failing to update".to_owned() } else { format!("{failing} manga are failing to update") };
        notices = notices.push(notice(ui::look().danger, label, Message::Failures(crate::screens::update_failures::Msg::Show)));
    }
    let unchecked = s.unchecked_missing_extension();
    if unchecked > 0 {
        let label = if unchecked == 1 {
            "1 manga wasn't checked: its Extension isn't installed".to_owned()
        } else {
            format!("{unchecked} manga weren't checked: their Extensions aren't installed")
        };
        notices = notices.push(notice(ui::look().warning, label, Message::Nav(crate::app::Tab::Extensions)));
    }

    let items = visible(state, state.show_hidden, s);
    let body: Element<'a, Message> = if s.library.is_empty() {
        ui::empty_state(
            "Your Library is empty",
            "Find manga in Browse, or restore a phone Backup in Settings.",
        )
    } else if items.is_empty() && !visible(state, true, s).is_empty() {
        ui::empty_state("Nothing here", "Only manga in hidden categories match. Turn on \"Hidden\" above to see them.")
    } else if items.is_empty() {
        ui::empty_state("Nothing here", "No manga match this category, search or filters.")
    } else {
        let cards = items.into_iter().map(|m| {
            let failing = s.failure(m.id).is_some();
            cover_card(s, fx, m, failing, Message::Library(Msg::Open(m.id)))
        });
        scrollable(container(grid(cards).fluid(170).spacing(18).height(grid::aspect_ratio(2, 3.7))).padding([8, 32]))
            .height(Length::Fill)
            .into()
    };
    let help = state.search_help.then(search_help);
    column![column![notices, header, help, filters, filter_row].spacing(12).padding(iced::Padding { top: 20.0, right: 32.0, bottom: 12.0, left: 32.0 }), body]
        .height(Length::Fill)
        .into()
}

/// A one-line notice at the top of the Library (a coloured dot, the text, "Show →").
fn notice<'a>(color: iced::Color, label: String, on_press: Message) -> Element<'a, Message> {
    let dot = container(space()).width(8).height(8).style(move |_: &Theme| container::Style {
        background: Some(color.into()),
        border: iced::Border { radius: 999.0.into(), ..Default::default() },
        ..Default::default()
    });
    button(row![dot, ui::text(label).size(14), space().width(Length::Fill), ui::text("Show →").size(13).color(ui::look().text_dim)].spacing(10).align_y(Alignment::Center))
        .on_press(on_press)
        .width(Length::Fill)
        .padding([8, 14])
        .style(move |t: &Theme, st| {
            let mut b = ui::secondary(t, st);
            b.border.color = color.scale_alpha(0.45);
            b.background = Some(color.scale_alpha(if matches!(st, button::Status::Hovered) { 0.16 } else { 0.08 }).into());
            b.text_color = ui::look().text;
            b
        })
        .into()
}

/// Plain = ignored, ✓ = only these, ✕ = all but these (click to cycle), like Browse filters.
fn filter_chip<'a>(f: Filter, v: i8) -> Element<'a, Message> {
    let b = match v {
        1 => button(ui::text(format!("✓ {}", f.label())).size(13)).style(ui::chip(true)),
        -1 => button(ui::text(format!("✕ {}", f.label())).size(13)).style(ui::chip_excluded),
        _ => button(ui::text(f.label()).size(13)).style(ui::chip(false)),
    };
    b.on_press(Message::Library(Msg::Filter(f))).padding([4, 10]).into()
}

fn category_button<'a>(label: String, id: Option<i64>, active: Option<i64>, count: usize) -> Element<'a, Message> {
    button(row![ui::text(label).size(13), ui::text(count.to_string()).size(12).color(ui::look().text_dim)].spacing(8))
        .on_press(Message::Library(Msg::Category(id)))
        .padding([5, 12])
        .style(ui::chip(id == active))
        .into()
}

/// A cover with its title; grows a little under the pointer and fades in when it loads.
/// `failing` adds a warning mark (the manga's Library Updates are failing).
pub fn cover_card<'a>(s: &'a Session, fx: &'a crate::fx::Fx, m: &'a LibraryEntry, failing: bool, on_press: Message) -> Element<'a, Message> {
    let key = CoverKey::Manga(m.id);
    let zoom = fx.zoom(key, iced::time::Instant::now());
    let mut layers = stack![cover_image(s.cover(key), &m.title, zoom)];
    if m.unread_chapters > 0 {
        layers = layers.push(container(ui::badge(m.unread_chapters.to_string())).padding(8));
    }
    if failing {
        layers = layers.push(container(warning_mark()).width(Length::Fill).align_x(Alignment::End).padding(8));
    }
    let body = column![
        container(layers).height(Length::Fill).width(Length::Fill),
        ui::card_title(&m.title),
    ]
    .spacing(8);
    sensor(
        mouse_area(button(body).on_press(on_press).padding(0).style(ui::bare))
            .on_enter(Message::Hover(key, true))
            .on_exit(Message::Hover(key, false)),
    )
    .key(key).on_show(move |_| Message::WantCover(key))
    .anticipate(400)
    .into()
}

/// A small round "!" in the danger colour: this manga is failing to update.
fn warning_mark<'a>() -> Element<'a, Message> {
    container(ui::text("!").size(13).font(ui::look().bold).color(iced::Color::WHITE))
        .width(22)
        .height(22)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(|_: &Theme| container::Style {
            background: Some(ui::look().danger.into()),
            border: iced::Border { radius: 999.0.into(), width: 2.0, color: ui::look().bg },
            shadow: iced::Shadow { color: ui::shadow(0.4), offset: iced::Vector::new(0.0, 2.0), blur_radius: 6.0 },
            ..Default::default()
        })
        .into()
}

pub fn cover_view<'a>(state: Option<&CoverState>, title: &str) -> Element<'a, Message> {
    cover_image(state, title, 1.0)
}

/// A rounded cover: fades in after loading, `zoom` > 1 enlarges the picture inside its frame.
pub fn cover_image<'a>(state: Option<&CoverState>, title: &str, zoom: f32) -> Element<'a, Message> {
    let frame = move |hovered: bool| {
        move |_: &Theme| container::Style {
            background: Some(ui::look().surface_hi.into()),
            border: iced::Border { radius: ui::look().cover_radius.into(), width: 1.0, color: if hovered { ui::look().accent.scale_alpha(0.7) } else { ui::look().border } },
            shadow: iced::Shadow {
                color: ui::shadow(if hovered { 0.55 } else { 0.35 }),
                offset: iced::Vector::new(0.0, if hovered { 10.0 } else { 4.0 }),
                blur_radius: if hovered { 24.0 } else { 12.0 },
            },
            ..Default::default()
        }
    };
    let hovered = zoom > 1.01;
    match state {
        Some(CoverState::Ready(h, loaded)) => {
            let opacity = crate::fx::cover_opacity(*loaded, iced::time::Instant::now());
            container(
                image(h.clone())
                    .content_fit(iced::ContentFit::Cover)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .opacity(opacity)
                    .scale(zoom)
                    .border_radius(ui::look().cover_radius - ui::look().cover_edge),
            )
            .padding(ui::look().cover_edge)
            .style(frame(hovered))
            .clip(true)
            .into()
        }
        other => {
            let label = if matches!(other, Some(CoverState::Failed(_))) {
                title.chars().take(40).collect::<String>()
            } else {
                String::new()
            };
            container(ui::text(label).size(13).color(ui::look().text_dim).align_x(Alignment::Center))
                .width(Length::Fill)
                .height(Length::Fill)
                .padding(10)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .style(frame(hovered))
                .into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library() -> (Vec<LibraryEntry>, Vec<Category>) {
        let cat = |id, name: &str, hidden| Category { id, name: name.into(), sort: id, hidden };
        let m = |id, title: &str, description: &str, categories: &[i64]| LibraryEntry {
            id,
            title: title.into(),
            source_title: title.into(),
            description: Some(description.into()),
            categories: categories.to_vec(),
            ..Default::default()
        };
        (
            vec![
                m(1, "Apple", "about a pear", &[]),
                m(2, "Both", "", &[10, 20]),
                m(3, "Only hidden", "a pear too", &[20]),
                m(4, "Pear", "", &[10]),
                m(5, "Two hidden", "", &[20, 30]),
            ],
            vec![cat(10, "Shown", false), cat(20, "Hidden", true), cat(30, "Hidden too", true)],
        )
    }

    fn ids(state: &State, library: &[LibraryEntry], categories: &[Category]) -> Vec<i64> {
        let text: Vec<SearchText> = library.iter().map(|m| SearchText::new(m, "")).collect();
        list(state, state.show_hidden, library, &text, categories, &Filters::default()).into_iter().map(|m| m.id).collect()
    }

    #[test]
    fn hidden_categories_leave_the_library_until_shown() {
        let (library, mut cats) = library();
        let mut state = State::default();
        assert_eq!(ids(&state, &library, &cats), [1, 2, 4]);
        state.search = "hidden".into();
        assert!(ids(&state, &library, &cats).is_empty());
        state.show_hidden = true;
        assert_eq!(ids(&state, &library, &cats), [3, 5]);
        state.search.clear();
        assert_eq!(ids(&state, &library, &cats), [1, 2, 3, 4, 5]);
        state.category = Some(20);
        assert_eq!(ids(&state, &library, &cats), [2, 3, 5]);
        // Turning it off again, or hiding or deleting the open tab, goes back to All.
        state.show_hidden = false;
        state.settle(&cats);
        assert_eq!(state.category, None);
        state.category = Some(10);
        state.settle(&cats);
        assert_eq!(state.category, Some(10));
        cats[0].hidden = true;
        state.settle(&cats);
        assert_eq!(state.category, None);
        state.category = Some(99);
        state.settle(&cats);
        assert_eq!(state.category, None);
    }

    #[test]
    fn title_matches_come_first_in_the_chosen_order() {
        let (library, cats) = library();
        let state = State { search: "pear".into(), show_hidden: true, ..Default::default() };
        assert_eq!(ids(&state, &library, &cats), [4, 1, 3]);
    }
}
