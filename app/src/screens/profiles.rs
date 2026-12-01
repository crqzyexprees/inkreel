//! Profile picker: choose who's reading, unlock with a PIN, or create a Profile
//! (optionally straight from a phone Backup).

use std::path::PathBuf;

use iced::{
    Alignment, Element, Length, Task,
    widget::{button, column, container, row, scrollable, space, text, text_input},
};
use inkreel_core::{Profile, Profiles, backup::RestoreReport};

use crate::{
    app::{App, Message},
    ui,
};

pub enum State {
    Pick { profiles: Vec<Profile> },
    Pin { profile: Profile, input: String, error: Option<String> },
    Create { name: String, pin: String, backup: Option<PathBuf>, error: Option<String>, busy: bool },
}

impl State {
    pub fn new(profiles: &Profiles) -> Self {
        let list = profiles.list().unwrap_or_default();
        if list.is_empty() {
            State::Create { name: String::new(), pin: String::new(), backup: None, error: None, busy: false }
        } else {
            State::Pick { profiles: list }
        }
    }
}

#[derive(Clone, Debug)]
pub enum Msg {
    Select(i64),
    PinInput(String),
    PinSubmit,
    Back,
    New,
    NewFromBackup,
    BackupPicked(Option<PathBuf>),
    NameInput(String),
    NewPinInput(String),
    Create,
    Restored(i64, Result<RestoreReport, String>),
}

impl App {
    pub fn update_profiles(&mut self, msg: Msg) -> Task<Message> {
        let crate::app::Screen::Profiles(state) = &mut self.screen else { return Task::none() };
        match msg {
            Msg::Select(id) => {
                let Ok(p) = self.profiles.get(id) else { return Task::none() };
                if p.has_pin {
                    *state = State::Pin { profile: p, input: String::new(), error: None };
                    Task::none()
                } else {
                    self.open_profile(p)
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
                        self.open_profile(p)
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
                if let State::Create { .. } = state {
                    // No Profiles yet: nothing to go back to.
                }
                Task::none()
            }
            Msg::New => {
                *state = State::Create { name: String::new(), pin: String::new(), backup: None, error: None, busy: false };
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
                let Some(path) = backup.clone() else { return self.open_profile(profile) };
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
                        let task = self.open_profile(profile);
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

pub fn view<'a>(state: &'a State, profiles: &'a Profiles) -> Element<'a, Message> {
    let has_profiles = profiles.list().map(|l| !l.is_empty()).unwrap_or(false);
    let content: Element<'a, Message> = match state {
        State::Pick { profiles } => {
            let cards = profiles.iter().map(|p| {
                button(
                    column![
                        ui::avatar(&p.name, p.color, 96.0),
                        text(&p.name).size(16),
                        if p.has_pin { ui::muted("PIN") } else { ui::muted(" ") },
                    ]
                    .spacing(8)
                    .align_x(Alignment::Center),
                )
                .on_press(Message::Profiles(Msg::Select(p.id)))
                .padding(12)
                .style(button::text)
                .into()
            });
            column![
                text("Who's reading?").size(32),
                row(cards).spacing(16).wrap(),
                row![
                    button("New Profile").on_press(Message::Profiles(Msg::New)).style(button::secondary),
                    button("New Profile from a phone Backup")
                        .on_press(Message::Profiles(Msg::NewFromBackup))
                        .style(button::secondary),
                ]
                .spacing(10),
            ]
            .spacing(28)
            .align_x(Alignment::Center)
            .into()
        }
        State::Pin { profile, input, error } => column![
            ui::avatar(&profile.name, profile.color, 96.0),
            text(format!("Enter {}'s PIN", profile.name)).size(22),
            text_input("PIN", input)
                .secure(true)
                .on_input(|v| Message::Profiles(Msg::PinInput(v)))
                .on_submit(Message::Profiles(Msg::PinSubmit))
                .width(200)
                .size(20),
            error.as_ref().map_or_else(|| ui::muted(" "), |e| text(e).size(14)),
            row![
                button("Back").on_press(Message::Profiles(Msg::Back)).style(button::secondary),
                button("Open").on_press(Message::Profiles(Msg::PinSubmit)).style(button::primary),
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
                    text_input("Name", name)
                        .on_input(|v| Message::Profiles(Msg::NameInput(v)))
                        .on_submit(Message::Profiles(Msg::Create))
                        .size(18),
                )
                .push(
                    text_input("PIN (optional, 4–6 digits)", pin)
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
                buttons = buttons.push(button("Back").on_press(Message::Profiles(Msg::Back)).style(button::secondary));
            } else if backup.is_none() {
                buttons = buttons.push(
                    button("Start from a phone Backup…")
                        .on_press(Message::Profiles(Msg::NewFromBackup))
                        .style(button::secondary),
                );
            }
            let create = button(if *busy { "Restoring…" } else { "Create" }).style(button::primary);
            buttons = buttons.push(if *busy { create } else { create.on_press(Message::Profiles(Msg::Create)) });
            col.push(buttons).into()
        }
    };
    container(scrollable(container(content).width(Length::Fill).align_x(Alignment::Center).padding(40)))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_y(Alignment::Center)
        .into()
}

#[allow(dead_code)]
fn spacer<'a>() -> Element<'a, Message> {
    space().height(10).into()
}
