//! The Library: the open Profile's manga, by category, with covers and unread counts.

use iced::{
    Alignment, Element, Length, Task, Theme,
    widget::{button, column, container, grid, image, mouse_area, row, scrollable, sensor, space, stack, text},
};
use inkreel_core::{LibraryEntry, ProfileStore};

use crate::{
    app::{App, CoverKey, CoverState, Message, Screen, Session},
    screens::manga,
    ui,
};

#[derive(Default)]
pub struct State {
    /// `None` = all.
    pub category: Option<i64>,
    pub search: String,
    pub sort: Sort,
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
            Msg::Category(c) => state.category = c,
            Msg::Search(s) => state.search = s,
            Msg::Sort(s) => state.sort = s,
            Msg::Open(id) => return self.open_manga(id, None),
            Msg::UpdateNow => return self.start_library_update(),
        }
        Task::none()
    }

    pub fn open_manga(&mut self, id: i64, back: Option<Box<Screen>>) -> Task<Message> {
        let Some(s) = &self.session else { return Task::none() };
        let Ok(Some(entry)) = s.store.manga(id) else {
            self.error("That manga is no longer here");
            return Task::none();
        };
        let back = back.unwrap_or_else(|| {
            Box::new(std::mem::replace(&mut self.screen, Screen::Library(State::default())))
        });
        self.screen = Screen::Manga(manga::State::new(entry, back, &s.store));
        Task::batch([self.update_manga(manga::Msg::Refresh(false)), Task::done(Message::WantCover(CoverKey::Manga(id)))])
    }
}

fn visible<'a>(state: &State, s: &'a Session) -> Vec<&'a LibraryEntry> {
    let q = state.search.to_lowercase();
    let mut list: Vec<&LibraryEntry> = s
        .library
        .iter()
        .filter(|m| state.category.is_none_or(|c| m.categories.contains(&c)))
        .filter(|m| s.library_filters.matches(m))
        .filter(|m| q.is_empty() || m.title.to_lowercase().contains(&q))
        .collect();
    match state.sort {
        Sort::Title => {}
        Sort::LastRead => list.sort_by_key(|m| std::cmp::Reverse(m.last_read)),
        Sort::Unread => list.sort_by_key(|m| std::cmp::Reverse(m.unread_chapters)),
        Sort::Added => list.sort_by_key(|m| std::cmp::Reverse(m.date_added)),
    }
    list
}

pub fn view<'a>(state: &'a State, s: &'a Session, fx: &'a crate::fx::Fx) -> Element<'a, Message> {
    // Counts follow the filters (not the search), so they show where the unread etc. are.
    let shown: Vec<&LibraryEntry> = s.library.iter().filter(|m| s.library_filters.matches(m)).collect();
    let mut tabs = row![category_button("All".into(), None, state.category, shown.len())].spacing(6);
    for c in &s.categories {
        let count = shown.iter().filter(|m| m.categories.contains(&c.id)).count();
        tabs = tabs.push(category_button(c.name.trim().to_owned(), Some(c.id), state.category, count));
    }
    let sort_btn = |label: &'static str, sort: Sort| {
        button(text(label).size(13)).on_press(Message::Library(Msg::Sort(sort))).padding([5, 12]).style(ui::chip(state.sort == sort))
    };
    let header = row![
        ui::heading("Library"),
        space().width(Length::Fill),
        ui::text_input("Search Library", &state.search).id(SEARCH_ID).on_input(|v| Message::Library(Msg::Search(v))).width(260),
        button(text(if s.update.progress.is_some() { "Cancel check" } else { "Check for new chapters" }).size(13))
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
    if s.library_filters.active() {
        filter_row = filter_row.push(
            button(text("Clear").size(13)).on_press(Message::Library(Msg::ClearFilters)).padding([4, 10]).style(ui::ghost),
        );
    }

    let items = visible(state, s);
    let body: Element<'a, Message> = if s.library.is_empty() {
        ui::empty_state(
            "Your Library is empty",
            "Find manga in Browse, or restore a phone Backup in Settings.",
        )
    } else if items.is_empty() {
        ui::empty_state("Nothing here", "No manga match this category, search or filters.")
    } else {
        let cards = items.into_iter().map(|m| cover_card(s, fx, m, Message::Library(Msg::Open(m.id))));
        scrollable(container(grid(cards).fluid(170).spacing(18).height(grid::aspect_ratio(2, 3.7))).padding([8, 32]))
            .height(Length::Fill)
            .into()
    };
    column![column![header, filters, filter_row].spacing(12).padding(iced::Padding { top: 28.0, right: 32.0, bottom: 12.0, left: 32.0 }), body]
        .height(Length::Fill)
        .into()
}

/// Plain = ignored, ✓ = only these, ✕ = all but these (click to cycle), like Browse filters.
fn filter_chip<'a>(f: Filter, v: i8) -> Element<'a, Message> {
    let b = match v {
        1 => button(text(format!("✓ {}", f.label())).size(13)).style(ui::chip(true)),
        -1 => button(text(format!("✕ {}", f.label())).size(13)).style(ui::chip_excluded),
        _ => button(text(f.label()).size(13)).style(ui::chip(false)),
    };
    b.on_press(Message::Library(Msg::Filter(f))).padding([4, 10]).into()
}

fn category_button<'a>(label: String, id: Option<i64>, active: Option<i64>, count: usize) -> Element<'a, Message> {
    button(row![text(label).size(13), text(count.to_string()).size(12).color(ui::TEXT_DIM)].spacing(8))
        .on_press(Message::Library(Msg::Category(id)))
        .padding([5, 12])
        .style(ui::chip(id == active))
        .into()
}

/// A cover with its title; grows a little under the pointer and fades in when it loads.
pub fn cover_card<'a>(s: &'a Session, fx: &'a crate::fx::Fx, m: &'a LibraryEntry, on_press: Message) -> Element<'a, Message> {
    let key = CoverKey::Manga(m.id);
    let zoom = fx.zoom(key, iced::time::Instant::now());
    let mut layers = stack![cover_image(s.cover(key), &m.title, zoom)];
    if m.unread_chapters > 0 {
        layers = layers.push(container(ui::badge(m.unread_chapters.to_string())).padding(8));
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

pub fn cover_view<'a>(state: Option<&CoverState>, title: &str) -> Element<'a, Message> {
    cover_image(state, title, 1.0)
}

/// A rounded cover: fades in after loading, `zoom` > 1 enlarges the picture inside its frame.
pub fn cover_image<'a>(state: Option<&CoverState>, title: &str, zoom: f32) -> Element<'a, Message> {
    let frame = move |hovered: bool| {
        move |_: &Theme| container::Style {
            background: Some(ui::SURFACE_HI.into()),
            border: iced::Border { radius: 12.0.into(), width: 1.0, color: if hovered { ui::ACCENT.scale_alpha(0.7) } else { ui::BORDER } },
            shadow: iced::Shadow {
                color: iced::Color::BLACK.scale_alpha(if hovered { 0.55 } else { 0.35 }),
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
                    .border_radius(12.0),
            )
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
            container(text(label).size(13).color(ui::TEXT_DIM).align_x(Alignment::Center))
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
