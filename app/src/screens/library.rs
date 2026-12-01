//! The Library: the open Profile's manga, by category, with covers and unread counts.

use iced::{
    Alignment, Element, Length, Task, Theme,
    widget::{button, column, container, grid, image, row, scrollable, sensor, space, stack, text, text_input},
};
use inkreel_core::LibraryEntry;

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

#[derive(Clone, Debug)]
pub enum Msg {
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

pub fn view<'a>(state: &'a State, s: &'a Session) -> Element<'a, Message> {
    let mut tabs = row![category_button("All".into(), None, state.category, s.library.len())].spacing(4);
    for c in &s.categories {
        let count = s.library.iter().filter(|m| m.categories.contains(&c.id)).count();
        tabs = tabs.push(category_button(c.name.trim().to_owned(), Some(c.id), state.category, count));
    }
    let sort_btn = |label: &'static str, sort: Sort| {
        let b = button(text(label).size(13)).on_press(Message::Library(Msg::Sort(sort))).padding([4, 8]);
        if state.sort == sort { b.style(button::secondary) } else { b.style(button::text) }
    };
    let toolbar = row![
        scrollable(tabs).direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::new().width(4).scroller_width(4))).width(Length::Fill),
        text_input("Search Library", &state.search).on_input(|v| Message::Library(Msg::Search(v))).width(220),
        sort_btn("A–Z", Sort::Title),
        sort_btn("Last read", Sort::LastRead),
        sort_btn("Unread", Sort::Unread),
        sort_btn("Added", Sort::Added),
        button(text("Check for new chapters").size(13))
            .on_press_maybe(s.update.progress.is_none().then_some(Message::Library(Msg::UpdateNow)))
            .style(button::secondary)
            .padding([4, 10]),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let items = visible(state, s);
    let body: Element<'a, Message> = if s.library.is_empty() {
        ui::empty_state(
            "Your Library is empty",
            "Find manga in Browse, or restore a phone Backup in Settings.",
        )
    } else if items.is_empty() {
        ui::empty_state("Nothing here", "No manga match this category or search.")
    } else {
        let cards = items.into_iter().map(|m| cover_card(s, m));
        scrollable(container(grid(cards).fluid(170).spacing(14).height(grid::aspect_ratio(2, 3.6))).padding(16))
            .height(Length::Fill)
            .into()
    };
    column![container(toolbar).padding([10, 16]), body].height(Length::Fill).into()
}

fn category_button<'a>(label: String, id: Option<i64>, active: Option<i64>, count: usize) -> Element<'a, Message> {
    let b = button(text(format!("{label}  {count}")).size(14)).on_press(Message::Library(Msg::Category(id))).padding([5, 12]);
    if id == active { b.style(button::primary).into() } else { b.style(button::text).into() }
}

pub fn cover_card<'a>(s: &'a Session, m: &'a LibraryEntry) -> Element<'a, Message> {
    let key = CoverKey::Manga(m.id);
    let cover = cover_view(s.cover(key), &m.title);
    let mut layers = stack![cover];
    if m.unread_chapters > 0 {
        layers = layers.push(container(ui::badge(m.unread_chapters.to_string())).padding(6));
    }
    let body = column![
        container(layers).height(Length::Fill).width(Length::Fill),
        ui::card_title(&m.title),
    ]
    .spacing(6);
    sensor(button(body).on_press(Message::Library(Msg::Open(m.id))).padding(0).style(button::text))
        .on_show(move |_| Message::WantCover(key))
        .anticipate(400)
        .into()
}

pub fn cover_view<'a>(state: Option<&CoverState>, title: &str) -> Element<'a, Message> {
    match state {
        Some(CoverState::Ready(h)) => container(image(h.clone()).content_fit(iced::ContentFit::Cover).width(Length::Fill).height(Length::Fill))
            .style(|_| container::Style { border: iced::Border { radius: 8.0.into(), ..Default::default() }, ..Default::default() })
            .clip(true)
            .into(),
        other => {
            let label = if matches!(other, Some(CoverState::Failed)) {
                title.chars().take(40).collect::<String>()
            } else {
                String::new()
            };
            container(text(label).size(13).align_x(Alignment::Center))
                .width(Length::Fill)
                .height(Length::Fill)
                .padding(8)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .style(|theme: &Theme| container::Style {
                    background: Some(theme.extended_palette().background.strong.color.into()),
                    border: iced::Border { radius: 8.0.into(), ..Default::default() },
                    ..Default::default()
                })
                .into()
        }
    }
}

#[allow(dead_code)]
fn gap<'a>() -> Element<'a, Message> {
    space().into()
}
