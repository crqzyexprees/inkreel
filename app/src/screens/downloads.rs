//! The Download queue view: the chapter downloading now, the chapters waiting, and failed
//! chapters, with Pause / Resume, cancel, Retry and Clear failed. Opened from the nav bar's
//! download status. The queue is saved per Profile, paused or not.

use iced::{
    Alignment, Element, Length,
    widget::{button, column, container, progress_bar, row, scrollable, space},
};

use crate::{
    app::{Message, Screen, Session},
    downloads::{Job, Msg},
    ui,
};

#[derive(Default)]
pub struct State {
    /// Where "Back" returns to.
    pub back: Option<Box<Screen>>,
}

fn label(job: &Job) -> Element<'_, Message> {
    column![ui::text(&job.chapter_name).size(14), ui::muted(&job.manga_title).size(12)].spacing(1).width(Length::Fill).into()
}

fn small<'a>(label: &'a str, msg: Msg, style: fn(&iced::Theme, button::Status) -> button::Style) -> Element<'a, Message> {
    button(ui::text(label).size(13)).on_press(Message::Download(msg)).padding([5, 12]).style(style).into()
}

pub fn view<'a>(_state: &'a State, s: &'a Session) -> Element<'a, Message> {
    let q = &s.downloads;
    let pause: Element<'a, Message> = if q.paused {
        small("Resume", Msg::Resume, ui::primary)
    } else {
        small("Pause", Msg::Pause, ui::secondary)
    };
    let header = row![
        button(ui::text("← Back")).on_press(Message::Download(Msg::Back)).style(ui::ghost),
        ui::heading("Download queue"),
        space().width(Length::Fill),
        pause,
    ]
    .spacing(12)
    .align_y(Alignment::Center);

    let mut page = column![header].spacing(16).padding([20, 28]).max_width(900);

    // ---- now ----
    let now: Element<'a, Message> = match &q.active {
        Some(a) => {
            let frac = if a.total > 0 { a.done as f32 / a.total as f32 } else { 0.0 };
            let pages = if a.total > 0 { format!("{} / {} pages", a.done, a.total) } else { "Getting the page list…".into() };
            column![
                row![label(&a.job), ui::muted(pages).size(12), small("Cancel", Msg::Cancel(a.job.chapter_id), ui::ghost)]
                    .spacing(12)
                    .align_y(Alignment::Center),
                progress_bar(0.0..=1.0, frac).girth(6),
            ]
            .spacing(8)
            .into()
        }
        None if q.paused && !q.waiting.is_empty() => ui::muted("Paused. Resume to carry on where it stopped (it stays paused after a restart).").into(),
        None => ui::muted("Nothing downloading.").into(),
    };
    page = page.push(ui::card(column![ui::section_title("Downloading"), now].spacing(10)).width(Length::Fill));

    // ---- queued ----
    if !q.waiting.is_empty() {
        let mut list = column![ui::section_title(format!("Queued ({})", q.waiting.len()))].spacing(8);
        for job in &q.waiting {
            list = list.push(
                row![label(job), small("Remove", Msg::Cancel(job.chapter_id), ui::ghost)].spacing(12).align_y(Alignment::Center),
            );
        }
        page = page.push(ui::card(list).width(Length::Fill));
    }

    // ---- failed ----
    if !q.failed.is_empty() {
        let mut list = column![
            row![
                ui::section_title(format!("Failed ({})", q.failed.len())),
                space().width(Length::Fill),
                small("Retry all", Msg::RetryAll, ui::secondary),
                small("Clear failed", Msg::ClearFailed, ui::ghost),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
        ]
        .spacing(8);
        for (job, error) in &q.failed {
            list = list.push(
                row![
                    column![
                        ui::text(&job.chapter_name).size(14),
                        ui::muted(&job.manga_title).size(12),
                        ui::text(error).size(12).color(ui::look().danger),
                    ]
                    .spacing(1)
                    .width(Length::Fill),
                    small("Retry", Msg::Retry(job.chapter_id), ui::secondary),
                    small("Remove", Msg::Cancel(job.chapter_id), ui::ghost),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            );
        }
        page = page.push(ui::card(list).width(Length::Fill));
    }

    if !q.has_anything() {
        page = page.push(ui::muted("Chapters you download from a manga's page wait here until they're saved. The queue is kept when you close Inkreel or switch Profiles."));
    }
    scrollable(container(page).width(Length::Fill).align_x(Alignment::Center)).height(Length::Fill).into()
}
