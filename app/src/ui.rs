//! Small shared UI helpers.

use iced::{
    Alignment, Background, Border, Color, Element, Length, Theme,
    widget::{button, column, container, text},
};

use crate::app::Message;

pub const AVATAR_COLORS: [Color; 8] = [
    Color::from_rgb(0.91, 0.38, 0.45),
    Color::from_rgb(0.36, 0.62, 0.95),
    Color::from_rgb(0.40, 0.78, 0.55),
    Color::from_rgb(0.96, 0.69, 0.30),
    Color::from_rgb(0.68, 0.48, 0.92),
    Color::from_rgb(0.30, 0.77, 0.80),
    Color::from_rgb(0.95, 0.52, 0.30),
    Color::from_rgb(0.62, 0.66, 0.72),
];

pub fn avatar<'a>(name: &str, color: i64, size: f32) -> Element<'a, Message> {
    let initial = name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
    let bg = AVATAR_COLORS[(color.rem_euclid(8)) as usize];
    container(text(initial).size(size * 0.45).color(Color::WHITE))
        .width(size)
        .height(size)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(move |_| container::Style {
            background: Some(Background::Color(bg)),
            border: Border { radius: (size / 4.0).into(), ..Border::default() },
            ..container::Style::default()
        })
        .into()
}

pub fn badge<'a>(label: String) -> Element<'a, Message> {
    container(text(label).size(12).color(Color::WHITE))
        .padding([2, 6])
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(theme.extended_palette().primary.strong.color)),
            border: Border { radius: 8.0.into(), ..Border::default() },
            ..container::Style::default()
        })
        .into()
}

pub fn card<'a>(content: impl Into<Element<'a, Message>>) -> container::Container<'a, Message> {
    container(content).padding(16).style(|theme: &Theme| {
        let p = theme.extended_palette();
        container::Style {
            background: Some(Background::Color(p.background.weak.color)),
            border: Border { radius: 10.0.into(), ..Border::default() },
            ..container::Style::default()
        }
    })
}

pub fn muted<'a>(s: impl text::IntoFragment<'a>) -> text::Text<'a> {
    text(s).size(13).style(|theme: &Theme| text::Style {
        color: Some(theme.extended_palette().background.base.text.scale_alpha(0.6)),
    })
}

pub fn section_title<'a>(s: impl text::IntoFragment<'a>) -> text::Text<'a> {
    text(s).size(20)
}

pub fn link_button<'a>(label: &'a str, msg: Message) -> button::Button<'a, Message> {
    button(text(label).size(14)).on_press(msg).style(button::text)
}

pub fn empty_state<'a>(title: &'a str, body: &'a str) -> Element<'a, Message> {
    container(column![text(title).size(18), muted(body)].spacing(6).align_x(Alignment::Center))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .into()
}

pub fn format_duration(ms: i64) -> String {
    let mins = ms / 60_000;
    let (h, m) = (mins / 60, mins % 60);
    if h > 0 { format!("{h} h {m} min") } else if m > 0 { format!("{m} min") } else { "< 1 min".into() }
}

pub fn status_label(status: i32) -> &'static str {
    match status {
        1 => "Ongoing",
        2 => "Completed",
        3 => "Licensed",
        4 => "Publishing finished",
        5 => "Cancelled",
        6 => "On hiatus",
        _ => "Unknown status",
    }
}

/// A cover-card title clipped to two lines so long names don't spill into the next row.
pub fn card_title<'a, M: 'a>(title: &'a str) -> Element<'a, M> {
    container(text(title).size(14).line_height(1.3).wrapping(text::Wrapping::WordOrGlyph))
        .height(37)
        .width(Length::Fill)
        .clip(true)
        .into()
}

/// [`card_title`] for a title the view builds on the fly.
pub fn card_title_owned<'a, M: 'a>(title: String) -> Element<'a, M> {
    container(text(title).size(14).line_height(1.3).wrapping(text::Wrapping::WordOrGlyph))
        .height(37)
        .width(Length::Fill)
        .clip(true)
        .into()
}
