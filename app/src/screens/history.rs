//! History: what the Profile read recently, newest first, one line per manga (like Mihon),
//! grouped by day, with Resume and Remove.

use chrono::{DateTime, Local, TimeZone};
use iced::{
    Alignment, Element, Length, Task,
    widget::{button, column, container, mouse_area, row, scrollable, sensor, text},
};
use inkreel_core::{ProfileStore, library::HistoryEntry};

use crate::{
    app::{App, CoverKey, Message, Screen, Session},
    screens::library,
    ui,
};

/// How far back the screen lists.
const LIMIT: i64 = 300;

#[derive(Default)]
pub struct State {
    pub entries: Vec<HistoryEntry>,
}

impl State {
    pub fn load(store: &ProfileStore) -> Self {
        Self { entries: store.history(LIMIT).unwrap_or_default() }
    }

    pub fn reload(&mut self, store: &ProfileStore) {
        *self = Self::load(store);
    }
}

#[derive(Clone, Debug)]
pub enum Msg {
    /// Open the manga's page.
    Open(i64),
    /// Carry on reading: the chapter read last, or the next one if it was finished.
    Resume(i64),
    /// Take the manga off History (its Reading Time stays).
    Remove(i64),
}

impl App {
    pub fn update_history(&mut self, msg: Msg) -> Task<Message> {
        let (Screen::History(state), Some(s)) = (&mut self.screen, &self.session) else { return Task::none() };
        match msg {
            Msg::Open(manga) => self.open_manga(manga, None),
            Msg::Resume(manga) => {
                let Some(entry) = state.entries.iter().find(|e| e.manga_id == manga) else { return Task::none() };
                let Some(chapter) = resume_target(entry, &s.store.chapters_shown(manga).unwrap_or_default()) else {
                    self.toast("That chapter is no longer on the Source");
                    return Task::none();
                };
                let open = self.open_manga(manga, None);
                Task::batch([open, self.open_reader(chapter)])
            }
            Msg::Remove(manga) => {
                if let Err(e) = s.store.remove_from_history(manga) {
                    self.error(format!("Couldn't remove it from History: {e}"));
                    return Task::none();
                }
                state.reload(&s.store);
                Task::none()
            }
        }
    }
}

/// The chapter Resume opens: the last one read if unfinished, else the next newer one (chapters
/// are newest first), else the last one again.
fn resume_target(entry: &HistoryEntry, chapters: &[inkreel_core::ChapterInfo]) -> Option<i64> {
    let last = entry.chapter.as_ref()?;
    if !last.read {
        return Some(last.id);
    }
    // On a merged manga the one read may be a copy the list doesn't show: the chapter of
    // that number stands for it.
    let i = chapters
        .iter()
        .position(|c| c.id == last.id)
        .or_else(|| chapters.iter().position(|c| last.chapter_number >= 0.0 && c.chapter_number == last.chapter_number));
    Some(i.and_then(|i| i.checked_sub(1)).and_then(|j| chapters.get(j)).map_or(last.id, |c| c.id))
}

/// "Today", "Yesterday", or the date, for the day `ms` falls on in `now`'s time zone.
pub(crate) fn day_label<Tz: TimeZone>(ms: i64, now: &DateTime<Tz>) -> String {
    let Some(at) = now.timezone().timestamp_millis_opt(ms).single() else { return String::new() };
    let (day, today) = (at.date_naive(), now.date_naive());
    match (today - day).num_days() {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        2..=6 => day.format("%A").to_string(),
        _ => day.format("%-d %B %Y").to_string(),
    }
}

fn time_of_day(ms: i64) -> String {
    Local.timestamp_millis_opt(ms).single().map(|t| t.format("%H:%M").to_string()).unwrap_or_default()
}

pub fn view<'a>(state: &'a State, s: &'a Session, fx: &'a crate::fx::Fx) -> Element<'a, Message> {
    let mut page = column![row![ui::heading("History")].align_y(Alignment::Center)].spacing(10).padding([24, 32]).max_width(900);
    if state.entries.is_empty() {
        page = page.push(ui::empty_state("Nothing read yet", "Chapters you read show up here, newest first."));
    }
    let now = Local::now();
    let mut day = String::new();
    for e in &state.entries {
        let label = day_label(e.last_read, &now);
        if label != day {
            page = page.push(container(ui::section_title(label.clone())).padding(iced::Padding { top: 14.0, ..Default::default() }));
            day = label;
        }
        page = page.push(entry_row(s, fx, e));
    }
    scrollable(container(page).width(Length::Fill).align_x(Alignment::Center)).height(Length::Fill).into()
}

fn entry_row<'a>(s: &'a Session, fx: &'a crate::fx::Fx, e: &'a HistoryEntry) -> Element<'a, Message> {
    let key = CoverKey::Manga(e.manga_id);
    let now = iced::time::Instant::now();
    let cover = container(library::cover_image(s.cover(key), &e.title, fx.zoom(key, now))).width(52).height(76);
    let (chapter, resumable) = match &e.chapter {
        Some(c) if c.read => (format!("{} · finished", c.name), true),
        Some(c) if c.last_page_read > 0 => (format!("{} · page {}", c.name, c.last_page_read + 1), true),
        Some(c) => (c.name.clone(), true),
        None => ("A chapter no longer on the Source".to_owned(), false),
    };
    let info = column![ui::card_title(&e.title), ui::muted(chapter).size(13).wrapping(text::Wrapping::None), ui::muted(time_of_day(e.last_read)).size(12)]
        .spacing(3)
        .width(Length::Fill);
    let open = mouse_area(
        button(row![cover, info].spacing(14).align_y(Alignment::Center))
            .on_press(Message::History(Msg::Open(e.manga_id)))
            .padding(0)
            .style(ui::bare),
    )
    .on_enter(Message::Hover(key, true))
    .on_exit(Message::Hover(key, false));
    let line = row![
        open,
        button(ui::text("Resume").size(13))
            .on_press_maybe(resumable.then_some(Message::History(Msg::Resume(e.manga_id))))
            .padding([6, 14])
            .style(ui::primary),
        button(ui::text("Remove").size(13)).on_press(Message::History(Msg::Remove(e.manga_id))).padding([6, 12]).style(ui::ghost),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    sensor(container(line).padding(10).width(Length::Fill).style(ui::surface))
        .key(key)
        .on_show(move |_| Message::WantCover(key))
        .anticipate(400)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use inkreel_core::ChapterInfo;

    fn ch(id: i64, read: bool) -> ChapterInfo {
        ChapterInfo {
            id,
            manga_id: 1,
            url: format!("/{id}"),
            name: format!("Ch {id}"),
            scanlator: None,
            read,
            bookmark: false,
            last_page_read: 0,
            date_upload: 0,
            chapter_number: id as f64,
            source_order: 0,
        }
    }

    fn entry(c: Option<ChapterInfo>) -> HistoryEntry {
        HistoryEntry { manga_id: 1, title: "M".into(), chapter_url: String::new(), last_read: 1, chapter: c }
    }

    #[test]
    fn resume_picks_the_unfinished_or_next_chapter() {
        // Newest first: 3, 2, 1.
        let list = [ch(3, false), ch(2, true), ch(1, true)];
        assert_eq!(resume_target(&entry(Some(ch(2, false))), &list), Some(2), "unfinished: carry on in it");
        assert_eq!(resume_target(&entry(Some(ch(2, true))), &list), Some(3), "finished: the next one");
        assert_eq!(resume_target(&entry(Some(ch(3, true))), &list), Some(3), "latest finished: open it again");
        assert_eq!(resume_target(&entry(None), &list), None);
    }

    #[test]
    fn resume_goes_by_chapter_number_when_the_one_read_is_a_hidden_copy() {
        // A merged manga's list, newest first: 3, 2, 1. Chapter 2 was read on another Source's
        // copy (id 20), which the list doesn't show.
        let list = [ch(3, false), ch(2, true), ch(1, true)];
        let copy = ChapterInfo { id: 20, manga_id: 2, ..ch(2, true) };
        assert_eq!(resume_target(&entry(Some(copy)), &list), Some(3), "finished: the next one, not chapter 2 again");
    }

    #[test]
    fn days_are_labelled_relative_to_now() {
        let now = Utc.with_ymd_and_hms(2026, 12, 3, 10, 0, 0).unwrap();
        let ms = |d, h| Utc.with_ymd_and_hms(2026, 12, d, h, 30, 0).unwrap().timestamp_millis();
        assert_eq!(day_label(ms(3, 1), &now), "Today");
        assert_eq!(day_label(ms(2, 23), &now), "Yesterday");
        assert_eq!(day_label(ms(1, 12), &now), "Tuesday");
        assert_eq!(day_label(Utc.with_ymd_and_hms(2026, 11, 2, 9, 0, 0).unwrap().timestamp_millis(), &now), "2 November 2026");
    }
}
