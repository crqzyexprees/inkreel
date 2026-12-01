//! Profile picker: choose who's reading, unlock with a PIN, or add a Profile (fresh or from a
//! phone Backup). Editing a Profile happens inside it (Settings → Profile).
//!
//! Hidden Profiles aren't on the picker: Ctrl+Shift+N asks for a PIN instead.
//!
//! Opened from inside a Profile (the avatar in the top bar), the picker keeps that Profile
//! open underneath so "Back" returns straight to it.

use std::path::PathBuf;

use iced::{
    Alignment, Element, Length, Task,
    widget::{button, column, container, row, scrollable, text},
};
use inkreel_core::{Profile, Profiles, backup::RestoreReport};

use crate::{
    app::{App, Message, Screen},
    ui,
};

pub enum State {
    Pick { profiles: Vec<Profile> },
    /// "+" was pressed: start fresh, or from a phone Backup?
    Add,
    Pin { profile: Profile, input: String, error: Option<String> },
    Create { name: String, pin: String, backup: Option<PathBuf>, error: Option<String>, busy: bool },
    /// Open a hidden Profile by PIN.
    Unlock { pin: String, error: Option<String> },
    /// The PIN opened more than one hidden Profile: pick which.
    Unlocked { profiles: Vec<Profile> },
}

impl State {
    pub fn new(profiles: &Profiles) -> Self {
        let list = profiles.visible().unwrap_or_default();
        if list.is_empty() { fresh() } else { State::Pick { profiles: list } }
    }
}

fn fresh() -> State {
    State::Create { name: String::new(), pin: String::new(), backup: None, error: None, busy: false }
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
    ShowUnlock,
    UnlockPin(String),
    UnlockSubmit,
    /// One of the hidden Profiles the PIN just opened.
    EnterUnlocked(i64),
}

/// The PIN box on the hidden-Profile screen (focused as it opens).
fn pin_box() -> iced::widget::Id {
    iced::widget::Id::new("hidden-pin")
}

/// A PIN error in words for the picker.
fn pin_error(e: &inkreel_core::Error) -> String {
    match e {
        inkreel_core::Error::TooManyTries(s) => format!("Too many wrong tries. Try again in {}.", ui::duration_words(*s)),
        _ => "That didn't match".into(),
    }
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
                    *state = State::Pin { profile: p, input: String::new(), error: None };
                    Task::none()
                } else {
                    self.enter_profile(p)
                }
            }
            Msg::PinInput(v) => {
                if let State::Pin { input, error, .. } = state {
                    *input = v.chars().filter(char::is_ascii_digit).take(6).collect();
                    *error = None;
                }
                Task::none()
            }
            Msg::PinSubmit => {
                let State::Pin { profile, input, error } = state else { return Task::none() };
                match self.profiles.verify_pin(profile.id, input) {
                    Ok(()) => {
                        let p = profile.clone();
                        self.enter_profile(p)
                    }
                    Err(e) => {
                        *error = Some(pin_error(&e));
                        input.clear();
                        Task::none()
                    }
                }
            }
            Msg::ShowUnlock => {
                *state = State::Unlock { pin: String::new(), error: None };
                iced::widget::operation::focus(pin_box())
            }
            Msg::UnlockPin(v) => {
                if let State::Unlock { pin, error, .. } = state {
                    *pin = v.chars().filter(char::is_ascii_digit).take(6).collect();
                    *error = None;
                }
                Task::none()
            }
            Msg::UnlockSubmit => {
                let State::Unlock { pin, error } = state else { return Task::none() };
                match self.profiles.unlock_hidden(pin) {
                    Ok(mut found) if found.len() == 1 => self.enter_profile(found.remove(0)),
                    Ok(found) => {
                        *state = State::Unlocked { profiles: found };
                        Task::none()
                    }
                    Err(e) => {
                        *error = Some(pin_error(&e));
                        pin.clear();
                        Task::none()
                    }
                }
            }
            Msg::EnterUnlocked(id) => {
                // Only a Profile the PIN just opened.
                let State::Unlocked { profiles } = state else { return Task::none() };
                let Some(p) = profiles.iter().find(|p| p.id == id).cloned() else { return Task::none() };
                self.enter_profile(p)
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
}

/// A picture cropped to a centred square and scaled to 256 px, as PNG.
pub fn square_png(path: &std::path::Path) -> Result<Vec<u8>, String> {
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
    let has_profiles = profiles.visible().map(|l| !l.is_empty()).unwrap_or(false);
    let open = app.session.as_ref().map(|s| &s.profile);
    let content: Element<'a, Message> = match state {
        State::Pick { profiles } => {
            let tile = |p: &'a Profile| -> Element<'a, Message> {
                let mut label = row![text(&p.name).size(16)].spacing(6).align_y(Alignment::Center);
                if p.has_pin {
                    label = label.push(ui::muted("· PIN").size(13));
                }
                button(column![app.avatar(p, 112.0), label].spacing(10).align_x(Alignment::Center))
                    .on_press(Message::Profiles(Msg::Select(p.id)))
                    .padding(12)
                    .style(ui::ghost)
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
        State::Pin { profile, input, error } => column![
            app.avatar(profile, 96.0),
            text(format!("Enter {}'s PIN", profile.name)).size(22),
            ui::text_input("PIN", input)
                .secure(true)
                .on_input(|v| Message::Profiles(Msg::PinInput(v)))
                .on_submit(Message::Profiles(Msg::PinSubmit))
                .width(200)
                .size(20),
            error.as_ref().map_or_else(|| ui::muted(" "), |e| text(e).size(14)),
            row![
                button("Back").on_press(Message::Profiles(Msg::Back)).style(ui::secondary),
                button("Open").on_press(Message::Profiles(Msg::PinSubmit)).style(ui::primary),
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
        State::Unlocked { profiles } => column![
            text("Which profile?").size(26),
            row(profiles.iter().map(|p| -> Element<'a, Message> {
                button(column![app.avatar(p, 96.0), text(&p.name).size(16)].spacing(10).align_x(Alignment::Center))
                    .on_press(Message::Profiles(Msg::EnterUnlocked(p.id)))
                    .padding(12)
                    .style(ui::ghost)
                    .into()
            }))
            .spacing(20)
            .wrap(),
            button("Back").on_press(Message::Profiles(Msg::Back)).style(ui::secondary),
        ]
        .spacing(20)
        .align_x(Alignment::Center)
        .into(),
        State::Unlock { pin, error } => column![
            text("Open a hidden profile").size(26),
            ui::text_input("PIN", pin)
                .id(pin_box())
                .secure(true)
                .on_input(|v| Message::Profiles(Msg::UnlockPin(v)))
                .on_submit(Message::Profiles(Msg::UnlockSubmit))
                .width(260)
                .size(18),
            error.as_ref().map_or_else(|| ui::muted(" "), |e| text(e).size(14).color(ui::DANGER)),
            row![
                button("Back").on_press(Message::Profiles(Msg::Back)).style(ui::secondary),
                button("Open").on_press(Message::Profiles(Msg::UnlockSubmit)).style(ui::primary),
            ]
            .spacing(10),
        ]
        .spacing(14)
        .align_x(Alignment::Center)
        .into(),
    };
    container(scrollable(container(content).width(Length::Fill).align_x(Alignment::Center).padding(40)))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_y(Alignment::Center)
        .into()
}
