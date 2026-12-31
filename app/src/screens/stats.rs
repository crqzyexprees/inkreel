//! Stats for the open Profile: overview, titles, chapters, Trackers, and Reading Time per manga.

use iced::{
    Alignment, Element, Length,
    widget::{column, row, scrollable, space},
};
use inkreel_core::ProfileStore;

use crate::{
    app::Message,
    ui,
};

pub struct State {
    library: usize,
    completed: usize,
    total_time: i64,
    started: usize,
    not_started: usize,
    chapters: i64,
    read: i64,
    downloaded: i64,
    tracked: i64,
    mean_score: f64,
    trackers: i64,
    per_manga: Vec<(String, i64)>,
    /// Local Library Reading Time, kept even for items since removed.
    local: Vec<(String, i64)>,
}

impl State {
    pub fn load(store: &ProfileStore) -> Self {
        // A merged manga counts once: its Sources are left out even when the Library shows them.
        let hidden = store.merged_sources_in_library().unwrap_or_default();
        let mut lib = store.library().unwrap_or_default();
        lib.retain(|m| !hidden.contains(&m.id));
        let per: Vec<(String, i64)> =
            store.reading_time_by_manga().unwrap_or_default().into_iter().map(|(_, t, ms)| (t, ms)).collect();
        let (tracked, mean_score, trackers) = store.tracking_summary().unwrap_or_default();
        let chapters: i64 = lib.iter().map(|m| m.total_chapters).sum();
        let unread: i64 = lib.iter().map(|m| m.unread_chapters).sum();
        let started = lib.iter().filter(|m| m.unread_chapters < m.total_chapters).count();
        Self {
            library: lib.len(),
            completed: lib.iter().filter(|m| m.status == 2 || m.status == 4).count(),
            total_time: per.iter().map(|p| p.1).sum(),
            started,
            not_started: lib.len() - started,
            chapters,
            read: chapters - unread,
            downloaded: store.download_totals().map(|t| t.0).unwrap_or_default(),
            tracked,
            mean_score,
            trackers,
            per_manga: per,
            local: store.local_reading_time().unwrap_or_default(),
        }
    }
}

fn stat<'a>(value: String, label: &'a str) -> Element<'a, Message> {
    column![ui::text(value).size(28), ui::muted(label)].spacing(2).width(Length::Fill).into()
}

fn local_card<'a>(state: &'a State) -> Element<'a, Message> {
    let total: i64 = state.local.iter().map(|l| l.1).sum();
    let mut c = column![
        row![ui::text("Local Library").size(16), space().width(Length::Fill), ui::muted(format!("{} total", ui::format_duration(total)))]
            .align_y(Alignment::Center)
    ]
    .spacing(6);
    if state.local.is_empty() {
        c = c.push(ui::muted("Reading Time for files on this computer shows up here, separate from Sources."));
    }
    for (title, ms) in state.local.iter().take(15) {
        c = c.push(row![ui::text(title).size(14).width(Length::Fill), ui::text(ui::format_duration(*ms)).size(13)].spacing(12));
    }
    ui::card(c).width(Length::Fill).into()
}

pub fn view<'a>(state: &'a State, _s: &'a crate::app::Session) -> Element<'a, Message> {
    let section = |title: &'a str, items: Vec<Element<'a, Message>>| {
        ui::card(column![ui::text(title).size(16), row(items).spacing(16)].spacing(12)).width(Length::Fill)
    };
    let mut per = column![ui::text("Reading Time by manga").size(16)].spacing(6);
    if state.per_manga.is_empty() {
        per = per.push(ui::muted("No reading recorded yet."));
    }
    let max = state.per_manga.first().map(|p| p.1).unwrap_or(1).max(1);
    for (title, ms) in state.per_manga.iter().take(25) {
        let frac = *ms as f32 / max as f32;
        per = per.push(
            row![
                ui::text(title).size(14).width(Length::FillPortion(3)),
                iced::widget::progress_bar(0.0..=1.0, frac).length(Length::FillPortion(2)).girth(8),
                ui::text(ui::format_duration(*ms)).size(13).width(90),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        );
    }
    scrollable(
        column![
            section("Overview", vec![
                stat(state.library.to_string(), "in Library"),
                stat(state.completed.to_string(), "completed series"),
                stat(ui::format_duration(state.total_time), "total Reading Time"),
            ]),
            section("Titles", vec![
                stat(state.started.to_string(), "started"),
                stat(state.not_started.to_string(), "not started"),
                space().width(Length::Fill).into(),
            ]),
            section("Chapters", vec![
                stat(state.chapters.to_string(), "total"),
                stat(state.read.to_string(), "read"),
                stat(state.downloaded.to_string(), "downloaded"),
            ]),
            section("Trackers", vec![
                stat(state.tracked.to_string(), "titles tracked"),
                stat(if state.mean_score > 0.0 { format!("{:.1}", state.mean_score) } else { "–".into() }, "mean score"),
                stat(state.trackers.to_string(), "Trackers in use"),
            ]),
            ui::card(per).width(Length::Fill),
            local_card(state),
        ]
        .spacing(14)
        .padding(20)
        .max_width(1000),
    )
    .height(Length::Fill)
    .into()
}
