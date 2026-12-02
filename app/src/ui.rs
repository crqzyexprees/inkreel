//! Inkreel's look: the palette and theme, widget styles shared by every screen, and small
//! view helpers. Screens use these instead of iced's stock styles so the app looks consistent.

use iced::{
    Alignment, Background, Border, Color, Element, Length, Shadow, Theme, Vector,
    theme::Palette,
    widget::{button, column, container, pick_list, text, text_input as input_widget},
};

use crate::app::Message;

// ---- palette --------------------------------------------------------------------------------

pub const BG: Color = Color::from_rgb(0.055, 0.059, 0.075);
/// Raised surfaces: cards, the nav bar, menus.
pub const SURFACE: Color = Color::from_rgb(0.086, 0.094, 0.118);
/// Hovered or selected surfaces.
pub const SURFACE_HI: Color = Color::from_rgb(0.125, 0.133, 0.165);
pub const BORDER: Color = Color::from_rgb(0.165, 0.176, 0.212);
pub const TEXT: Color = Color::from_rgb(0.906, 0.910, 0.933);
pub const TEXT_DIM: Color = Color::from_rgb(0.584, 0.600, 0.659);
/// "Ink" accent.
pub const ACCENT: Color = Color::from_rgb(1.0, 0.365, 0.478);
pub const ACCENT_SOFT: Color = Color::from_rgba(1.0, 0.365, 0.478, 0.16);
pub const SUCCESS: Color = Color::from_rgb(0.239, 0.839, 0.549);
pub const WARNING: Color = Color::from_rgb(0.969, 0.725, 0.333);
pub const DANGER: Color = Color::from_rgb(1.0, 0.353, 0.373);

pub const RADIUS: f32 = 10.0;

pub fn theme() -> Theme {
    Theme::custom(
        "Inkreel".to_owned(),
        Palette { background: BG, text: TEXT, primary: ACCENT, success: SUCCESS, warning: WARNING, danger: DANGER },
    )
}

fn lighten(c: Color, by: f32) -> Color {
    Color { r: (c.r + by).min(1.0), g: (c.g + by).min(1.0), b: (c.b + by).min(1.0), a: c.a }
}

// ---- widget styles ----------------------------------------------------------------------------

fn button_base(bg: Option<Color>, fg: Color, border: Color) -> button::Style {
    button::Style {
        background: bg.map(Background::Color),
        text_color: fg,
        border: Border { radius: RADIUS.into(), width: if border.a > 0.0 { 1.0 } else { 0.0 }, color: border },
        shadow: Shadow::default(),
        snap: true,
    }
}

/// The main action on a screen.
pub fn primary(_: &Theme, status: button::Status) -> button::Style {
    match status {
        button::Status::Active => button::Style {
            shadow: Shadow { color: ACCENT.scale_alpha(0.25), offset: Vector::new(0.0, 4.0), blur_radius: 14.0 },
            ..button_base(Some(ACCENT), Color::WHITE, Color::TRANSPARENT)
        },
        button::Status::Hovered => button::Style {
            shadow: Shadow { color: ACCENT.scale_alpha(0.4), offset: Vector::new(0.0, 6.0), blur_radius: 20.0 },
            ..button_base(Some(lighten(ACCENT, 0.06)), Color::WHITE, Color::TRANSPARENT)
        },
        button::Status::Pressed => button_base(Some(ACCENT.scale_alpha(0.85)), Color::WHITE, Color::TRANSPARENT),
        button::Status::Disabled => button_base(Some(ACCENT.scale_alpha(0.3)), Color::WHITE.scale_alpha(0.5), Color::TRANSPARENT),
    }
}

/// Other actions: quiet raised buttons.
pub fn secondary(_: &Theme, status: button::Status) -> button::Style {
    match status {
        button::Status::Active => button_base(Some(SURFACE_HI), TEXT, BORDER),
        button::Status::Hovered => button_base(Some(lighten(SURFACE_HI, 0.04)), TEXT, lighten(BORDER, 0.08)),
        button::Status::Pressed => button_base(Some(SURFACE), TEXT, BORDER),
        button::Status::Disabled => button_base(Some(SURFACE), TEXT_DIM.scale_alpha(0.5), BORDER.scale_alpha(0.5)),
    }
}

/// Links, list rows and cards: no chrome until hovered.
pub fn ghost(_: &Theme, status: button::Status) -> button::Style {
    match status {
        button::Status::Active => button_base(None, TEXT, Color::TRANSPARENT),
        button::Status::Hovered => button_base(Some(Color::WHITE.scale_alpha(0.05)), TEXT, Color::TRANSPARENT),
        button::Status::Pressed => button_base(Some(Color::WHITE.scale_alpha(0.08)), TEXT, Color::TRANSPARENT),
        button::Status::Disabled => button_base(None, TEXT_DIM.scale_alpha(0.5), Color::TRANSPARENT),
    }
}

/// Cover cards: no background at all (the cover itself reacts to hover).
pub fn bare(_: &Theme, status: button::Status) -> button::Style {
    let fg = if matches!(status, button::Status::Hovered) { Color::WHITE } else { TEXT };
    button_base(None, fg, Color::TRANSPARENT)
}

pub fn danger(_: &Theme, status: button::Status) -> button::Style {
    match status {
        button::Status::Hovered => button_base(Some(DANGER.scale_alpha(0.25)), DANGER, DANGER.scale_alpha(0.6)),
        button::Status::Disabled => button_base(None, DANGER.scale_alpha(0.4), DANGER.scale_alpha(0.2)),
        _ => button_base(Some(DANGER.scale_alpha(0.12)), DANGER, DANGER.scale_alpha(0.4)),
    }
}

/// A selectable pill (category filters, sort choices).
pub fn chip(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered);
        let mut st = if selected {
            button_base(Some(ACCENT_SOFT), lighten(ACCENT, 0.15), ACCENT.scale_alpha(0.45))
        } else if hovered {
            button_base(Some(SURFACE_HI), TEXT, BORDER)
        } else {
            button_base(None, TEXT_DIM, BORDER)
        };
        st.border.radius = 999.0.into();
        st
    }
}

/// A pill for something excluded (a filter's "not this").
pub fn chip_excluded(_: &Theme, status: button::Status) -> button::Style {
    let bg = if matches!(status, button::Status::Hovered) { DANGER.scale_alpha(0.24) } else { DANGER.scale_alpha(0.14) };
    let mut st = button_base(Some(bg), lighten(DANGER, 0.1), DANGER.scale_alpha(0.45));
    st.border.radius = 999.0.into();
    st
}

/// A top-bar tab; the moving highlight behind the active one is drawn separately.
pub fn nav_tab(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let fg = if active || matches!(status, button::Status::Hovered) { TEXT } else { TEXT_DIM };
        button_base(None, fg, Color::TRANSPARENT)
    }
}

pub fn input(_: &Theme, status: input_widget::Status) -> input_widget::Style {
    let border = match status {
        input_widget::Status::Focused { .. } => ACCENT.scale_alpha(0.8),
        input_widget::Status::Hovered => lighten(BORDER, 0.1),
        _ => BORDER,
    };
    input_widget::Style {
        background: Background::Color(SURFACE),
        border: Border { radius: RADIUS.into(), width: 1.0, color: border },
        icon: TEXT_DIM,
        placeholder: TEXT_DIM.scale_alpha(0.8),
        value: TEXT,
        selection: ACCENT.scale_alpha(0.35),
    }
}

/// A themed text field.
pub fn text_input<'a>(placeholder: &str, value: &str) -> input_widget::TextInput<'a, Message> {
    iced::widget::text_input(placeholder, value).style(input).padding([8, 12])
}

pub fn select(_: &Theme, status: pick_list::Status) -> pick_list::Style {
    let border = if matches!(status, pick_list::Status::Hovered | pick_list::Status::Opened { .. }) { lighten(BORDER, 0.1) } else { BORDER };
    pick_list::Style {
        text_color: TEXT,
        placeholder_color: TEXT_DIM,
        handle_color: TEXT_DIM,
        background: Background::Color(SURFACE),
        border: Border { radius: RADIUS.into(), width: 1.0, color: border },
    }
}

/// A raised panel.
pub fn surface(_: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(SURFACE)),
        border: Border { radius: 14.0.into(), width: 1.0, color: BORDER },
        ..container::Style::default()
    }
}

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
    container(text(label).size(12).color(Color::WHITE).font(BOLD))
        .padding([2, 7])
        .style(|_: &Theme| container::Style {
            background: Some(Background::Color(ACCENT)),
            border: Border { radius: 999.0.into(), ..Border::default() },
            shadow: Shadow { color: Color::BLACK.scale_alpha(0.4), offset: Vector::new(0.0, 2.0), blur_radius: 6.0 },
            ..container::Style::default()
        })
        .into()
}

pub const BOLD: iced::Font = iced::Font { weight: iced::font::Weight::Bold, ..iced::Font::DEFAULT };
pub const SEMIBOLD: iced::Font = iced::Font { weight: iced::font::Weight::Semibold, ..iced::Font::DEFAULT };

pub fn card<'a>(content: impl Into<Element<'a, Message>>) -> container::Container<'a, Message> {
    container(content).padding(18).style(surface)
}

pub fn muted<'a>(s: impl text::IntoFragment<'a>) -> text::Text<'a> {
    text(s).size(13).color(TEXT_DIM)
}

pub fn section_title<'a>(s: impl text::IntoFragment<'a>) -> text::Text<'a> {
    text(s).size(20).font(SEMIBOLD)
}

/// A large screen heading.
pub fn heading<'a>(s: impl text::IntoFragment<'a>) -> text::Text<'a> {
    text(s).size(28).font(BOLD)
}

pub fn link_button<'a>(label: &'a str, msg: Message) -> button::Button<'a, Message> {
    button(text(label).size(14)).on_press(msg).style(ghost)
}

pub fn empty_state<'a>(title: &'a str, body: &'a str) -> Element<'a, Message> {
    container(column![text(title).size(20).font(SEMIBOLD), muted(body)].spacing(8).align_x(Alignment::Center))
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

/// "45 seconds", "2 minutes", "1 hour".
pub fn duration_words(secs: u64) -> String {
    let (n, unit) = if secs < 90 { (secs, "second") } else if secs < 5400 { (secs.div_ceil(60), "minute") } else { (secs.div_ceil(3600), "hour") };
    format!("{n} {unit}{}", if n == 1 { "" } else { "s" })
}
