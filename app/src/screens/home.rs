//! Home: where a Profile opens (and where the Inkreel wordmark leads). Picks up reading where
//! you left off, shows what has new chapters, and the Local comics you're partway through.

use iced::{
    Alignment, Element, Length, Task,
    widget::{button, column, container, mouse_area, row, scrollable, sensor, space, stack, text},
};
use inkreel_core::{ChapterInfo, LibraryEntry, ProfileStore, local::LocalItem};

use crate::{
    app::{App, CoverKey, Message, Screen, Session, Tab},
    screens::{library, reader},
    ui,
};

/// A manga you were reading, with the chapter to continue from.
pub struct Resume {
    pub entry: LibraryEntry,
    pub next: ChapterInfo,
    pub read: usize,
    pub total: usize,
    /// Pages in `next`, if it has been opened or downloaded before.
    pub pages: Option<i64>,
}

#[derive(Default)]
pub struct State {
    pub resume: Vec<Resume>,
    /// Library manga with unread chapters that aren't already in `resume`.
    pub fresh: Vec<LibraryEntry>,
    pub local: Vec<LocalItem>,
}

impl State {
    pub fn load(store: &ProfileStore, library: &[LibraryEntry]) -> Self {
        let resume: Vec<Resume> = store
            .recent(24)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(entry, _)| {
                let chapters = store.chapters_shown(entry.id).ok()?;
                // Chapters are newest first; continue from the oldest unread one.
                let next = chapters.iter().rev().find(|c| !c.read)?.clone();
                let read = chapters.iter().filter(|c| c.read).count();
                let pages = store.chapter_page_counts(entry.id).ok().and_then(|m| m.get(&next.id).copied());
                Some(Resume { total: chapters.len(), read, next, entry, pages })
            })
            .take(12)
            .collect();
        // A merged manga counts once, also when its Sources are shown in the Library.
        let sources = store.merged_sources().unwrap_or_default();
        let mut fresh: Vec<LibraryEntry> = library
            .iter()
            .filter(|m| m.unread_chapters > 0 && !sources.contains(&m.id) && !resume.iter().any(|r| r.entry.id == m.id))
            .cloned()
            .collect();
        fresh.sort_by_key(|m| (std::cmp::Reverse(m.last_read), std::cmp::Reverse(m.unread_chapters)));
        fresh.truncate(18);
        let mut local: Vec<LocalItem> =
            store.local_items().unwrap_or_default().into_iter().filter(|i| i.last_read > 0 && !i.finished && !i.missing).collect();
        local.sort_by_key(|i| std::cmp::Reverse(i.last_read));
        local.truncate(12);
        Self { resume, fresh, local }
    }
}

#[derive(Clone, Debug)]
pub enum Msg {
    Resume(i64, i64),
    Open(i64),
    ReadLocal(i64),
}

impl App {
    pub fn update_home(&mut self, msg: Msg) -> Task<Message> {
        if !matches!(self.screen, Screen::Home(_)) {
            return Task::none();
        }
        match msg {
            Msg::Open(id) => self.open_manga(id, None),
            Msg::Resume(manga, chapter) => {
                let open = self.open_manga(manga, None);
                Task::batch([open, self.open_reader(chapter)])
            }
            Msg::ReadLocal(id) => {
                let Some(s) = &self.session else { return Task::none() };
                let Ok(Some(item)) = s.store.local_item(id) else { return Task::none() };
                let back = std::mem::replace(&mut self.screen, Screen::Home(State::default()));
                let Some(s) = &self.session else { return Task::none() };
                let (r, task) = reader::State::open_local(&item.series, id, Box::new(back), s, self.window);
                self.screen = Screen::Reader(r);
                task
            }
        }
    }
}

pub fn view<'a>(state: &'a State, s: &'a Session, fx: &'a crate::fx::Fx) -> Element<'a, Message> {
    // A merged manga counts once, also when its Sources are shown in the Library.
    let counted = || s.library.iter().filter(|m| !s.merged_sources.contains(&m.id));
    let unread: i64 = counted().map(|m| m.unread_chapters).sum();
    let waiting = counted().filter(|m| m.unread_chapters > 0).count();
    let summary = match (counted().count(), unread) {
        (0, _) => "Let's set up your shelf.".to_owned(),
        (n, 0) => format!("You're all caught up on {n} manga."),
        _ => format!("{unread} new chapter{} across {waiting} manga.", if unread == 1 { "" } else { "s" }),
    };
    let mut page = column![column![ui::heading(format!("Welcome back, {}", s.profile.name)), ui::muted(summary).size(15)].spacing(6)]
        .spacing(34)
        .padding([28, 32]);

    if state.resume.is_empty() && state.fresh.is_empty() && state.local.is_empty() {
        page = page.push(welcome(s));
    }
    if !state.resume.is_empty() {
        let cards = state.resume.iter().map(|r| resume_card(s, fx, r));
        page = page.push(section("Continue reading", Some(Tab::History), shelf(row(cards).spacing(16))));
    }
    if !state.fresh.is_empty() {
        let cards = state.fresh.iter().map(|m| {
            container(library::cover_card(s, fx, m, false, Message::Home(Msg::Open(m.id)))).width(150).height(270).into()
        });
        page = page.push(section("New chapters", Some(Tab::Library), shelf(row(cards).spacing(16))));
    }
    if !state.local.is_empty() {
        let cards = state.local.iter().map(|i| local_card(s, fx, i));
        page = page.push(section("On your computer", Some(Tab::Local), shelf(row(cards).spacing(16))));
    }
    scrollable(page).height(Length::Fill).into()
}

fn section<'a>(title: &'a str, more: Option<Tab>, body: Element<'a, Message>) -> Element<'a, Message> {
    let mut head = row![ui::section_title(title), space().width(Length::Fill)].align_y(Alignment::Center);
    if let Some(tab) = more {
        head = head.push(button(ui::text("See all  →").size(13)).on_press(Message::Nav(tab)).style(ui::ghost).padding([4, 10]));
    }
    column![head, body].spacing(14).into()
}

fn shelf<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    scrollable(container(content).padding(iced::Padding { bottom: 14.0, ..Default::default() }))
        .direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::new().width(4).scroller_width(4)))
        .width(Length::Fill)
        .into()
}

fn resume_card<'a>(s: &'a Session, fx: &'a crate::fx::Fx, r: &'a Resume) -> Element<'a, Message> {
    let key = CoverKey::Manga(r.entry.id);
    let now = iced::time::Instant::now();
    let cover = container(library::cover_image(s.cover(key), &r.entry.title, fx.zoom(key, now))).width(104).height(156);
    let chapter_frac = chapter_fraction(r.next.last_page_read, r.pages);
    let pct = if r.total > 0 { (r.read as f32 + chapter_frac) / r.total as f32 } else { 0.0 };
    let page_line = match r.pages {
        Some(n) if r.next.last_page_read > 0 => format!("Page {} of {n}", r.next.last_page_read + 1),
        Some(n) => format!("{n} pages · not started"),
        None if r.next.last_page_read > 0 => format!("On page {}", r.next.last_page_read + 1),
        None => "Not started".to_owned(),
    };
    let info = column![
        ui::card_title(&r.entry.title),
        ui::muted(format!("Next: {}", r.next.name)).wrapping(text::Wrapping::None),
        space().height(4),
        row![ui::muted(page_line).size(12), space().width(Length::Fill)],
        chapter_progress(chapter_frac),
        space().height(Length::Fill),
        progress(pct),
        row![
            ui::muted(format!("{} of {} chapters", r.read, r.total)).size(12),
            space().width(Length::Fill),
            container(ui::text("Resume").size(13)).padding([6, 14]).style(|_| iced::widget::container::Style {
                background: Some(ui::look().accent.into()),
                text_color: Some(iced::Color::WHITE),
                border: iced::Border { radius: 999.0.into(), ..Default::default() },
                ..Default::default()
            }),
        ]
        .align_y(Alignment::Center),
    ]
    .spacing(6)
    .width(Length::Fill)
    .height(Length::Fill);
    let card = container(row![cover, info].spacing(14)).padding(12).width(360).height(180).style(ui::surface);
    let target = Message::Home(Msg::Resume(r.entry.id, r.next.id));
    sensor(
        mouse_area(button(card).on_press(target).padding(0).style(ui::bare))
            .on_enter(Message::Hover(key, true))
            .on_exit(Message::Hover(key, false)),
    )
    .key(key).on_show(move |_| Message::WantCover(key))
    .anticipate(400)
    .into()
}

fn local_card<'a>(s: &'a Session, fx: &'a crate::fx::Fx, item: &'a LocalItem) -> Element<'a, Message> {
    let key = CoverKey::Local(item.id);
    let now = iced::time::Instant::now();
    let mut layers = stack![library::cover_image(s.cover(key), &item.title, fx.zoom(key, now))];
    if item.pages > 0 {
        let pct = (item.last_page + 1) as f32 / item.pages as f32;
        layers = layers.push(container(progress(pct)).height(Length::Fill).align_y(Alignment::End).padding(8));
    }
    let body = column![
        container(layers).height(225).width(Length::Fill),
        ui::card_title(&item.title),
        ui::muted(&item.series).size(12).wrapping(text::Wrapping::None),
    ]
    .spacing(6);
    container(
        sensor(
            mouse_area(button(body).on_press(Message::Home(Msg::ReadLocal(item.id))).padding(0).style(ui::bare))
                .on_enter(Message::Hover(key, true))
                .on_exit(Message::Hover(key, false)),
        )
        .key(key).on_show(move |_| Message::WantCover(key))
        .anticipate(400),
    )
    .width(150)
    .into()
}

/// How far into a chapter (0..1) from the saved page and the page count, if known.
pub fn chapter_fraction(last_page_read: i64, pages: Option<i64>) -> f32 {
    match pages {
        Some(n) if n > 0 && last_page_read > 0 => ((last_page_read + 1) as f32 / n as f32).min(1.0),
        _ => 0.0,
    }
}

/// A thin rounded progress bar (0..=1).
pub fn progress<'a>(fraction: f32) -> Element<'a, Message> {
    progress_bar(fraction, ui::look().accent, 4.0)
}

/// The chapter-level bar: thinner and softer than the manga-level one.
pub fn chapter_progress<'a>(fraction: f32) -> Element<'a, Message> {
    progress_bar(fraction, ui::look().chapter_bar, 3.0)
}


fn progress_bar<'a>(fraction: f32, color: iced::Color, height: f32) -> Element<'a, Message> {
    let fraction = fraction.clamp(0.0, 1.0);
    let track = |_: &iced::Theme| iced::widget::container::Style {
        background: Some(ui::look().tint.scale_alpha(0.1).into()),
        border: iced::Border { radius: 999.0.into(), ..Default::default() },
        ..Default::default()
    };
    let fill = move |_: &iced::Theme| iced::widget::container::Style {
        background: Some(color.into()),
        border: iced::Border { radius: 999.0.into(), ..Default::default() },
        ..Default::default()
    };
    let filled = (fraction * 1000.0).round() as u16;
    container(
        row![
            container(space()).width(Length::FillPortion(filled.max(1))).height(height).style(move |t: &iced::Theme| {
                // Nothing read yet: no sliver of colour.
                if filled == 0 { iced::widget::container::Style::default() } else { fill(t) }
            }),
            space().width(Length::FillPortion(1000 - filled.min(999))),
        ]
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .height(height)
    .style(track)
    .into()
}

fn welcome<'a>(_s: &'a Session) -> Element<'a, Message> {
    let step = |title: &'a str, body: &'a str, label: &'a str, msg: Message| -> Element<'a, Message> {
        container(
            column![
                ui::text(title).size(17).font(ui::look().semibold),
                ui::muted(body),
                space().height(Length::Fill),
                button(ui::text(label).size(14)).on_press(msg).style(ui::primary).padding([8, 16]),
            ]
            .spacing(8),
        )
        .padding(20)
        .width(Length::FillPortion(1))
        .height(190)
        .style(ui::surface)
        .into()
    };
    row![
        step("Find manga", "Install an Extension, then browse and search its Source.", "Browse sources", Message::Nav(Tab::Browse)),
        step("Bring your phone's Library", "Restore a Mihon Backup to pick up exactly where you left off.", "Open Settings", Message::Nav(Tab::Settings)),
        step("Read your own files", "CBZ, CBR, PDF, EPUB and image folders, read where they are.", "Add comics", Message::Nav(Tab::Local)),
    ]
    .spacing(16)
    .into()
}
