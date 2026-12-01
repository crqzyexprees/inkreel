//! Profile picker: choose who's reading, unlock with a PIN, add a Profile (fresh or from a
//! phone Backup), and edit one (picture, name, colour, PIN, delete).
//!
//! Opened from inside a Profile (the avatar in the top bar), the picker keeps that Profile
//! open underneath so "Back" returns straight to it.

use std::path::PathBuf;

use iced::{
    Alignment, Element, Length, Task,
    widget::{button, column, container, row, scrollable, space, text},
};
use inkreel_core::{Profile, Profiles, backup::RestoreReport};

use crate::{
    app::{App, Message, Screen},
    ui,
};

/// What a correct PIN unlocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinFor {
    Open,
    Edit,
}

pub enum State {
    Pick { profiles: Vec<Profile> },
    /// "+" was pressed: start fresh, or from a phone Backup?
    Add,
    Pin { profile: Profile, input: String, error: Option<String>, then: PinFor },
    Create { name: String, pin: String, backup: Option<PathBuf>, error: Option<String>, busy: bool },
    Edit(Edit),
}

pub struct Edit {
    pub profile: Profile,
    pub name: String,
    pub color: i64,
    /// New PIN (empty = keep the current one).
    pub new_pin: String,
    pub error: Option<String>,
    pub confirm_delete: bool,
    pub busy: bool,
}

impl State {
    pub fn new(profiles: &Profiles) -> Self {
        let list = profiles.list().unwrap_or_default();
        if list.is_empty() { fresh() } else { State::Pick { profiles: list } }
    }
}

fn fresh() -> State {
    State::Create { name: String::new(), pin: String::new(), backup: None, error: None, busy: false }
}

fn edit_state(profile: Profile) -> State {
    State::Edit(Edit {
        name: profile.name.clone(),
        color: profile.color,
        profile,
        new_pin: String::new(),
        error: None,
        confirm_delete: false,
        busy: false,
    })
}

#[derive(Clone, Debug)]
pub enum Msg {
    Select(i64),
    PinInput(String),
    PinSubmit,
    Back,
    /// Return to the Profile that's still open underneath.
    Return,
    Add,
    New,
    NewFromBackup,
    BackupPicked(Option<PathBuf>),
    NameInput(String),
    NewPinInput(String),
    Create,
    Restored(i64, Result<RestoreReport, String>),
    // ---- editing ----
    Edit(i64),
    EditName(String),
    EditColor(i64),
    EditPin(String),
    RemovePin,
    PickPicture,
    PicturePicked(Option<PathBuf>),
    PictureReady(Result<Vec<u8>, String>),
    RemovePicture,
    Save,
    Delete,
}

impl App {
    pub fn update_profiles(&mut self, msg: Msg) -> Task<Message> {
        let Screen::Profiles(state) = &mut self.screen else { return Task::none() };
        match msg {
            Msg::Select(id) => {
                let Ok(p) = self.profiles.get(id) else { return Task::none() };
                // Already open underneath: just go back to it.
                if self.session.as_ref().is_some_and(|s| s.profile.id == id) {
                    return self.update_profiles(Msg::Return);
                }
                if p.has_pin {
                    *state = State::Pin { profile: p, input: String::new(), error: None, then: PinFor::Open };
                    Task::none()
                } else {
                    self.enter_profile(p)
                }
            }
            Msg::Edit(id) => {
                let Ok(p) = self.profiles.get(id) else { return Task::none() };
                *state = if p.has_pin {
                    State::Pin { profile: p, input: String::new(), error: None, then: PinFor::Edit }
                } else {
                    edit_state(p)
                };
                Task::none()
            }
            Msg::PinInput(v) => {
                if let State::Pin { input, error, .. } = state {
                    *input = v.chars().filter(char::is_ascii_digit).take(6).collect();
                    *error = None;
                }
                Task::none()
            }
            Msg::PinSubmit => {
                let State::Pin { profile, input, error, then } = state else { return Task::none() };
                match self.profiles.verify_pin(profile.id, input) {
                    Ok(()) => {
                        let p = profile.clone();
                        match then {
                            PinFor::Open => self.enter_profile(p),
                            PinFor::Edit => {
                                *state = edit_state(p);
                                Task::none()
                            }
                        }
                    }
                    Err(_) => {
                        *error = Some("Wrong PIN".into());
                        input.clear();
                        Task::none()
                    }
                }
            }
            Msg::Back => {
                *state = State::new(&self.profiles);
                Task::none()
            }
            Msg::Return => {
                if let Some(back) = self.profiles_return.take() {
                    self.screen = *back;
                }
                Task::none()
            }
            Msg::Add => {
                *state = State::Add;
                Task::none()
            }
            Msg::New => {
                *state = fresh();
                Task::none()
            }
            Msg::NewFromBackup => Task::perform(
                async {
                    rfd::AsyncFileDialog::new()
                        .set_title("Choose a Mihon backup")
                        .add_filter("Mihon backup", &["tachibk", "proto.gz"])
                        .pick_file()
                        .await
                        .map(|f| f.path().to_path_buf())
                },
                |p| Message::Profiles(Msg::BackupPicked(p)),
            ),
            Msg::BackupPicked(path) => {
                if let Some(path) = path {
                    let suggested = suggest_name(&self.profiles);
                    *state = State::Create { name: suggested, pin: String::new(), backup: Some(path), error: None, busy: false };
                }
                Task::none()
            }
            Msg::NameInput(v) => {
                if let State::Create { name, error, .. } = state {
                    *name = v;
                    *error = None;
                }
                Task::none()
            }
            Msg::NewPinInput(v) => {
                if let State::Create { pin, error, .. } = state {
                    *pin = v.chars().filter(char::is_ascii_digit).take(6).collect();
                    *error = None;
                }
                Task::none()
            }
            Msg::Create => {
                let State::Create { name, pin, backup, error, busy } = state else { return Task::none() };
                if *busy {
                    return Task::none();
                }
                let pin_opt = (!pin.is_empty()).then_some(pin.as_str());
                let profile = match self.profiles.create(name, pin_opt) {
                    Ok(p) => p,
                    Err(e) => {
                        *error = Some(e.to_string());
                        return Task::none();
                    }
                };
                let Some(path) = backup.clone() else { return self.enter_profile(profile) };
                *busy = true;
                let data = self.data.clone();
                let id = profile.id;
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let backup = tachibk::Backup::read_file(&path).map_err(|e| e.to_string())?;
                            let store = inkreel_core::ProfileStore::open(&data, id).map_err(|e| e.to_string())?;
                            inkreel_core::backup::restore(&store, &backup).map_err(|e| e.to_string())
                        })
                        .await
                        .map_err(|e| e.to_string())?
                    },
                    move |r| Message::Profiles(Msg::Restored(id, r)),
                )
            }
            Msg::Restored(id, result) => {
                let Ok(profile) = self.profiles.get(id) else { return Task::none() };
                match result {
                    Ok(report) => {
                        let task = self.enter_profile(profile);
                        if let Some(s) = &mut self.session {
                            s.pending_repos = report.new_repos.clone();
                        }
                        self.toast(restore_summary(&report));
                        task
                    }
                    Err(e) => {
                        // Keep the (empty) Profile; the person can restore again from Settings.
                        if let State::Create { busy, error, .. } = state {
                            *busy = false;
                            *error = Some(format!("Couldn't read that backup: {e}"));
                        }
                        Task::none()
                    }
                }
            }

            // ---- editing ----------------------------------------------------------------------
            Msg::EditName(v) => {
                if let State::Edit(e) = state {
                    e.name = v;
                    e.error = None;
                }
                Task::none()
            }
            Msg::EditColor(c) => {
                if let State::Edit(e) = state {
                    e.color = c;
                }
                Task::none()
            }
            Msg::EditPin(v) => {
                if let State::Edit(e) = state {
                    e.new_pin = v.chars().filter(char::is_ascii_digit).take(6).collect();
                    e.error = None;
                }
                Task::none()
            }
            Msg::RemovePin => {
                let State::Edit(e) = state else { return Task::none() };
                match self.profiles.set_pin(e.profile.id, None) {
                    Ok(()) => {
                        e.profile.has_pin = false;
                        e.new_pin.clear();
                        self.sync_open_profile();
                        self.toast("PIN removed");
                    }
                    Err(err) => e.error = Some(err.to_string()),
                }
                Task::none()
            }
            Msg::PickPicture => Task::perform(
                async {
                    rfd::AsyncFileDialog::new()
                        .set_title("Choose a picture")
                        .add_filter("Pictures", &["png", "jpg", "jpeg", "webp", "gif", "bmp"])
                        .pick_file()
                        .await
                        .map(|f| f.path().to_path_buf())
                },
                |p| Message::Profiles(Msg::PicturePicked(p)),
            ),
            Msg::PicturePicked(path) => {
                let Some(path) = path else { return Task::none() };
                if let State::Edit(e) = state {
                    e.busy = true;
                }
                Task::perform(
                    async move { tokio::task::spawn_blocking(move || square_png(&path)).await.map_err(|e| e.to_string())? },
                    |r| Message::Profiles(Msg::PictureReady(r)),
                )
            }
            Msg::PictureReady(result) => {
                let State::Edit(e) = state else { return Task::none() };
                e.busy = false;
                match result.and_then(|png| self.profiles.set_avatar(e.profile.id, Some(&png)).map_err(|x| x.to_string())) {
                    Ok(()) => self.refresh_avatars(),
                    Err(err) => e.error = Some(format!("Couldn't use that picture: {err}")),
                }
                Task::none()
            }
            Msg::RemovePicture => {
                let State::Edit(e) = state else { return Task::none() };
                let _ = self.profiles.set_avatar(e.profile.id, None);
                self.refresh_avatars();
                Task::none()
            }
            Msg::Save => {
                let State::Edit(e) = state else { return Task::none() };
                let id = e.profile.id;
                if e.name.trim() != e.profile.name {
                    if let Err(err) = self.profiles.rename(id, &e.name) {
                        e.error = Some(err.to_string());
                        return Task::none();
                    }
                }
                if e.color != e.profile.color {
                    let _ = self.profiles.set_color(id, e.color);
                }
                if !e.new_pin.is_empty() {
                    if let Err(err) = self.profiles.set_pin(id, Some(&e.new_pin)) {
                        e.error = Some(err.to_string());
                        return Task::none();
                    }
                }
                let changed_pin = !e.new_pin.is_empty();
                self.sync_open_profile();
                self.toast(if changed_pin { "Profile saved, PIN changed" } else { "Profile saved" });
                if let Screen::Profiles(state) = &mut self.screen {
                    *state = State::new(&self.profiles);
                }
                Task::none()
            }
            Msg::Delete => {
                let State::Edit(e) = state else { return Task::none() };
                if !e.confirm_delete {
                    e.confirm_delete = true;
                    return Task::none();
                }
                let id = e.profile.id;
                // The open Profile: stop its runner before removing its folder.
                if let Some(s) = self.session.take_if(|s| s.profile.id == id) {
                    self.profiles_return = None;
                    let runner = s.runner.clone();
                    return Task::perform(
                        async move {
                            runner.stop().await;
                            id
                        },
                        Message::DeleteProfile,
                    );
                }
                Task::done(Message::DeleteProfile(id))
            }
        }
    }

    /// Open a Profile from the picker: back to it if it's the one already open, otherwise
    /// close the open one (stopping its runner) first.
    fn enter_profile(&mut self, p: Profile) -> Task<Message> {
        if self.session.as_ref().is_some_and(|s| s.profile.id == p.id) {
            if let Some(back) = self.profiles_return.take() {
                self.screen = *back;
            }
            return Task::none();
        }
        self.profiles_return = None;
        let stop = match self.session.take() {
            Some(s) => {
                let runner = s.runner.clone();
                Task::perform(async move { runner.stop().await }, |_| Message::RunnerStopped)
            }
            None => Task::none(),
        };
        Task::batch([stop, self.open_profile(p)])
    }

    /// Pick up name / colour / PIN changes for the Profile that's open.
    fn sync_open_profile(&mut self) {
        if let Some(s) = &mut self.session {
            if let Ok(p) = self.profiles.get(s.profile.id) {
                s.profile = p;
            }
        }
    }
}

/// A picture cropped to a centred square and scaled to 256 px, as PNG.
fn square_png(path: &std::path::Path) -> Result<Vec<u8>, String> {
    let img = image::open(path).map_err(|e| e.to_string())?;
    let side = img.width().min(img.height());
    let x = (img.width() - side) / 2;
    let y = (img.height() - side) / 2;
    let img = img.crop_imm(x, y, side, side).resize_exact(256, 256, image::imageops::FilterType::Lanczos3);
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

pub fn restore_summary(r: &RestoreReport) -> String {
    let mut parts = vec![format!("{} manga added", r.manga_added)];
    if r.manga_merged > 0 {
        parts.push(format!("{} merged", r.manga_merged));
    }
    if r.chapters_newly_read > 0 {
        parts.push(format!("{} chapters marked read", r.chapters_newly_read));
    }
    if r.categories_added > 0 {
        parts.push(format!("{} categories", r.categories_added));
    }
    format!("Backup restored: {}", parts.join(", "))
}

fn suggest_name(profiles: &Profiles) -> String {
    if profiles.list().map(|l| l.is_empty()).unwrap_or(true) {
        std::env::var("USER").map(|u| capitalize(&u)).unwrap_or_default()
    } else {
        String::new()
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// The picker needs the App for pictures and for "Back to …".
pub fn view<'a>(state: &'a State, app: &'a App) -> Element<'a, Message> {
    let profiles = &app.profiles;
    let has_profiles = profiles.list().map(|l| !l.is_empty()).unwrap_or(false);
    let open = app.session.as_ref().map(|s| &s.profile);
    let content: Element<'a, Message> = match state {
        State::Pick { profiles } => {
            let tile = |p: &'a Profile| -> Element<'a, Message> {
                let mut label = row![text(&p.name).size(16)].spacing(6).align_y(Alignment::Center);
                if p.has_pin {
                    label = label.push(ui::muted("· PIN").size(13));
                }
                column![
                    button(column![app.avatar(p, 112.0), label].spacing(10).align_x(Alignment::Center))
                        .on_press(Message::Profiles(Msg::Select(p.id)))
                        .padding(12)
                        .style(ui::ghost),
                    button(text("Edit").size(13)).on_press(Message::Profiles(Msg::Edit(p.id))).padding([3, 12]).style(ui::ghost),
                ]
                .spacing(2)
                .align_x(Alignment::Center)
                .into()
            };
            let plus = column![
                button(
                    column![
                        container(text("+").size(52).color(ui::TEXT_DIM))
                            .width(112)
                            .height(112)
                            .align_x(Alignment::Center)
                            .align_y(Alignment::Center)
                            .style(|_| container::Style {
                                background: Some(ui::SURFACE.into()),
                                border: iced::Border { radius: 28.0.into(), width: 2.0, color: ui::BORDER },
                                ..Default::default()
                            }),
                        text("Add profile").size(16).color(ui::TEXT_DIM),
                    ]
                    .spacing(10)
                    .align_x(Alignment::Center),
                )
                .on_press(Message::Profiles(Msg::Add))
                .padding(12)
                .style(ui::ghost),
                space().height(25),
            ]
            .align_x(Alignment::Center);
            let mut col = column![
                text("Who's reading?").size(32),
                row(profiles.iter().map(tile)).push(plus).spacing(20).wrap(),
            ]
            .spacing(28)
            .align_x(Alignment::Center);
            if let Some(p) = open {
                col = col.push(button(text(format!("← Back to {}", p.name)).size(15)).on_press(Message::Profiles(Msg::Return)).style(ui::secondary));
            }
            col.into()
        }
        State::Add => {
            let choice = |title: &'a str, body: &'a str, msg: Msg| -> Element<'a, Message> {
                button(column![text(title).size(18).font(ui::SEMIBOLD), ui::muted(body)].spacing(8).width(260))
                    .on_press(Message::Profiles(msg))
                    .padding(20)
                    .style(ui::secondary)
                    .into()
            };
            column![
                text("Add a profile").size(28),
                ui::muted("Each person gets their own Library, progress, Extensions and Trackers."),
                row![
                    choice("Start fresh", "An empty Library to fill from Browse or your own files.", Msg::New),
                    choice("From a phone Backup", "Restore a Mihon backup (.tachibk) and pick up where you left off.", Msg::NewFromBackup),
                ]
                .spacing(16),
                button("Back").on_press(Message::Profiles(Msg::Back)).style(ui::ghost),
            ]
            .spacing(20)
            .align_x(Alignment::Center)
            .into()
        }
        State::Pin { profile, input, error, then } => column![
            app.avatar(profile, 96.0),
            text(match then {
                PinFor::Open => format!("Enter {}'s PIN", profile.name),
                PinFor::Edit => format!("Enter {}'s PIN to edit the profile", profile.name),
            })
            .size(22),
            ui::text_input("PIN", input)
                .secure(true)
                .on_input(|v| Message::Profiles(Msg::PinInput(v)))
                .on_submit(Message::Profiles(Msg::PinSubmit))
                .width(200)
                .size(20),
            error.as_ref().map_or_else(|| ui::muted(" "), |e| text(e).size(14)),
            row![
                button("Back").on_press(Message::Profiles(Msg::Back)).style(ui::secondary),
                button(if *then == PinFor::Open { "Open" } else { "Continue" }).on_press(Message::Profiles(Msg::PinSubmit)).style(ui::primary),
            ]
            .spacing(10),
        ]
        .spacing(14)
        .align_x(Alignment::Center)
        .into(),
        State::Create { name, pin, backup, error, busy } => {
            let title = if backup.is_some() { "New Profile from Backup" } else { "New Profile" };
            let mut col = column![
                text(title).size(28),
                ui::muted("Each person gets their own Library, progress, Extensions and Trackers."),
            ]
            .spacing(12)
            .align_x(Alignment::Center)
            .width(420);
            if let Some(b) = backup {
                col = col.push(ui::muted(format!("Backup: {}", b.file_name().unwrap_or_default().to_string_lossy())));
            }
            col = col
                .push(
                    ui::text_input("Name", name)
                        .on_input(|v| Message::Profiles(Msg::NameInput(v)))
                        .on_submit(Message::Profiles(Msg::Create))
                        .size(18),
                )
                .push(
                    ui::text_input("PIN (optional, 4–6 digits)", pin)
                        .secure(true)
                        .on_input(|v| Message::Profiles(Msg::NewPinInput(v)))
                        .on_submit(Message::Profiles(Msg::Create))
                        .size(18),
                )
                .push(ui::muted(
                    "A PIN keeps other people at this computer out of your Profile. It doesn't encrypt anything.",
                ))
                .push(error.as_ref().map_or_else(|| ui::muted(" "), |e| text(e).size(14)));
            let mut buttons = row![].spacing(10);
            if has_profiles {
                buttons = buttons.push(button("Back").on_press(Message::Profiles(Msg::Back)).style(ui::secondary));
            } else if backup.is_none() {
                buttons = buttons.push(
                    button("Start from a phone Backup…")
                        .on_press(Message::Profiles(Msg::NewFromBackup))
                        .style(ui::secondary),
                );
            }
            let create = button(if *busy { "Restoring…" } else { "Create" }).style(ui::primary);
            buttons = buttons.push(if *busy { create } else { create.on_press(Message::Profiles(Msg::Create)) });
            col.push(buttons).into()
        }
        State::Edit(e) => edit_view(e, app),
    };
    container(scrollable(container(content).width(Length::Fill).align_x(Alignment::Center).padding(40)))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_y(Alignment::Center)
        .into()
}

fn edit_view<'a>(e: &'a Edit, app: &'a App) -> Element<'a, Message> {
    let preview = Profile { name: if e.name.trim().is_empty() { e.profile.name.clone() } else { e.name.clone() }, color: e.color, ..e.profile.clone() };
    let has_picture = app.avatars.contains_key(&e.profile.id);
    let mut picture = row![
        button(text(if e.busy { "Loading…" } else if has_picture { "Change picture" } else { "Add picture" }).size(14))
            .on_press_maybe((!e.busy).then_some(Message::Profiles(Msg::PickPicture)))
            .style(ui::secondary),
    ]
    .spacing(8);
    if has_picture {
        picture = picture.push(button(text("Remove picture").size(14)).on_press(Message::Profiles(Msg::RemovePicture)).style(ui::ghost));
    }
    let swatches = row((0..ui::AVATAR_COLORS.len() as i64).map(|c| -> Element<'a, Message> {
        let selected = c == e.color;
        button(space().width(26).height(26))
            .on_press(Message::Profiles(Msg::EditColor(c)))
            .padding(0)
            .style(move |_, _| button::Style {
                background: Some(ui::AVATAR_COLORS[c as usize].into()),
                border: iced::Border { radius: 999.0.into(), width: if selected { 3.0 } else { 0.0 }, color: iced::Color::WHITE },
                ..Default::default()
            })
            .into()
    }))
    .spacing(8);

    let mut pin_block = column![
        text("PIN").size(15).font(ui::SEMIBOLD),
        ui::text_input(if e.profile.has_pin { "New PIN (leave empty to keep it)" } else { "Add a PIN (4–6 digits, optional)" }, &e.new_pin)
            .secure(true)
            .on_input(|v| Message::Profiles(Msg::EditPin(v)))
            .on_submit(Message::Profiles(Msg::Save))
            .size(16),
    ]
    .spacing(8);
    if e.profile.has_pin {
        pin_block = pin_block.push(button(text("Remove PIN").size(13)).on_press(Message::Profiles(Msg::RemovePin)).style(ui::ghost));
    }

    let delete_label = if e.confirm_delete {
        format!("Really delete {}? Their Library, progress and Extensions go too", e.profile.name)
    } else {
        "Delete profile".into()
    };
    column![
        text("Edit profile").size(28),
        app.avatar(&preview, 112.0),
        picture,
        column![
            text("Name").size(15).font(ui::SEMIBOLD),
            ui::text_input("Name", &e.name).on_input(|v| Message::Profiles(Msg::EditName(v))).on_submit(Message::Profiles(Msg::Save)).size(16),
        ]
        .spacing(8),
        column![text("Colour").size(15).font(ui::SEMIBOLD), swatches].spacing(8),
        pin_block,
        e.error.as_ref().map_or_else(|| ui::muted(" "), |x| text(x).size(14).color(ui::DANGER)),
        row![
            button("Back").on_press(Message::Profiles(Msg::Back)).style(ui::secondary),
            button("Save").on_press(Message::Profiles(Msg::Save)).style(ui::primary),
        ]
        .spacing(10),
        button(text(delete_label).size(13)).on_press(Message::Profiles(Msg::Delete)).style(ui::danger),
    ]
    .spacing(18)
    .align_x(Alignment::Center)
    .width(440)
    .into()
}
