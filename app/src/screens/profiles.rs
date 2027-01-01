//! Profile picker: choose who's reading, unlock with a PIN, or add a Profile (fresh or from a
//! phone Backup). Editing a Profile happens inside it (Settings → Profile).
//!
//! Hidden Profiles aren't on the picker: Ctrl+Shift+N asks for a PIN instead.
//!
//! Opened from inside a Profile (the avatar in the top bar), the picker keeps that Profile
//! open underneath so "Back" returns straight to it.
//!
//! A Profile created from a phone Backup is asked once, before it opens, whether to use the
//! phone's Source settings (`State::PhoneSettings`). Only then are they written, and before the
//! Profile's runner has ever started, so it can't overwrite them. Settings → Restore never
//! applies them.

use std::path::PathBuf;

use iced::{
    Alignment, Element, Length, Task,
    widget::{button, column, container, row, scrollable},
};
use inkreel_core::{Profile, Profiles, backup::RestoreReport};
use tachibk::{Backup, SourcePreferences};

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
    /// The new Profile's Library is restored; use the phone's Source settings too?
    PhoneSettings { id: i64, report: RestoreReport, phone: PhoneSettings, busy: bool },
}

/// The Source settings in a phone Backup, for the Sources that have any.
#[derive(Clone, Debug, Default)]
pub struct PhoneSettings {
    pub prefs: Vec<SourcePreferences>,
    /// Names of those Sources the Backup knows (it only names Sources of its manga), unique.
    pub names: Vec<String>,
}

impl PhoneSettings {
    pub fn from_backup(backup: &Backup) -> Self {
        let mut prefs: Vec<SourcePreferences> = Vec::new();
        for sp in backup.decoded_source_preferences() {
            if sp.source_id().is_none() || sp.prefs.is_empty() {
                continue;
            }
            // Mihon writes one entry per Source; if a Backup repeats one, the last wins.
            prefs.retain(|p| p.source_key != sp.source_key);
            prefs.push(sp);
        }
        let mut names: Vec<String> = Vec::new();
        for sp in &prefs {
            let name = backup.sources.iter().find(|s| s.source_id == sp.source_id()).map(|s| s.name.trim());
            if let Some(name) = name.filter(|n| !n.is_empty())
                && !names.iter().any(|n| n == name)
            {
                names.push(name.to_owned());
            }
        }
        Self { prefs, names }
    }

    pub fn source_ids(&self) -> Vec<i64> {
        self.prefs.iter().filter_map(SourcePreferences::source_id).collect()
    }

    /// Sources with settings.
    pub fn count(&self) -> usize {
        self.prefs.len()
    }

    /// "Your phone Backup has settings for 3 Sources (MangaDex, Comick and 1 more)."
    pub fn question(&self) -> String {
        let n = self.count();
        let shown: Vec<&str> = self.names.iter().take(3).map(String::as_str).collect();
        let what = match (n, shown.as_slice()) {
            (1, [name]) => (*name).to_owned(),
            (1, _) => "1 Source".into(),
            (_, []) => format!("{n} Sources"),
            _ => {
                let rest = n - shown.len();
                let list = if rest > 0 {
                    format!("{} and {rest} more", shown.join(", "))
                } else if let [first @ .., last] = shown.as_slice()
                    && !first.is_empty()
                {
                    format!("{} and {last}", first.join(", "))
                } else {
                    shown.join(", ")
                };
                format!("{n} Sources ({list})")
            }
        };
        format!("Your phone Backup has settings for {what}.")
    }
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
    Restored(i64, Result<(RestoreReport, PhoneSettings), String>),
    /// The answer to "Use your phone's source settings?".
    UsePhoneSettings(bool),
    PhoneSettingsWritten(i64, Result<usize, String>),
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
                            let report = inkreel_core::backup::restore(&store, &backup).map_err(|e| e.to_string())?;
                            Ok((report, PhoneSettings::from_backup(&backup)))
                        })
                        .await
                        .map_err(|e| e.to_string())?
                    },
                    move |r| Message::Profiles(Msg::Restored(id, r)),
                )
            }
            Msg::UsePhoneSettings(yes) => {
                let State::PhoneSettings { id, report, phone, busy } = state else { return Task::none() };
                if *busy {
                    return Task::none();
                }
                let id = *id;
                if !yes {
                    let (report, sources) = (report.clone(), phone.source_ids());
                    let Ok(profile) = self.profiles.get(id) else { return Task::none() };
                    let summary = restore_summary(&report);
                    return self.open_restored(profile, &report, sources, summary);
                }
                *busy = true;
                let prefs = phone.prefs.clone();
                let data = self.data.clone();
                // The new Profile's runner has never run (the Profile isn't open yet), so
                // nothing can overwrite these files while they're written.
                debug_assert!(self.session.as_ref().is_none_or(|s| s.profile.id != id));
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let store = inkreel_core::ProfileStore::open(&data, id).map_err(|e| e.to_string())?;
                            inkreel_runner::write_phone_source_settings(&store.runner_dir(), &prefs).map_err(|e| e.to_string())
                        })
                        .await
                        .map_err(|e| e.to_string())?
                    },
                    move |r| Message::Profiles(Msg::PhoneSettingsWritten(id, r)),
                )
            }
            Msg::PhoneSettingsWritten(id, result) => {
                let State::PhoneSettings { id: asked, report, phone, .. } = state else { return Task::none() };
                if *asked != id {
                    return Task::none();
                }
                let (report, used) = (report.clone(), phone.source_ids());
                let Ok(profile) = self.profiles.get(id) else { return Task::none() };
                let summary = restore_summary(&report);
                match result {
                    Ok(n) => {
                        tracing::info!("phone source settings written for {n} Sources");
                        let sources = if n == 1 { "1 Source".to_owned() } else { format!("{n} Sources") };
                        self.open_restored(profile, &report, used, format!("{summary}. Phone settings copied for {sources}"))
                    }
                    Err(e) => {
                        tracing::warn!("couldn't write the phone's Source settings: {e}");
                        let task = self.open_restored(profile, &report, used, summary);
                        self.error(format!(
                            "Your Library is restored, but your phone's source settings couldn't be copied ({e}). Sources use Inkreel's defaults."
                        ));
                        task
                    }
                }
            }
            Msg::Restored(id, result) => {
                let Ok(profile) = self.profiles.get(id) else { return Task::none() };
                match result {
                    Ok((report, phone)) if phone.count() > 0 => {
                        // Ask before the Profile opens: its runner hasn't started yet.
                        *state = State::PhoneSettings { id, report, phone, busy: false };
                        Task::none()
                    }
                    Ok((report, _)) => {
                        let summary = restore_summary(&report);
                        self.open_restored(profile, &report, Vec::new(), summary)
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

    /// Open a Profile just created from a Backup, with the Repos it suggests, the offer to install
    /// its Extensions (`sources`: those the Backup has settings for) and a summary toast.
    fn open_restored(&mut self, profile: Profile, report: &RestoreReport, sources: Vec<i64>, summary: String) -> Task<Message> {
        let task = self.enter_profile(profile);
        if let Some(s) = &mut self.session {
            s.pending_repos = report.new_repos.clone();
            s.install_offer = Some(crate::install_all::Offer::new(sources));
        }
        self.toast(summary);
        task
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
    if r.saved_searches_added > 0 {
        parts.push(format!("{} saved searches", r.saved_searches_added));
    }
    if r.feeds_added > 0 {
        parts.push(format!("{} Feeds", r.feeds_added));
    }
    if r.merged_added > 0 {
        parts.push(format!("{} merged manga set up", r.merged_added));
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
                let mut label = row![ui::text(&p.name).size(16)].spacing(6).align_y(Alignment::Center);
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
                        container(ui::text("+").size(52).color(ui::look().text_dim))
                            .width(112)
                            .height(112)
                            .align_x(Alignment::Center)
                            .align_y(Alignment::Center)
                            .style(|_| container::Style {
                                background: Some(ui::look().surface.into()),
                                border: iced::Border { radius: 28.0.into(), width: 2.0, color: ui::look().border },
                                ..Default::default()
                            }),
                        ui::text("Add profile").size(16).color(ui::look().text_dim),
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
                ui::text("Who's reading?").size(32),
                row(profiles.iter().map(tile)).push(plus).spacing(20).wrap(),
            ]
            .spacing(28)
            .align_x(Alignment::Center);
            if let Some(p) = open {
                col = col.push(button(ui::text(format!("← Back to {}", p.name)).size(15)).on_press(Message::Profiles(Msg::Return)).style(ui::secondary));
            }
            col.into()
        }
        State::Add => {
            let choice = |title: &'a str, body: &'a str, msg: Msg| -> Element<'a, Message> {
                button(column![ui::text(title).size(18).font(ui::look().semibold), ui::muted(body)].spacing(8).width(260))
                    .on_press(Message::Profiles(msg))
                    .padding(20)
                    .style(ui::secondary)
                    .into()
            };
            column![
                ui::text("Add a profile").size(28),
                ui::muted("Each person gets their own Library, progress, Extensions and Trackers."),
                row![
                    choice("Start fresh", "An empty Library to fill from Browse or your own files.", Msg::New),
                    choice("From a phone Backup", "Restore a Mihon backup (.tachibk) and pick up where you left off.", Msg::NewFromBackup),
                ]
                .spacing(16),
                button(ui::text("Back")).on_press(Message::Profiles(Msg::Back)).style(ui::ghost),
            ]
            .spacing(20)
            .align_x(Alignment::Center)
            .into()
        }
        State::Pin { profile, input, error } => column![
            app.avatar(profile, 96.0),
            ui::text(format!("Enter {}'s PIN", profile.name)).size(22),
            ui::text_input("PIN", input)
                .secure(true)
                .on_input(|v| Message::Profiles(Msg::PinInput(v)))
                .on_submit(Message::Profiles(Msg::PinSubmit))
                .width(200)
                .size(20),
            error.as_ref().map_or_else(|| ui::muted(" "), |e| ui::text(e).size(14)),
            row![
                button(ui::text("Back")).on_press(Message::Profiles(Msg::Back)).style(ui::secondary),
                button(ui::text("Open")).on_press(Message::Profiles(Msg::PinSubmit)).style(ui::primary),
            ]
            .spacing(10),
        ]
        .spacing(14)
        .align_x(Alignment::Center)
        .into(),
        State::Create { name, pin, backup, error, busy } => {
            let title = if backup.is_some() { "New Profile from Backup" } else { "New Profile" };
            let mut col = column![
                ui::text(title).size(28),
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
                .push(error.as_ref().map_or_else(|| ui::muted(" "), |e| ui::text(e).size(14)));
            let mut buttons = row![].spacing(10);
            if has_profiles {
                buttons = buttons.push(button(ui::text("Back")).on_press(Message::Profiles(Msg::Back)).style(ui::secondary));
            } else if backup.is_none() {
                buttons = buttons.push(
                    button(ui::text("Start from a phone Backup…"))
                        .on_press(Message::Profiles(Msg::NewFromBackup))
                        .style(ui::secondary),
                );
            }
            let create = button(ui::text(if *busy { "Restoring…" } else { "Create" })).style(ui::primary);
            buttons = buttons.push(if *busy { create } else { create.on_press(Message::Profiles(Msg::Create)) });
            col.push(buttons).into()
        }
        State::PhoneSettings { report, phone, busy, .. } => {
            let use_it = button(ui::text(if *busy { "Copying…" } else { "Use phone settings" })).style(ui::primary);
            let keep = button(ui::text("Keep Inkreel's defaults")).style(ui::secondary);
            column![
                ui::muted(restore_summary(report)),
                ui::text("Use your phone's source settings?").size(28),
                ui::text(phone.question()).size(16).width(Length::Fill).align_x(Alignment::Center),
                ui::muted(
                    "These are the choices you made in each Source's settings on your phone, like which languages to show. \
                     Sources you haven't installed here yet get them when you install them.",
                )
                .width(Length::Fill)
                .align_x(Alignment::Center),
                row![
                    if *busy { keep } else { keep.on_press(Message::Profiles(Msg::UsePhoneSettings(false))) },
                    if *busy { use_it } else { use_it.on_press(Message::Profiles(Msg::UsePhoneSettings(true))) },
                ]
                .spacing(10),
                ui::muted("You can change any Source's settings later with its ⚙ button in Browse."),
            ]
            .spacing(14)
            .align_x(Alignment::Center)
            .max_width(520)
            .into()
        }
        State::Unlocked { profiles } => column![
            ui::text("Which profile?").size(26),
            row(profiles.iter().map(|p| -> Element<'a, Message> {
                button(column![app.avatar(p, 96.0), ui::text(&p.name).size(16)].spacing(10).align_x(Alignment::Center))
                    .on_press(Message::Profiles(Msg::EnterUnlocked(p.id)))
                    .padding(12)
                    .style(ui::ghost)
                    .into()
            }))
            .spacing(20)
            .wrap(),
            button(ui::text("Back")).on_press(Message::Profiles(Msg::Back)).style(ui::secondary),
        ]
        .spacing(20)
        .align_x(Alignment::Center)
        .into(),
        State::Unlock { pin, error } => column![
            ui::text("Open a hidden profile").size(26),
            ui::text_input("PIN", pin)
                .id(pin_box())
                .secure(true)
                .on_input(|v| Message::Profiles(Msg::UnlockPin(v)))
                .on_submit(Message::Profiles(Msg::UnlockSubmit))
                .width(260)
                .size(18),
            error.as_ref().map_or_else(|| ui::muted(" "), |e| ui::text(e).size(14).color(ui::look().danger)),
            row![
                button(ui::text("Back")).on_press(Message::Profiles(Msg::Back)).style(ui::secondary),
                button(ui::text("Open")).on_press(Message::Profiles(Msg::UnlockSubmit)).style(ui::primary),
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

#[cfg(test)]
mod tests {
    use tachibk::{BackupSource, PrefValue, Preference};

    use super::*;

    #[test]
    fn restore_summary_counts_saved_searches() {
        let r = RestoreReport { manga_added: 1, saved_searches_added: 2, feeds_added: 3, ..Default::default() };
        assert!(restore_summary(&r).contains("2 saved searches"), "{}", restore_summary(&r));
        assert!(restore_summary(&r).contains("3 Feeds"), "{}", restore_summary(&r));
        let none = RestoreReport { manga_added: 1, ..Default::default() };
        assert!(!restore_summary(&none).contains("saved search"));
        assert!(!restore_summary(&none).contains("set up"));
        let merged = RestoreReport { manga_added: 3, merged_added: 1, ..Default::default() };
        assert!(restore_summary(&merged).contains("1 merged manga set up"), "{}", restore_summary(&merged));
    }

    fn backup(ids: &[i64], named: &[(i64, &str)]) -> Backup {
        let pref = |id: i64| {
            SourcePreferences {
                source_key: format!("source_{id}"),
                prefs: vec![Preference { key: "k".into(), value: PrefValue::Bool(true) }],
            }
            .encode_raw()
        };
        Backup {
            source_preferences: ids.iter().map(|id| pref(*id)).collect(),
            sources: named.iter().map(|(id, n)| BackupSource { name: (*n).into(), source_id: Some(*id) }).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn question_names_sources() {
        let q = |ids: &[i64], named: &[(i64, &str)]| PhoneSettings::from_backup(&backup(ids, named)).question();
        assert_eq!(q(&[1], &[(1, "MangaDex")]), "Your phone Backup has settings for MangaDex.");
        assert_eq!(q(&[1], &[]), "Your phone Backup has settings for 1 Source.");
        assert_eq!(q(&[1, 2], &[]), "Your phone Backup has settings for 2 Sources.");
        assert_eq!(
            q(&[1, 2], &[(1, "MangaDex"), (2, "Comick")]),
            "Your phone Backup has settings for 2 Sources (MangaDex and Comick)."
        );
        // MangaDex in two languages is two Sources with one name.
        assert_eq!(
            q(&[1, 2, 3], &[(1, "MangaDex"), (2, "MangaDex")]),
            "Your phone Backup has settings for 3 Sources (MangaDex and 2 more)."
        );
        assert_eq!(
            q(&[1, 2, 3, 4, 5], &[(1, "A"), (2, "B"), (3, "C"), (4, "D")]),
            "Your phone Backup has settings for 5 Sources (A, B, C and 2 more)."
        );
    }

    #[test]
    fn no_question_without_settings() {
        assert_eq!(PhoneSettings::from_backup(&Backup::default()).count(), 0);
        let empty = SourcePreferences { source_key: "source_1".into(), prefs: vec![] }.encode_raw();
        let b = Backup { source_preferences: vec![empty], ..Default::default() };
        assert_eq!(PhoneSettings::from_backup(&b).count(), 0);
    }
}
