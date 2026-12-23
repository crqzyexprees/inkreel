//! Edit info: the form on a manga's page for the person's own title, author, artist, status,
//! tags, description and cover. It takes the page's place while it's open.

use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::Instant,
};

use iced::{
    Alignment, Element, Length, Task,
    widget::{button, column, container, image::Handle, pick_list, row, scrollable, space, text_editor},
};
use inkreel_core::{CustomCover, MangaEdit, library::MangaDetails};

use crate::{
    app::{App, CoverKey, CoverState, Message, Screen, Session},
    covers::{self, CustomSource},
    screens::library::cover_view,
    ui,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Title,
    Author,
    Artist,
    Status,
    Tags,
    Description,
    Cover,
}

impl Field {
    pub const ALL: [Field; 7] =
        [Field::Title, Field::Author, Field::Artist, Field::Status, Field::Tags, Field::Description, Field::Cover];
}

/// The status menu. "Unknown" is only there when that's what the Source says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatusChoice(pub i32);

impl std::fmt::Display for StatusChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(ui::status_label(self.0))
    }
}

pub struct State {
    /// Tells this form's answers (a picture still loading) from an earlier form's.
    form: u64,
    /// What the Source said when the form opened.
    source: MangaDetails,
    before: MangaEdit,
    pub title: String,
    pub author: String,
    pub artist: String,
    pub status: i32,
    pub tags: Vec<String>,
    pub new_tag: String,
    pub description: text_editor::Content,
    /// The description as put into the box, and that same text as the box gives it back (it
    /// may change line endings), to tell whether it was typed in.
    description_was: (String, String),
    cover: Option<CustomCover>,
    /// A newly picked cover's picture, saved with the form.
    picked: Option<Vec<u8>>,
    /// The cover shown here once it's no longer the manga's current one.
    preview: Option<CoverState>,
    /// The web address box, when open.
    address: Option<String>,
    loading_picture: bool,
    error: Option<String>,
    confirm_discard: bool,
}

#[derive(Clone, Debug)]
pub enum Msg {
    Title(String),
    Author(String),
    Artist(String),
    Status(StatusChoice),
    Description(text_editor::Action),
    NewTag(String),
    AddTag,
    RemoveTag(usize),
    /// Put the Source's value back.
    Reset(Field),
    ResetAll,
    PickFile,
    FilePicked(Option<PathBuf>),
    ShowAddress,
    Address(String),
    UseAddress,
    PictureLoaded(u64, CustomCover, Result<Vec<u8>, String>),
    Save,
    /// Close without saving; asks first when something changed.
    Cancel,
    Discard,
    KeepEditing,
}

impl State {
    pub fn new(source: MangaDetails, edit: MangaEdit) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let before = edit.cleaned(&source);
        let shown = |edit: &Option<String>, source: &Option<String>| edit.clone().or_else(|| source.clone()).unwrap_or_default();
        let mut state = Self {
            form: NEXT.fetch_add(1, Ordering::Relaxed),
            title: before.title.clone().unwrap_or_else(|| source.title.clone()),
            author: shown(&before.author, &source.author),
            artist: shown(&before.artist, &source.artist),
            status: before.status.unwrap_or(source.status),
            tags: before.genre.clone().unwrap_or_else(|| source.genre.clone()),
            new_tag: String::new(),
            description: text_editor::Content::new(),
            description_was: Default::default(),
            cover: before.cover.clone(),
            picked: None,
            preview: None,
            address: None,
            loading_picture: false,
            error: None,
            confirm_discard: false,
            source,
            before,
        };
        state.set_description(shown(&state.before.description, &state.source.description));
        state
    }

    fn set_description(&mut self, text: String) {
        self.description = text_editor::Content::with_text(&text);
        self.description_was = (text, self.description.text());
    }

    fn description_text(&self) -> String {
        let now = self.description.text();
        if now == self.description_was.1 { self.description_was.0.clone() } else { now }
    }

    /// The edits as the form has them; fields that say what the Source said aren't edits.
    pub fn to_edit(&self) -> MangaEdit {
        MangaEdit {
            title: Some(self.title.clone()),
            author: Some(self.author.clone()),
            artist: Some(self.artist.clone()),
            description: Some(self.description_text()),
            genre: Some(self.tags.clone()),
            status: Some(self.status),
            cover: self.cover.clone(),
        }
        .cleaned(&self.source)
    }

    pub fn changed(&self) -> bool {
        self.picked.is_some() || !self.new_tag.trim().is_empty() || self.to_edit() != self.before
    }

    /// Whether this field is the person's rather than the Source's.
    fn edited(&self, field: Field) -> bool {
        let e = self.to_edit();
        match field {
            Field::Title => e.title.is_some(),
            Field::Author => e.author.is_some(),
            Field::Artist => e.artist.is_some(),
            Field::Status => e.status.is_some(),
            Field::Tags => e.genre.is_some(),
            Field::Description => e.description.is_some(),
            Field::Cover => e.cover.is_some(),
        }
    }

    pub fn reset(&mut self, field: Field) {
        match field {
            Field::Title => self.title = self.source.title.clone(),
            Field::Author => self.author = self.source.author.clone().unwrap_or_default(),
            Field::Artist => self.artist = self.source.artist.clone().unwrap_or_default(),
            Field::Status => self.status = self.source.status,
            Field::Tags => {
                self.tags = self.source.genre.clone();
                self.new_tag.clear();
            }
            Field::Description => self.set_description(self.source.description.clone().unwrap_or_default()),
            Field::Cover => {
                self.cover = None;
                self.picked = None;
                self.address = None;
            }
        }
    }

    /// Add what's in the tag box: several at once with commas, leaving out ones already there.
    pub fn add_tags(&mut self) {
        for t in std::mem::take(&mut self.new_tag).split(',').map(str::trim).filter(|t| !t.is_empty()) {
            if !self.tags.iter().any(|x| x.to_lowercase() == t.to_lowercase()) {
                self.tags.push(t.to_owned());
            }
        }
    }

    fn status_choices(&self) -> Vec<StatusChoice> {
        let from = if self.source.status == 0 { 0 } else { 1 };
        (from..=6).map(StatusChoice).collect()
    }
}

impl App {
    /// Open the form for the manga whose page is showing.
    pub fn open_edit_info(&mut self) {
        let (Screen::Manga(m), Some(s)) = (&mut self.screen, &self.session) else { return };
        if let (Ok(Some(source)), Ok(edit)) = (s.store.source_details(m.entry.id), s.store.manga_edit(m.entry.id)) {
            m.edit = Some(State::new(source, edit));
        }
    }

    pub fn update_edit_info(&mut self, msg: Msg) -> Task<Message> {
        let (Screen::Manga(m), Some(s)) = (&mut self.screen, &mut self.session) else { return Task::none() };
        let id = m.entry.id;
        let Some(state) = &mut m.edit else { return Task::none() };
        match msg {
            Msg::Title(v) => state.title = v,
            Msg::Author(v) => state.author = v,
            Msg::Artist(v) => state.artist = v,
            Msg::Status(v) => state.status = v.0,
            Msg::Description(action) => state.description.perform(action),
            Msg::NewTag(v) => state.new_tag = v,
            Msg::AddTag => state.add_tags(),
            Msg::RemoveTag(i) => {
                if i < state.tags.len() {
                    state.tags.remove(i);
                }
            }
            Msg::Reset(field) => {
                state.reset(field);
                if field == Field::Cover {
                    state.preview = Some(source_cover(s, id));
                }
            }
            Msg::ResetAll => {
                Field::ALL.into_iter().for_each(|f| state.reset(f));
                state.preview = Some(source_cover(s, id));
            }
            Msg::PickFile => {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .set_title("Choose a cover")
                            .add_filter("Pictures", &["jpg", "jpeg", "png", "webp", "avif", "gif", "bmp"])
                            .pick_file()
                            .await
                            .map(|f| f.path().to_path_buf())
                    },
                    |p| Message::EditInfo(Msg::FilePicked(p)),
                );
            }
            Msg::FilePicked(None) => {}
            Msg::FilePicked(Some(path)) => return state.load_picture(CustomCover::File, CustomSource::File(path)),
            Msg::ShowAddress => {
                state.address = match state.address {
                    Some(_) => None,
                    None => Some(if let Some(CustomCover::Url(u)) = &state.cover { u.clone() } else { String::new() }),
                }
            }
            Msg::Address(v) => state.address = Some(v),
            Msg::UseAddress => {
                let url = state.address.as_deref().unwrap_or_default().trim().to_owned();
                if !url.is_empty() {
                    return state.load_picture(CustomCover::Url(url.clone()), CustomSource::Url(url));
                }
            }
            Msg::PictureLoaded(form, cover, result) if form == state.form => {
                state.loading_picture = false;
                match result {
                    Ok(jpeg) => {
                        state.preview = Some(CoverState::Ready(Handle::from_bytes(jpeg.clone()), Instant::now()));
                        state.picked = Some(jpeg);
                        state.cover = Some(cover);
                        state.address = None;
                    }
                    Err(e) => state.error = Some(e),
                }
            }
            Msg::PictureLoaded(..) => {}
            Msg::Save => {
                // A tag typed but not added yet counts.
                state.add_tags();
                let edit = state.to_edit();
                let cover_changed = state.picked.is_some() || edit.cover != state.before.cover;
                let saved = s.store.set_manga_edit(id, &edit).and_then(|()| match &state.picked {
                    Some(jpeg) if edit.cover.is_some() => s.store.save_custom_cover(id, jpeg),
                    _ => Ok(()),
                });
                if let Err(e) = saved {
                    state.error = Some(format!("Couldn't save: {e}"));
                    return Task::none();
                }
                let picked = state.picked.take();
                m.edit = None;
                m.reload(&s.store);
                s.reload_library();
                if cover_changed {
                    let key = CoverKey::Manga(id);
                    s.covers.remove(&key);
                    match picked.filter(|_| m.entry.custom_cover.is_some()) {
                        Some(jpeg) => drop(s.covers.insert(key, CoverState::Ready(Handle::from_bytes(jpeg), Instant::now()))),
                        None => return Task::done(Message::WantCover(key)),
                    }
                }
            }
            Msg::Cancel if state.changed() => state.confirm_discard = true,
            Msg::Cancel | Msg::Discard => m.edit = None,
            Msg::KeepEditing => state.confirm_discard = false,
        }
        Task::none()
    }
}

impl State {
    fn load_picture(&mut self, cover: CustomCover, from: CustomSource) -> Task<Message> {
        self.loading_picture = true;
        self.error = None;
        let form = self.form;
        Task::perform(covers::custom_picture(from), move |r| Message::EditInfo(Msg::PictureLoaded(form, cover.clone(), r)))
    }
}

/// The Source's own cover, if it has been loaded before (else its place shows the title).
fn source_cover(s: &Session, id: i64) -> CoverState {
    match std::fs::read(s.store.covers_dir().join(format!("{id}.jpg"))) {
        Ok(b) => CoverState::Ready(Handle::from_bytes(b), Instant::now()),
        Err(_) => CoverState::Failed(Instant::now()),
    }
}

fn send(m: Msg) -> Message {
    Message::EditInfo(m)
}

pub fn view<'a>(state: &'a State, s: &'a Session, id: i64) -> Element<'a, Message> {
    let mut top = row![ui::heading("Edit info"), space().width(Length::Fill)].spacing(10).align_y(Alignment::Center);
    top = if state.confirm_discard {
        top.push(ui::text("Discard your changes?").size(15))
            .push(button(ui::text("Discard")).on_press(send(Msg::Discard)).style(ui::danger))
            .push(button(ui::text("Keep editing")).on_press(send(Msg::KeepEditing)).style(ui::secondary))
    } else {
        top.push(button(ui::text("Cancel")).on_press(send(Msg::Cancel)).style(ui::secondary))
            .push(button(ui::text("Save")).on_press_maybe((!state.loading_picture).then_some(send(Msg::Save))).style(ui::primary))
    };

    let preview = state.preview.as_ref().or_else(|| s.cover(CoverKey::Manga(id)));
    let mut cover = column![
        container(cover_view(preview, &state.title)).width(210).height(310),
        button(ui::text(if state.loading_picture { "Loading…" } else { "Choose picture…" }).size(14))
            .on_press_maybe((!state.loading_picture).then_some(send(Msg::PickFile)))
            .style(ui::secondary),
        ui::link_button("From web address…", send(Msg::ShowAddress)),
    ]
    .spacing(8)
    .width(210);
    if let Some(address) = &state.address {
        cover = cover.push(
            ui::text_input("https://…", address).on_input(|v| send(Msg::Address(v))).on_submit(send(Msg::UseAddress)).size(14),
        );
        cover = cover.push(
            button(ui::text("Use this address").size(14))
                .on_press_maybe((!state.loading_picture && !address.trim().is_empty()).then_some(send(Msg::UseAddress)))
                .style(ui::secondary),
        );
    }
    if let Some(e) = &state.error {
        cover = cover.push(ui::text(e).size(13).color(ui::look().danger));
    }
    if state.edited(Field::Cover) {
        cover = cover.push(ui::link_button("Use the Source's cover", send(Msg::Reset(Field::Cover))));
    }

    let line = |label: &'static str, field: Field, input: Element<'a, Message>| {
        row![
            container(ui::muted(label)).width(90).padding(iced::Padding::ZERO.top(9)),
            container(input).width(Length::Fill),
            reset_button(state.edited(field), field),
        ]
        .spacing(10)
    };
    let source = |v: &'a Option<String>| v.as_deref().unwrap_or("The Source doesn't say");
    let mut tags = row![].spacing(6).align_y(Alignment::Center);
    for (i, t) in state.tags.iter().enumerate() {
        tags = tags.push(
            button(ui::text(format!("{t}  ×")).size(13)).on_press(send(Msg::RemoveTag(i))).padding([4, 10]).style(ui::chip(false)),
        );
    }
    let tags = column![
        tags.wrap(),
        row![
            ui::text_input("Add tags, separated by commas", &state.new_tag)
                .on_input(|v| send(Msg::NewTag(v)))
                .on_submit(send(Msg::AddTag)),
            button(ui::text("Add")).on_press_maybe((!state.new_tag.trim().is_empty()).then_some(send(Msg::AddTag))).style(ui::secondary),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    ]
    .spacing(8);
    let fields = column![
        line("Title", Field::Title, ui::text_input(&state.source.title, &state.title).on_input(|v| send(Msg::Title(v))).into()),
        line("Author", Field::Author, ui::text_input(source(&state.source.author), &state.author).on_input(|v| send(Msg::Author(v))).into()),
        line("Artist", Field::Artist, ui::text_input(source(&state.source.artist), &state.artist).on_input(|v| send(Msg::Artist(v))).into()),
        line(
            "Status",
            Field::Status,
            column![
                pick_list(state.status_choices(), Some(StatusChoice(state.status)), |v| send(Msg::Status(v)))
                    .style(ui::select)
                    .font(ui::look().font),
                ui::muted("Only changes what you see. New chapters are checked by the Source's status.").size(12),
            ]
            .spacing(4)
            .into(),
        ),
        line("Tags", Field::Tags, tags.into()),
        line(
            "Description",
            Field::Description,
            text_editor(&state.description)
                .placeholder(source(&state.source.description))
                .on_action(|a| send(Msg::Description(a)))
                .font(ui::look().font)
                .size(14)
                .padding(12)
                .min_height(160.0)
                .max_height(360.0)
                .style(ui::editor)
                .into(),
        ),
        row![
            space().width(Length::Fill),
            button(ui::text("Reset all").size(14))
                .on_press_maybe(Field::ALL.into_iter().any(|f| state.edited(f)).then_some(send(Msg::ResetAll)))
                .style(ui::ghost),
        ],
    ]
    .spacing(14);

    column![
        container(top).padding([12, 28]),
        scrollable(row![cover, fields.width(Length::Fill).max_width(900)].spacing(24).padding([8, 28])).height(Length::Fill),
    ]
    .into()
}

/// ↺ beside a field: greyed out while the field is the Source's.
fn reset_button<'a>(edited: bool, field: Field) -> Element<'a, Message> {
    iced::widget::tooltip(
        button(ui::text("↺").size(18)).on_press_maybe(edited.then_some(send(Msg::Reset(field)))).padding([4, 10]).style(ui::ghost),
        container(ui::text("Use the Source's").size(12)).padding([4, 8]).style(ui::surface),
        iced::widget::tooltip::Position::Left,
    )
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source() -> MangaDetails {
        MangaDetails {
            title: "Orig ".into(),
            author: Some("A. Uthor".into()),
            description: Some("Line one\r\nLine two\n\n".into()),
            genre: vec!["Action".into(), "action".into(), " Drama ".into()],
            status: 1,
            thumbnail_url: Some("https://source/c.jpg".into()),
            ..Default::default()
        }
    }

    #[test]
    fn untouched_fields_are_never_edits() {
        // Whatever odd text the Source has, opening and saving the form edits nothing.
        let s = State::new(source(), MangaEdit::default());
        assert_eq!(s.to_edit(), MangaEdit::default());
        assert!(!s.changed());
        // The Source renames it while the form is open: only what was typed is kept.
        let mut s = State::new(source(), MangaEdit::default());
        s.author = "Me".into();
        let renamed = MangaDetails { title: "New name".into(), ..source() };
        assert_eq!(s.to_edit().cleaned(&renamed), MangaEdit { author: Some("Me".into()), ..Default::default() });
    }

    #[test]
    fn typing_and_resetting() {
        let kept = MangaEdit { title: Some("Mine".into()), description: Some("Text".into()), status: Some(2), ..Default::default() };
        let mut s = State::new(source(), kept.clone());
        assert_eq!((s.title.as_str(), s.description.text().trim(), s.status), ("Mine", "Text", 2));
        assert!(!s.changed() && s.edited(Field::Title) && !s.edited(Field::Author));
        s.description.perform(text_editor::Action::SelectAll);
        s.description.perform(text_editor::Action::Edit(text_editor::Edit::Paste(std::sync::Arc::new("Typed".into()))));
        assert_eq!(s.to_edit(), MangaEdit { description: Some("Typed".into()), ..kept.clone() });
        assert!(s.changed());
        s.reset(Field::Description);
        assert_eq!(s.to_edit(), MangaEdit { description: None, ..kept });
        // A blank field is the Source's again.
        s.title = "  ".into();
        assert!(!s.edited(Field::Title));
        s.tags.clear();
        s.cover = Some(CustomCover::File);
        Field::ALL.into_iter().for_each(|f| s.reset(f));
        assert!(s.to_edit().is_empty() && s.changed(), "back to the Source's, which still needs saving");
    }

    #[test]
    fn tags_by_comma_without_repeats() {
        let mut s = State::new(MangaDetails { genre: vec!["Action".into()], ..source() }, MangaEdit::default());
        s.new_tag = " slow burn, ACTION ,, Drama,drama".into();
        assert!(s.changed(), "typed but not added yet");
        s.add_tags();
        assert_eq!(s.tags, ["Action", "slow burn", "Drama"]);
        assert!(s.new_tag.is_empty());
    }

    #[test]
    fn unknown_status_only_when_the_source_says_so() {
        let choices = |status| State::new(MangaDetails { status, ..source() }, MangaEdit::default()).status_choices();
        assert!(!choices(1).contains(&StatusChoice(0)));
        assert!(choices(0).contains(&StatusChoice(0)));
    }
}
