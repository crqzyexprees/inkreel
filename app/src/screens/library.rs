//! The Library: the open Profile's manga, by category, with covers and unread counts.

use iced::{
    Alignment, Element, Length, Task, Theme,
    widget::{button, column, container, grid, image, mouse_area, row, scrollable, sensor, space, stack, text},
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

pub fn view<'a>(state: &'a State, s: &'a Session, fx: &'a crate::fx::Fx) -> Element<'a, Message> {
    let mut tabs = row![category_button("All".into(), None, state.category, s.library.len())].spacing(6);
    for c in &s.categories {
        let count = s.library.iter().filter(|m| m.categories.contains(&c.id)).count();
        tabs = tabs.push(category_button(c.name.trim().to_owned(), Some(c.id), state.category, count));
    }
    let sort_btn = |label: &'static str, sort: Sort| {
        button(text(label).size(13)).on_press(Message::Library(Msg::Sort(sort))).padding([5, 12]).style(ui::chip(state.sort == sort))
    };
    let header = row![
        ui::heading("Library"),
        space().width(Length::Fill),
        ui::text_input("Search Library", &state.search).on_input(|v| Message::Library(Msg::Search(v))).width(260),
        button(text(if s.update.progress.is_some() { "Checking…" } else { "Check for new chapters" }).size(13))
            .on_press_maybe(s.update.progress.is_none().then_some(Message::Library(Msg::UpdateNow)))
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

    let items = visible(state, s);
    let body: Element<'a, Message> = if s.library.is_empty() {
        ui::empty_state(
            "Your Library is empty",
            "Find manga in Browse, or restore a phone Backup in Settings.",
        )
    } else if items.is_empty() {
        ui::empty_state("Nothing here", "No manga match this category or search.")
    } else {
        let cards = items.into_iter().map(|m| cover_card(s, fx, m, Message::Library(Msg::Open(m.id))));
        scrollable(container(grid(cards).fluid(170).spacing(18).height(grid::aspect_ratio(2, 3.7))).padding([8, 32]))
            .height(Length::Fill)
            .into()
    };
    column![column![header, filters].spacing(16).padding(iced::Padding { top: 28.0, right: 32.0, bottom: 12.0, left: 32.0 }), body]
        .height(Length::Fill)
        .into()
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
