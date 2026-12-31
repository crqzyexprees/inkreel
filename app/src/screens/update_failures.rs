//! "Failing to update": Library manga whose Library Updates keep failing, each with why, since
//! when and how many updates in a row, plus "Retry failed". Opened from the line at the top of
//! the Library and from the Library Update toast. Records are saved per Profile and cleared
//! when the manga updates again (see `update.rs`).

use std::collections::HashSet;

use chrono::Local;
use iced::{
    Alignment, Element, Length, Task,
    widget::{button, column, container, mouse_area, row, scrollable, sensor, space},
};
use inkreel_core::UpdateFailure;

use crate::{
    app::{App, CoverKey, Message, Screen, Session},
    screens::{history::day_label, library},
    ui,
};

#[derive(Default)]
pub struct State {
    /// Where "Back" returns to.
    pub back: Option<Box<Screen>>,
}

#[derive(Clone, Debug)]
pub enum Msg {
    /// Open the list.
    Show,
    Back,
    Open(i64),
    RetryAll,
}

impl App {
    pub fn update_failures(&mut self, msg: Msg) -> Task<Message> {
        let Some(s) = &mut self.session else { return Task::none() };
        match msg {
            Msg::Show => {
                if !matches!(self.screen, Screen::UpdateFailures(_)) {
                    s.reload_library();
                    let back = std::mem::replace(&mut self.screen, Screen::Library(Default::default()));
                    self.screen = Screen::UpdateFailures(State { back: Some(Box::new(back)) });
                    self.toast = None;
                }
                Task::none()
            }
            Msg::Back => {
                let Screen::UpdateFailures(st) = &mut self.screen else { return Task::none() };
                match st.back.take() {
                    Some(back) => {
                        s.reload_library();
                        self.screen = *back;
                        Task::none()
                    }
                    None => self.navigate(crate::app::Tab::Library),
                }
            }
            Msg::Open(id) => self.open_manga(id, None),
            Msg::RetryAll => {
                let ids: HashSet<i64> = s.failing().iter().map(|f| f.manga_id).collect();
                if s.update.progress.is_some() {
                    self.toast("They'll be retried when the check that's running finishes");
                }
                self.start_library_update_for(Some(ids))
            }
        }
    }
}

/// "Failing since yesterday · 3 failed updates in a row".
pub fn since_line(f: &UpdateFailure) -> String {
    let day = day_label(f.since, &Local::now());
    let day = match day.as_str() {
        "Today" | "Yesterday" => day.to_lowercase(),
        _ => day,
    };
    let times = if f.count == 1 { "1 failed update".to_owned() } else { format!("{} failed updates in a row", f.count) };
    format!("Failing since {day} · {times}")
}

pub fn view<'a>(_state: &'a State, s: &'a Session) -> Element<'a, Message> {
    let failing = s.failing();
    let running = s.update.progress.is_some();
    let retry = button(ui::text(if running { "Checking…" } else { "Retry failed" }).size(14))
        .on_press_maybe((!running && !failing.is_empty()).then_some(Message::Failures(Msg::RetryAll)))
        .style(ui::primary);
    let header = row![
        button(ui::text("← Back")).on_press(Message::Failures(Msg::Back)).style(ui::ghost),
        ui::heading("Failing to update"),
        space().width(Length::Fill),
        retry,
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    let mut page = column![
        header,
        ui::muted(
            "These manga failed their last Library Update. Every update tries them again, and they leave this list once one works."
        ),
    ]
    .spacing(14)
    .padding([20, 28])
    .max_width(900);
    if failing.is_empty() {
        page = page.push(ui::empty_state("Nothing is failing to update", "Every manga in your Library updated the last time it was checked."));
    }
    for f in failing {
        page = page.push(failure_row(s, f));
    }
    scrollable(container(page).width(Length::Fill).align_x(Alignment::Center)).height(Length::Fill).into()
}

fn failure_row<'a>(s: &'a Session, f: &'a UpdateFailure) -> Element<'a, Message> {
    // A Source of a merged manga is listed with the merged manga's cover and title.
    let key = CoverKey::Manga(f.merged.unwrap_or(f.manga_id));
    // Clipped: a cover that didn't load shows the title, which is too long for a thumbnail.
    let cover = container(library::cover_view(s.cover(key), "")).width(52).height(76).clip(true);
    let info = column![
        ui::text(&f.title).size(15).font(ui::look().semibold),
        ui::muted(format!("{} · {}", s.source_name(f.source), since_line(f))).size(12),
        ui::text(&f.reason).size(13).color(ui::look().danger),
    ]
    .spacing(3)
    .width(Length::Fill);
    let open = mouse_area(
        button(row![cover, info].spacing(14).align_y(Alignment::Center))
            .on_press(Message::Failures(Msg::Open(f.manga_id)))
            .padding(0)
            .style(ui::bare),
    );
    sensor(container(open).padding(10).width(Length::Fill).style(ui::surface))
        .key(key)
        .on_show(move |_| Message::WantCover(key))
        .anticipate(400)
        .into()
}
