//! Inkreel's look: the palette and theme, widget styles shared by every screen, and small
//! view helpers. Screens use these instead of iced's stock styles so the app looks consistent.

use std::sync::{
    LazyLock,
    atomic::{AtomicU8, Ordering},
};

use iced::{
    Alignment, Font, Background, Border, Color, Element, Length, Shadow, Theme, Vector,
    theme::Palette,
    font::{Family, Weight},
    widget::{button, column, container, pick_list, text as iced_text, text_editor, text_input as input_widget},
};

use crate::app::Message;

// ---- themes --------------------------------------------------------------------------------

/// The app's look: today's Dark, or Book (paper, ink and a bookmark-red accent).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemeKind {
    #[default]
    Dark,
    Book,
}

impl ThemeKind {
    pub const ALL: [ThemeKind; 2] = [ThemeKind::Dark, ThemeKind::Book];

    /// How it is stored in settings.
    pub fn key(self) -> &'static str {
        match self {
            ThemeKind::Dark => "dark",
            ThemeKind::Book => "book",
        }
    }

    /// Anything unknown is Dark.
    pub fn from_key(s: &str) -> ThemeKind {
        ThemeKind::ALL.into_iter().find(|k| k.key() == s).unwrap_or_default()
    }

    pub fn label(self) -> &'static str {
        match self {
            ThemeKind::Dark => "Dark",
            ThemeKind::Book => "Book",
        }
    }
}

/// One theme's colours and shapes. Screens read the current one through [`look`].
pub struct Look {
    pub bg: Color,
    /// Raised surfaces: cards, menus.
    pub surface: Color,
    /// Hovered or selected surfaces.
    pub surface_hi: Color,
    pub border: Color,
    pub text: Color,
    pub text_dim: Color,
    pub accent: Color,
    pub accent_soft: Color,
    pub success: Color,
    pub warning: Color,
    pub danger: Color,
    /// The top bar.
    pub bar: Color,
    /// The manga reader's own top bar.
    pub reader_bar: Color,
    /// Behind the manga reader's pages.
    pub reader_bg: Color,
    /// The strongest text: a hovered cover's title, the ring around the chosen colour.
    pub strong: Color,
    /// Washes laid over surfaces (hover, pressed, progress tracks): white on Dark, ink on Book.
    pub tint: Color,
    /// Shadows: this colour, at the strength a call site asks for times `shadow_strength`.
    pub shadow: Color,
    pub shadow_strength: f32,
    /// Primary buttons glow in their own colour.
    pub glow: bool,
    /// Hover and selection shades go lighter (dark themes) or darker (light ones).
    pub dark: bool,
    /// Within-a-chapter progress bars.
    pub chapter_bar: Color,
    pub radius: f32,
    pub card_radius: f32,
    pub cover_radius: f32,
    /// How far a cover sits inside its frame, so the frame shows as a page edge (0 = none).
    pub cover_edge: f32,
    /// The active top-bar tab: a ribbon underline only (true), or a pill with an underline.
    pub ribbon: bool,
    /// Text: regular, for headings and labels, for emphasis.
    pub font: Font,
    pub semibold: Font,
    pub bold: Font,
}

const fn hex(rgb: u32) -> Color {
    Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

pub const DARK: Look = Look {
    bg: Color::from_rgb(0.055, 0.059, 0.075),
    surface: Color::from_rgb(0.086, 0.094, 0.118),
    surface_hi: Color::from_rgb(0.125, 0.133, 0.165),
    border: Color::from_rgb(0.165, 0.176, 0.212),
    text: Color::from_rgb(0.906, 0.910, 0.933),
    text_dim: Color::from_rgb(0.584, 0.600, 0.659),
    accent: Color::from_rgb(1.0, 0.365, 0.478),
    accent_soft: Color::from_rgba(1.0, 0.365, 0.478, 0.16),
    success: Color::from_rgb(0.239, 0.839, 0.549),
    warning: Color::from_rgb(0.969, 0.725, 0.333),
    danger: Color::from_rgb(1.0, 0.353, 0.373),
    bar: Color::from_rgb(0.086, 0.094, 0.118),
    reader_bar: hex(0x232630),
    reader_bg: Color::from_rgb8(14, 14, 18),
    strong: Color::WHITE,
    tint: Color::WHITE,
    shadow: Color::BLACK,
    shadow_strength: 1.0,
    glow: true,
    dark: true,
    chapter_bar: Color::from_rgb(0.98, 0.70, 0.40),
    radius: 10.0,
    card_radius: 14.0,
    cover_radius: 12.0,
    cover_edge: 0.0,
    ribbon: false,
    font: Font::DEFAULT,
    semibold: Font { weight: Weight::Semibold, ..Font::DEFAULT },
    bold: Font { weight: Weight::Bold, ..Font::DEFAULT },
};

/// Paper and ink, the novel reader's Book paper; a bookmark-red accent.
pub const BOOK: Look = Look {
    bg: hex(0xf3e9d2),
    surface: hex(0xf8f1e1),
    surface_hi: hex(0xeadcbf),
    border: hex(0xd8c9a8),
    text: hex(0x2f2418),
    text_dim: hex(0x6b5a46),
    accent: hex(0x9b3426),
    accent_soft: Color::from_rgba(0x9b as f32 / 255.0, 0x34 as f32 / 255.0, 0x26 as f32 / 255.0, 0.12),
    success: hex(0x3f6b3a),
    warning: hex(0x8a500f),
    danger: hex(0xa32a20),
    bar: hex(0xe8dbbd),
    reader_bar: hex(0xe8dbbd),
    reader_bg: hex(0xf3e9d2),
    strong: hex(0x1d150d),
    tint: hex(0x2f2418),
    shadow: Color::from_rgb8(60, 40, 20),
    shadow_strength: 0.45,
    glow: false,
    dark: false,
    chapter_bar: hex(0x8a500f),
    radius: 4.0,
    card_radius: 6.0,
    cover_radius: 4.0,
    cover_edge: 1.0,
    ribbon: true,
    font: LITERATA,
    semibold: Font { weight: Weight::Semibold, ..LITERATA },
    bold: Font { weight: Weight::Bold, ..LITERATA },
};

/// Literata (Google's reading typeface, SIL OFL 1.1), bundled in `assets/fonts` and loaded at start.
const LITERATA: Font = Font { family: Family::Name("Literata"), ..Font::DEFAULT };
/// The bundled font files, for `iced::application(...).font(...)`.
pub const FONT_FILES: [&[u8]; 3] = [
    include_bytes!("../../assets/fonts/Literata-Regular.ttf"),
    include_bytes!("../../assets/fonts/Literata-SemiBold.ttf"),
    include_bytes!("../../assets/fonts/Literata-Bold.ttf"),
];

static CURRENT: AtomicU8 = AtomicU8::new(0);

/// Switch the whole app's look; the next frame draws in it.
pub fn set_theme(kind: ThemeKind) {
    CURRENT.store(kind as u8, Ordering::Relaxed);
}

pub fn theme_kind() -> ThemeKind {
    if CURRENT.load(Ordering::Relaxed) == ThemeKind::Book as u8 { ThemeKind::Book } else { ThemeKind::Dark }
}

pub fn look() -> &'static Look {
    match theme_kind() {
        ThemeKind::Dark => &DARK,
        ThemeKind::Book => &BOOK,
    }
}

/// iced's own theme (menus, scrollbars and other stock widgets) from the current look.
pub fn theme() -> Theme {
    theme_for(theme_kind())
}

/// `kind`'s iced theme, built once: iced asks for it on every redraw.
fn theme_for(kind: ThemeKind) -> Theme {
    fn build(name: &str, l: &Look) -> Theme {
        Theme::custom(
            name.to_owned(),
            Palette { background: l.bg, text: l.text, primary: l.accent, success: l.success, warning: l.warning, danger: l.danger },
        )
    }
    static DARK_THEME: LazyLock<Theme> = LazyLock::new(|| build("Inkreel", &DARK));
    static BOOK_THEME: LazyLock<Theme> = LazyLock::new(|| build("Inkreel Book", &BOOK));
    match kind {
        ThemeKind::Dark => DARK_THEME.clone(),
        ThemeKind::Book => BOOK_THEME.clone(),
    }
}

/// A shadow colour at `alpha` (softened on Book).
pub fn shadow(alpha: f32) -> Color {
    look().shadow.scale_alpha(alpha * look().shadow_strength)
}

/// Lighter on dark themes, darker on light ones: hover and selection shades.
pub fn shade(c: Color, by: f32) -> Color {
    if look().dark { lighten(c, by) } else { darken(c, by) }
}

fn darken(c: Color, by: f32) -> Color {
    Color { r: (c.r - by).max(0.0), g: (c.g - by).max(0.0), b: (c.b - by).max(0.0), a: c.a }
}

fn lighten(c: Color, by: f32) -> Color {
    Color { r: (c.r + by).min(1.0), g: (c.g + by).min(1.0), b: (c.b + by).min(1.0), a: c.a }
}

// ---- widget styles ----------------------------------------------------------------------------

/// The primary button's glow, on themes that have one.
fn glow(s: Shadow) -> Shadow {
    if look().glow { s } else { Shadow::default() }
}

fn button_base(bg: Option<Color>, fg: Color, border: Color) -> button::Style {
    button::Style {
        background: bg.map(Background::Color),
        text_color: fg,
        border: Border { radius: look().radius.into(), width: if border.a > 0.0 { 1.0 } else { 0.0 }, color: border },
        shadow: Shadow::default(),
        snap: true,
    }
}

/// The main action on a screen.
pub fn primary(_: &Theme, status: button::Status) -> button::Style {
    match status {
        button::Status::Active => button::Style {
            shadow: glow(Shadow { color: look().accent.scale_alpha(0.25), offset: Vector::new(0.0, 4.0), blur_radius: 14.0 }),
            ..button_base(Some(look().accent), Color::WHITE, Color::TRANSPARENT)
        },
        button::Status::Hovered => button::Style {
            shadow: glow(Shadow { color: look().accent.scale_alpha(0.4), offset: Vector::new(0.0, 6.0), blur_radius: 20.0 }),
            ..button_base(Some(shade(look().accent, 0.06)), Color::WHITE, Color::TRANSPARENT)
        },
        button::Status::Pressed => button_base(Some(look().accent.scale_alpha(0.85)), Color::WHITE, Color::TRANSPARENT),
        // White on faded accent only reads on a dark page; on paper a disabled button goes quiet.
        button::Status::Disabled if look().dark => button_base(Some(look().accent.scale_alpha(0.3)), Color::WHITE.scale_alpha(0.5), Color::TRANSPARENT),
        button::Status::Disabled => button_base(Some(look().surface_hi), look().text_dim, look().border),
    }
}

/// Other actions: quiet raised buttons.
pub fn secondary(_: &Theme, status: button::Status) -> button::Style {
    match status {
        button::Status::Active => button_base(Some(look().surface_hi), look().text, look().border),
        button::Status::Hovered => button_base(Some(shade(look().surface_hi, 0.04)), look().text, shade(look().border, 0.08)),
        button::Status::Pressed => button_base(Some(look().surface), look().text, look().border),
        button::Status::Disabled => button_base(Some(look().surface), look().text_dim.scale_alpha(0.5), look().border.scale_alpha(0.5)),
    }
}

/// Links, list rows and cards: no chrome until hovered.
pub fn ghost(_: &Theme, status: button::Status) -> button::Style {
    match status {
        button::Status::Active => button_base(None, look().text, Color::TRANSPARENT),
        button::Status::Hovered => button_base(Some(look().tint.scale_alpha(0.05)), look().text, Color::TRANSPARENT),
        button::Status::Pressed => button_base(Some(look().tint.scale_alpha(0.08)), look().text, Color::TRANSPARENT),
        button::Status::Disabled => button_base(None, look().text_dim.scale_alpha(0.5), Color::TRANSPARENT),
    }
}

/// Cover cards: no background at all (the cover itself reacts to hover).
pub fn bare(_: &Theme, status: button::Status) -> button::Style {
    let fg = if matches!(status, button::Status::Hovered) { look().strong } else { look().text };
    button_base(None, fg, Color::TRANSPARENT)
}

pub fn danger(_: &Theme, status: button::Status) -> button::Style {
    match status {
        button::Status::Hovered => button_base(Some(look().danger.scale_alpha(0.25)), look().danger, look().danger.scale_alpha(0.6)),
        button::Status::Disabled => button_base(None, look().danger.scale_alpha(0.4), look().danger.scale_alpha(0.2)),
        _ => button_base(Some(look().danger.scale_alpha(0.12)), look().danger, look().danger.scale_alpha(0.4)),
    }
}

/// A selectable pill (category filters, sort choices).
pub fn chip(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered);
        let mut st = if selected {
            button_base(Some(look().accent_soft), shade(look().accent, 0.15), look().accent.scale_alpha(0.45))
        } else if hovered {
            button_base(Some(look().surface_hi), look().text, look().border)
        } else {
            button_base(None, look().text_dim, look().border)
        };
        st.border.radius = 999.0.into();
        st
    }
}

/// A pill for something excluded (a filter's "not this").
pub fn chip_excluded(_: &Theme, status: button::Status) -> button::Style {
    let bg = if matches!(status, button::Status::Hovered) { look().danger.scale_alpha(0.24) } else { look().danger.scale_alpha(0.14) };
    let mut st = button_base(Some(bg), shade(look().danger, 0.1), look().danger.scale_alpha(0.45));
    st.border.radius = 999.0.into();
    st
}

/// A top-bar tab; the moving highlight behind the active one is drawn separately.
pub fn nav_tab(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let fg = if active || matches!(status, button::Status::Hovered) { look().text } else { look().text_dim };
        button_base(None, fg, Color::TRANSPARENT)
    }
}

pub fn input(_: &Theme, status: input_widget::Status) -> input_widget::Style {
    let border = match status {
        input_widget::Status::Focused { .. } => look().accent.scale_alpha(0.8),
        input_widget::Status::Hovered => shade(look().border, 0.1),
        _ => look().border,
    };
    input_widget::Style {
        background: Background::Color(look().surface),
        border: Border { radius: look().radius.into(), width: 1.0, color: border },
        icon: look().text_dim,
        placeholder: look().text_dim.scale_alpha(0.8),
        value: look().text,
        selection: look().accent.scale_alpha(0.35),
    }
}

/// A themed text field.
pub fn text_input<'a>(placeholder: &str, value: &str) -> input_widget::TextInput<'a, Message> {
    iced::widget::text_input(placeholder, value).style(input).font(look().font).padding([8, 12])
}

/// A multi-line text box, matching [`input`].
pub fn editor(theme: &Theme, status: text_editor::Status) -> text_editor::Style {
    let s = input(
        theme,
        match status {
            text_editor::Status::Active => input_widget::Status::Active,
            text_editor::Status::Hovered => input_widget::Status::Hovered,
            text_editor::Status::Focused { is_hovered } => input_widget::Status::Focused { is_hovered },
            text_editor::Status::Disabled => input_widget::Status::Disabled,
        },
    );
    text_editor::Style { background: s.background, border: s.border, placeholder: s.placeholder, value: s.value, selection: s.selection }
}

pub fn select(_: &Theme, status: pick_list::Status) -> pick_list::Style {
    let border = if matches!(status, pick_list::Status::Hovered | pick_list::Status::Opened { .. }) { shade(look().border, 0.1) } else { look().border };
    pick_list::Style {
        text_color: look().text,
        placeholder_color: look().text_dim,
        handle_color: look().text_dim,
        background: Background::Color(look().surface),
        border: Border { radius: look().radius.into(), width: 1.0, color: border },
    }
}

/// A raised panel.
pub fn surface(_: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(look().surface)),
        border: Border { radius: look().card_radius.into(), width: 1.0, color: look().border },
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
    container(text(label).size(12).color(Color::WHITE).font(look().bold))
        .padding([2, 7])
        .style(|_: &Theme| container::Style {
            background: Some(Background::Color(look().accent)),
            border: Border { radius: 999.0.into(), ..Border::default() },
            shadow: Shadow { color: shadow(0.4), offset: Vector::new(0.0, 2.0), blur_radius: 6.0 },
            ..container::Style::default()
        })
        .into()
}

/// Text in the current theme's font. Use this instead of iced's `text`, so the font follows the theme.
pub fn text<'a>(s: impl iced_text::IntoFragment<'a>) -> iced_text::Text<'a> {
    iced_text(s).font(look().font)
}

pub fn card<'a>(content: impl Into<Element<'a, Message>>) -> container::Container<'a, Message> {
    container(content).padding(18).style(surface)
}

pub fn muted<'a>(s: impl iced_text::IntoFragment<'a>) -> iced_text::Text<'a> {
    text(s).size(13).color(look().text_dim)
}

pub fn section_title<'a>(s: impl iced_text::IntoFragment<'a>) -> iced_text::Text<'a> {
    text(s).size(20).font(look().semibold)
}

/// A large screen heading.
pub fn heading<'a>(s: impl iced_text::IntoFragment<'a>) -> iced_text::Text<'a> {
    text(s).size(28).font(look().bold)
}

pub fn link_button<'a>(label: &'a str, msg: Message) -> button::Button<'a, Message> {
    button(text(label).size(14)).on_press(msg).style(ghost)
}

pub fn empty_state<'a>(title: &'a str, body: &'a str) -> Element<'a, Message> {
    container(column![text(title).size(20).font(look().semibold), muted(body)].spacing(8).align_x(Alignment::Center))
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
pub fn card_title<'a, M: 'a>(title: impl iced_text::IntoFragment<'a>) -> Element<'a, M> {
    container(text(title).size(14).line_height(1.3).wrapping(iced_text::Wrapping::WordOrGlyph))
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

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn luminance(c: Color) -> f32 {
        let f = |x: f32| if x <= 0.03928 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) };
        0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b)
    }

    pub(crate) fn contrast(a: Color, b: Color) -> f32 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// `fg` (with its alpha) drawn over the opaque `bg`.
    pub(crate) fn over(fg: Color, bg: Color) -> Color {
        let mix = |f: f32, b: f32| f * fg.a + b * (1.0 - fg.a);
        Color::from_rgb(mix(fg.r, bg.r), mix(fg.g, bg.g), mix(fg.b, bg.b))
    }

    #[test]
    fn theme_keys_round_trip_and_unknown_is_dark() {
        for k in ThemeKind::ALL {
            assert_eq!(ThemeKind::from_key(k.key()), k);
        }
        assert_eq!(ThemeKind::from_key("neon"), ThemeKind::Dark);
        assert_eq!(ThemeKind::from_key(""), ThemeKind::Dark);
        assert_eq!((ThemeKind::Dark.label(), ThemeKind::Book.label()), ("Dark", "Book"));
    }

    #[test]
    fn dark_is_todays_look() {
        assert_eq!(DARK.bg, Color::from_rgb(0.055, 0.059, 0.075));
        assert_eq!(DARK.surface, Color::from_rgb(0.086, 0.094, 0.118));
        assert_eq!(DARK.text_dim, Color::from_rgb(0.584, 0.600, 0.659));
        assert_eq!(DARK.accent, Color::from_rgb(1.0, 0.365, 0.478));
        assert_eq!(DARK.accent_soft, Color::from_rgba(1.0, 0.365, 0.478, 0.16));
        assert_eq!(DARK.reader_bg, Color::from_rgb8(14, 14, 18));
        assert_eq!((DARK.radius, DARK.card_radius), (10.0, 14.0));
    }

    #[test]
    fn text_is_readable_in_every_theme() {
        for look in [&DARK, &BOOK] {
            for bg in [look.bg, look.surface, look.surface_hi, look.bar] {
                assert!(contrast(look.text, bg) >= 4.5, "text on {bg:?}: {}", contrast(look.text, bg));
                assert!(contrast(look.text_dim, bg) >= 4.5, "text_dim on {bg:?}: {}", contrast(look.text_dim, bg));
            }
        }
        for c in [BOOK.accent, BOOK.danger] {
            assert!(contrast(Color::WHITE, c) >= 4.5, "white on {c:?}");
        }
        for c in [BOOK.accent, BOOK.success, BOOK.warning, BOOK.danger] {
            assert!(contrast(c, BOOK.bg) >= 4.5, "{c:?} on paper");
        }
    }

    #[test]
    fn the_readers_bar_matches_the_app_bar_in_book_and_is_unchanged_in_dark() {
        assert_eq!(BOOK.reader_bar, BOOK.bar);
        // Dark's has always been iced's `background.weak`.
        let weak = theme_for(ThemeKind::Dark).extended_palette().background.weak.color;
        assert_eq!(DARK.reader_bar.into_rgba8(), weak.into_rgba8());
        for look in [&DARK, &BOOK] {
            assert!(contrast(look.text, look.reader_bar) >= 4.5);
            assert!(contrast(look.text_dim, look.reader_bar) >= 4.5);
        }
    }

    #[test]
    fn iced_themes_are_built_once_and_differ() {
        let same = |a: &Theme, b: &Theme| match (a, b) {
            (Theme::Custom(a), Theme::Custom(b)) => std::sync::Arc::ptr_eq(a, b),
            _ => false,
        };
        for k in ThemeKind::ALL {
            assert!(same(&theme_for(k), &theme_for(k)), "{k:?} was rebuilt");
        }
        assert!(!same(&theme_for(ThemeKind::Dark), &theme_for(ThemeKind::Book)));
        assert_eq!(theme_for(ThemeKind::Book).palette().background, BOOK.bg);
    }

    #[test]
    fn book_uses_literata_and_dark_the_system_font() {
        assert_eq!(DARK.font, iced::Font::DEFAULT);
        assert_eq!(DARK.bold, iced::Font { weight: iced::font::Weight::Bold, ..iced::Font::DEFAULT });
        assert_eq!(BOOK.font.family, iced::font::Family::Name("Literata"));
        assert_eq!(BOOK.font.weight, iced::font::Weight::Normal);
        assert_eq!(BOOK.semibold.weight, iced::font::Weight::Semibold);
        assert_eq!(BOOK.bold.weight, iced::font::Weight::Bold);
    }

    #[test]
    fn iced_theme_follows_the_look() {
        for k in ThemeKind::ALL {
            set_theme(k);
            assert_eq!(theme_kind(), k);
            assert_eq!(theme().palette().background, look().bg);
            assert_eq!(theme().palette().text, look().text);
            assert_eq!(theme().palette().primary, look().accent);
        }
        set_theme(ThemeKind::Dark);
    }
}
