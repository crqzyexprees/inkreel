//! Settings for the open Profile: reading, Library Update timer, categories, Backups,
//! PIN, and the Profile itself.

use std::path::PathBuf;

use iced::{
    Alignment, Element, Length, Task,
    widget::{button, checkbox, column, container, pick_list, row, scrollable, space},
};
use inkreel_core::{ProfileStore, backup::RestoreReport, sync::komikku::BridgePreview};

use crate::{
    app::{App, Message, RunnerState, Screen},
    mode::ReadingMode,
    downloads::DELETE_AFTER_READ_KEY,
    screens::{
        profiles::{PhoneSettings, restore_summary},
        reader::{AUTO_WEBTOON_KEY, BG_MATCH_KEY, DEFAULT_MODE_KEY, SHOW_SOURCE_KEY, SPREAD_KEY, SpreadMode},
    },
    ui,
    update::{INTERVAL_CHOICES, INTERVAL_KEY, UpdateState},
};

pub fn scroll_id() -> iced::widget::Id {
    iced::widget::Id::new("settings-scroll")
}

fn category_name_box() -> iced::widget::Id {
    iced::widget::Id::new("category-name")
}

pub struct State {
    pub mode: ReadingMode,
    pub spread: SpreadMode,
    pub auto_webtoon: bool,
    pub bg_match: bool,
    /// Similar titles: load with the manga's page, and ask AniList.
    pub similar_auto: bool,
    /// "Show a merged manga's Sources in the Library too".
    pub merged_sources: bool,
    /// "Show each chapter's Source in the reader" (on a merged manga).
    pub reader_show_source: bool,
    pub similar_anilist: bool,
    pub interval: Interval,
    pub new_category: String,
    /// The category being renamed and the name typed so far.
    pub renaming: Option<(i64, String)>,
    pub new_pin: String,
    pub rename: String,
    pub delete_confirm: String,
    pub delete_pin: String,
    pub confirming_delete: bool,
    pub busy: Option<&'static str>,
    pub delete_after_read: bool,
    /// Backups carry Source settings, out and in.
    pub source_settings: bool,
    pub check_updates: bool,
    pub downloads: (i64, i64),
    pub sync_folder: String,
    pub sync_key: String,
    /// The `sync_last` setting: how the last sync went.
    pub sync_last: String,
    pub phone_mode: PhoneMode,
    pub phone_user: String,
    pub phone_pass: String,
    /// The `phone_last` setting: how the phone's last sync went.
    pub phone_last: String,
    /// What Komikku is given as the address, when this computer is on a network.
    pub phone_address: Option<String>,
    /// My own server: its address, login and folder (`phone_dav_*`).
    pub phone_dav: [String; 4],
    /// A first sync or large (>10) removal waiting for the person to press Go.
    pub phone_pending: Option<BridgePreview>,
}

/// The fields of "My own server", as stored.
const DAV_KEYS: [&str; 4] = ["phone_dav_url", "phone_dav_user", "phone_dav_pass", "phone_dav_folder"];

/// Phone sync for this Profile (setting `phone_mode`: absent, `serve` or `dav`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhoneMode {
    Off,
    /// Inkreel is the server: Komikku syncs with this computer.
    Serve,
    /// My own server: Inkreel and Komikku both sync with a WebDAV server.
    Dav,
}

impl PhoneMode {
    pub fn of(store: &ProfileStore) -> Self {
        match store.setting("phone_mode").ok().flatten().as_deref() {
            Some("serve") => Self::Serve,
            Some("dav") => Self::Dav,
            _ => Self::Off,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Off => "",
            Self::Serve => "serve",
            Self::Dav => "dav",
        }
    }
}

fn phone_address() -> Option<String> {
    crate::phone_server::home_address().map(|ip| format!("http://{ip}:{}", crate::phone_server::PHONE_PORT))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Interval(pub u32);

impl std::fmt::Display for Interval {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            0 => f.write_str("Off (only when the app opens)"),
            1 => f.write_str("Every hour"),
            h => write!(f, "Every {h} hours"),
        }
    }
}

impl State {
    pub fn load(store: &ProfileStore) -> Self {
        Self {
            mode: crate::screens::reader::effective_mode(store, None),
            spread: crate::screens::reader::spread_mode(store),
            auto_webtoon: crate::screens::reader::auto_webtoon_enabled(store),
            bg_match: crate::screens::reader::bg_match_enabled(store),
            similar_auto: crate::similar::auto_load(store),
            merged_sources: store.setting(inkreel_core::library::SHOW_MERGED_SOURCES_KEY).ok().flatten().as_deref() == Some("1"),
            reader_show_source: crate::screens::reader::show_source_enabled(store),
            similar_anilist: crate::similar::anilist_on(store),
            interval: Interval(UpdateState::interval_hours(store)),
            new_category: String::new(),
            renaming: None,
            new_pin: String::new(),
            rename: String::new(),
            delete_confirm: String::new(),
            delete_pin: String::new(),
            confirming_delete: false,
            busy: None,
            check_updates: store.setting(crate::app_update::CHECK_KEY).ok().flatten().as_deref() != Some("0"),
            source_settings: include_source_settings(store),
            delete_after_read: store.setting(DELETE_AFTER_READ_KEY).ok().flatten().as_deref() == Some("1"),
            downloads: store.download_totals().unwrap_or_default(),
            sync_folder: store.setting("sync_folder").ok().flatten().unwrap_or_default(),
            sync_key: store.setting("sync_key").ok().flatten().unwrap_or_default(),
            sync_last: store.setting("sync_last").ok().flatten().unwrap_or_default(),
            phone_mode: PhoneMode::of(store),
            phone_user: store.setting("phone_user").ok().flatten().unwrap_or_default(),
            phone_pass: store.setting("phone_pass").ok().flatten().unwrap_or_default(),
            phone_last: store.setting("phone_last").ok().flatten().unwrap_or_default(),
            phone_address: if PhoneMode::of(store) == PhoneMode::Serve { phone_address() } else { None },
            phone_dav: DAV_KEYS.map(|k| match store.setting(k).ok().flatten() {
                None if k == "phone_dav_folder" => crate::phone_client::DEFAULT_FOLDER.to_owned(),
                v => v.unwrap_or_default(),
            }),
            phone_pending: None,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Msg {
    Mode(ReadingMode),
    Spread(SpreadMode),
    AutoWebtoon(bool),
    BgMatch(bool),
    SimilarAuto(bool),
    MergedSources(bool),
    ReaderShowSource(bool),
    SimilarAniList(bool),
    DeleteAfterRead(bool),
    CheckUpdates(bool),
    NovelEmbed(bool),
    OpenDownloads,
    Interval(Interval),
    NewCategory(String),
    AddCategory,
    DeleteCategory(i64),
    RenameCategory(i64),
    CategoryName(String),
    SaveCategoryName,
    CancelCategoryName,
    MoveCategory(i64, i64),
    HideCategory(i64, bool),
    CreateBackup,
    BackupSaved(Result<Option<PathBuf>, String>),
    RestoreBackup,
    RestorePicked(Option<PathBuf>),
    Restored(i64, Result<(RestoreReport, PhoneSettings), String>),
    SourceSettings(bool),
    SyncFolder(String),
    SyncKey(String),
    SyncNewKey,
    SyncNow,
    /// The Profile it was for, then changes taken, changes sent, and any phone preview waiting for Go.
    Synced(i64, Result<(usize, usize, Option<BridgePreview>), String>),
    PhoneMode(PhoneMode),
    PhoneNewPassword,
    /// A field of "My own server" (address, username, password, folder) changed.
    PhoneDav(usize, String),
    /// User pressed Go on a first-sync or large-removal preview.
    PhoneConfirmGo,
    /// User dismissed the preview without syncing.
    PhoneConfirmCancel,
    NewPin(String),
    SetPin,
    RemovePin,
    Rename(String),
    SaveName,
    Color(i64),
    Hidden(bool),
    PickPicture,
    PicturePicked(Option<PathBuf>),
    PictureReady(Result<Vec<u8>, String>),
    RemovePicture,
    AskDelete,
    DeleteConfirm(String),
    DeletePin(String),
    Delete,
    CancelDelete,
}

/// Profile setting: whether Backups carry Source settings, out and in ("0" = no).
const SOURCE_SETTINGS_KEY: &str = "backup_source_settings";

fn include_source_settings(store: &ProfileStore) -> bool {
    store.setting(SOURCE_SETTINGS_KEY).ok().flatten().as_deref() != Some("0")
}

/// A Backup of this Profile, with the Source settings as they are here now (unless left out).
pub fn backup_bytes(store: &ProfileStore) -> Result<Vec<u8>, String> {
    let with_settings = include_source_settings(store);
    if with_settings {
        let known = store.source_prefs().map_err(|e| e.to_string())?;
        let changed = inkreel_runner::changed_source_settings(&store.runner_dir(), &known);
        store.merge_source_prefs(&changed).map_err(|e| e.to_string())?;
    }
    let mut backup = inkreel_core::backup::create(store).map_err(|e| e.to_string())?;
    if !with_settings {
        backup.source_preferences.clear();
    }
    backup.encode_gzip().map_err(|e| e.to_string())
}

/// The outcome of using a Backup's Source settings in the open Profile.
#[derive(Clone, Debug)]
pub struct PhoneSettingsUsed {
    profile: i64,
    /// The session's runner, to tell the same session from the Profile opened again.
    runner: crate::runner_handle::RunnerHandle,
    summary: String,
    written: Result<usize, String>,
    resume_update: bool,
}

impl App {
    /// Sync now is done; the person may be on another screen, or in another Profile, by now.
    /// Shown only in the Profile it was for: never a hidden Profile's outcome in another one.
    fn synced(&mut self, profile: i64, result: Result<(usize, usize, Option<BridgePreview>), String>) -> Task<Message> {
        let Some(s) = self.session.as_mut().filter(|s| s.profile.id == profile) else { return Task::none() };
        if let Screen::Settings(state) = &mut self.screen {
            state.busy = None;
            state.sync_last = s.store.setting("sync_last").ok().flatten().unwrap_or_default();
            state.phone_last = s.store.setting("phone_last").ok().flatten().unwrap_or_default();
            if let Ok((_, _, preview)) = &result {
                state.phone_pending = preview.clone();
            }
        }
        match result {
            Ok((taken, sent, Some(_))) if taken > 0 || sent > 0 => {
                self.toast(format!("Synced {taken} taken, {sent} sent; phone sync waiting for Go"));
            }
            Ok((_, _, Some(_))) => {
                self.toast("Phone sync waiting for Go — review what it will do below");
            }
            Ok((taken, sent, None)) => self.toast(format!("Synced: {taken} changes taken, {sent} sent")),
            Err(e) => self.error(format!("Couldn't sync: {e}")),
        }
        // The folder may have taken changes even when the phone's server failed, or the other way.
        self.sync_took_changes()
    }

    /// A Restore into the open Profile is done; the person may be on another screen by now.
    fn restored(&mut self, profile: i64, result: Result<(RestoreReport, PhoneSettings), String>) -> Task<Message> {
        let Some(s) = self.session.as_mut().filter(|s| s.profile.id == profile) else { return Task::none() };
        if let Screen::Settings(state) = &mut self.screen {
            state.busy = None;
        }
        let (report, phone) = match result {
            Ok(r) => r,
            Err(e) => {
                self.error(format!("Couldn't restore that Backup: {e}"));
                return Task::none();
            }
        };
        // Restored twice before answering: still one question for each.
        for repo in &report.new_repos {
            if !s.pending_repos.iter().any(|r| r.index_url == repo.index_url) {
                s.pending_repos.push(repo.clone());
            }
        }
        s.install_offer = Some(crate::install_all::Offer::new(phone.source_ids()));
        s.reload_library();
        // The Backup may have brought covers picked on the phone.
        s.covers.retain(|k, _| !matches!(k, crate::app::CoverKey::Manga(_)));
        let summary = restore_summary(&report);
        if phone.count() > 0 && include_source_settings(&s.store) {
            return self.use_phone_settings(phone, summary);
        }
        self.toast(summary);
        self.check_install_offer()
    }

    /// Put the phone's Source settings over the open Profile's. The runner has to be stopped for
    /// it, so what it was doing steps aside and carries on afterwards.
    fn use_phone_settings(&mut self, phone: PhoneSettings, summary: String) -> Task<Message> {
        let Some(s) = &mut self.session else { return Task::none() };
        s.downloads.hold();
        let resume_update = s.update.interrupt();
        s.runner_state = RunnerState::Starting;
        let (runner, data, profile) = (s.runner.clone(), self.data.clone(), s.profile.id);
        Task::perform(
            async move {
                let written = runner
                    .while_stopped(move || {
                        // Deleted while the runner was stopping: don't make its folder again.
                        if !data.profile_dir(profile).join("profile.db").exists() {
                            return Err("the Profile is gone".to_owned());
                        }
                        let store = ProfileStore::open(&data, profile).map_err(|e| e.to_string())?;
                        let n = inkreel_runner::write_phone_source_settings(&store.runner_dir(), &phone.prefs).map_err(|e| e.to_string())?;
                        store.merge_source_prefs(&phone.prefs).map_err(|e| e.to_string())?;
                        Ok(n)
                    })
                    .await
                    .flatten();
                // The runner is started again by the answer, and only if this session is still open.
                Box::new(PhoneSettingsUsed { profile, runner, summary, written, resume_update })
            },
            Message::PhoneSettingsUsed,
        )
    }

    pub fn phone_settings_used(&mut self, done: PhoneSettingsUsed) -> Task<Message> {
        let Some(s) = self.session.as_mut().filter(|s| s.profile.id == done.profile && s.runner.is(&done.runner)) else {
            return Task::none();
        };
        s.downloads.held = false;
        match done.written {
            Ok(n) => {
                let sources = if n == 1 { "1 Source".to_owned() } else { format!("{n} Sources") };
                self.toast(format!("{}. Phone settings used for {sources}", done.summary));
            }
            Err(e) => self.error(format!("{}, but your phone's Source settings couldn't be used: {e}", done.summary)),
        }
        let started = self.start_runner();
        let downloads = self.pump_downloads();
        let update = if done.resume_update { self.start_library_update() } else { Task::none() };
        Task::batch([started, downloads, update])
    }

    pub fn update_settings(&mut self, msg: Msg) -> Task<Message> {
        if let Msg::Restored(profile, result) = msg {
            return self.restored(profile, result);
        }
        if let Msg::Synced(profile, result) = msg {
            return self.synced(profile, result);
        }
        let (Screen::Settings(state), Some(s)) = (&mut self.screen, &mut self.session) else { return Task::none() };
        // The phone server's logins changed.
        let mut refresh_phone = false;
        match msg {
            Msg::PhoneDav(i, v) => {
                let Some(key) = DAV_KEYS.get(i) else { return Task::none() };
                let _ = s.store.set_setting(key, &v);
                // Another server or folder holds another file.
                if matches!(*key, "phone_dav_url" | "phone_dav_folder") {
                    let _ = s.store.phone_forget();
                }
                state.phone_dav[i] = v;
                state.phone_pending = None;
                s.phone_dav_on = crate::phone_client::is_on(&s.store);
            }
            Msg::PhoneMode(m) => {
                if m != state.phone_mode {
                    // The phone's file is another one now.
                    let _ = s.store.phone_forget();
                }
                let _ = s.store.set_setting("phone_mode", m.key());
                if m == PhoneMode::Serve {
                    if let Ok((user, pass)) = s.store.phone_login() {
                        (state.phone_user, state.phone_pass) = (user, pass);
                    }
                    state.phone_address = phone_address();
                }
                state.phone_mode = m;
                state.phone_pending = None;
                s.phone_dav_on = crate::phone_client::is_on(&s.store);
                refresh_phone = true;
            }
            Msg::PhoneConfirmCancel => {
                state.phone_pending = None;
            }
            Msg::PhoneConfirmGo => {
                state.phone_pending = None;
                state.busy = Some("Syncing…");
                let data = self.data.clone();
                let profile = s.profile.id;
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let store = ProfileStore::open(&data, profile).map_err(|e| e.to_string())?;
                            sync_now_all(&store, true)
                        })
                        .await
                        .map_err(|e| e.to_string())?
                    },
                    move |r| Message::Settings(Msg::Synced(profile, r)),
                );
            }
            Msg::PhoneNewPassword => {
                if let Ok(p) = s.store.phone_new_password() {
                    state.phone_pass = p;
                }
                refresh_phone = true;
            }
            Msg::Mode(m) => {
                state.mode = m;
                let _ = s.store.set_setting(DEFAULT_MODE_KEY, m.key());
            }
            Msg::Spread(sp) => {
                state.spread = sp;
                let _ = s.store.set_setting(SPREAD_KEY, sp.key());
            }
            Msg::AutoWebtoon(on) => {
                state.auto_webtoon = on;
                let _ = s.store.set_setting(AUTO_WEBTOON_KEY, if on { "1" } else { "0" });
            }
            Msg::BgMatch(on) => {
                state.bg_match = on;
                let _ = s.store.set_setting(BG_MATCH_KEY, if on { "1" } else { "0" });
            }
            Msg::SimilarAuto(on) => {
                state.similar_auto = on;
                let _ = s.store.set_setting(crate::similar::AUTO_KEY, if on { "1" } else { "0" });
            }
            Msg::MergedSources(on) => {
                state.merged_sources = on;
                let _ = s.store.set_setting(inkreel_core::library::SHOW_MERGED_SOURCES_KEY, if on { "1" } else { "0" });
                s.reload_library();
            }
            Msg::ReaderShowSource(on) => {
                state.reader_show_source = on;
                let _ = s.store.set_setting(SHOW_SOURCE_KEY, if on { "1" } else { "0" });
            }
            Msg::SimilarAniList(on) => {
                state.similar_anilist = on;
                let _ = s.store.set_setting(crate::similar::ANILIST_KEY, if on { "1" } else { "0" });
            }
            Msg::DeleteAfterRead(on) => {
                state.delete_after_read = on;
                let _ = s.store.set_setting(DELETE_AFTER_READ_KEY, if on { "1" } else { "0" });
            }
            Msg::SourceSettings(on) => {
                state.source_settings = on;
                let _ = s.store.set_setting(SOURCE_SETTINGS_KEY, if on { "1" } else { "0" });
            }
            Msg::CheckUpdates(on) => {
                state.check_updates = on;
                let _ = s.store.set_setting(crate::app_update::CHECK_KEY, if on { "1" } else { "0" });
            }
            Msg::NovelEmbed(on) => {
                crate::novel::set_embed_wanted(&self.profiles, on);
                self.toast("Takes effect the next time Inkreel starts");
            }
            Msg::OpenDownloads => {
                let dir = s.store.downloads_dir();
                let _ = std::fs::create_dir_all(&dir);
                let _ = open::that_detached(dir);
            }
            Msg::Interval(i) => {
                state.interval = i;
                let _ = s.store.set_setting(INTERVAL_KEY, &i.0.to_string());
                s.update.last_run = Some(std::time::Instant::now());
            }
            Msg::NewCategory(v) => state.new_category = v,
            Msg::AddCategory => {
                let name = state.new_category.trim().to_owned();
                if !name.is_empty() {
                    let _ = s.store.create_category(&name);
                    state.new_category.clear();
                    s.reload_library();
                }
            }
            Msg::DeleteCategory(id) => {
                let _ = s.store.delete_category(id);
                s.reload_library();
            }
            Msg::RenameCategory(id) => {
                let name = s.categories.iter().find(|c| c.id == id).map(|c| c.name.trim().to_owned());
                state.renaming = name.map(|n| (id, n));
                return iced::widget::operation::focus(category_name_box());
            }
            Msg::CategoryName(v) => {
                if let Some((_, name)) = &mut state.renaming {
                    *name = v;
                }
            }
            Msg::CancelCategoryName => state.renaming = None,
            Msg::SaveCategoryName => {
                let Some((id, name)) = state.renaming.clone() else { return Task::none() };
                let name = name.trim().to_owned();
                if name.is_empty() {
                    return Task::none();
                }
                match s.store.rename_category(id, &name) {
                    Ok(true) => {
                        state.renaming = None;
                        s.reload_library();
                    }
                    Ok(false) => self.toast(format!("There's already a category called \"{name}\"")),
                    Err(e) => self.toast(format!("Couldn't rename: {e}")),
                }
            }
            Msg::HideCategory(id, hidden) => {
                if let Err(e) = s.store.set_category_hidden(id, hidden) {
                    self.error(format!("Couldn't change that category: {e}"));
                    return Task::none();
                }
                s.reload_library();
            }
            Msg::MoveCategory(id, delta) => {
                let _ = s.store.move_category(id, delta);
                s.reload_library();
            }
            Msg::CreateBackup => {
                state.busy = Some("Creating Backup…");
                let data = self.data.clone();
                let profile = s.profile.id;
                let name = format!("inkreel_{}_{}.tachibk", s.profile.name.replace(' ', "_"), today());
                return Task::perform(
                    async move {
                        let bytes = tokio::task::spawn_blocking(move || {
                            let store = ProfileStore::open(&data, profile).map_err(|e| e.to_string())?;
                            backup_bytes(&store)
                        })
                        .await
                        .map_err(|e| e.to_string())??;
                        let Some(file) = rfd::AsyncFileDialog::new()
                            .set_title("Save Backup")
                            .set_file_name(&name)
                            .add_filter("Mihon backup", &["tachibk"])
                            .save_file()
                            .await
                        else {
                            return Ok(None);
                        };
                        tokio::fs::write(file.path(), bytes).await.map_err(|e| e.to_string())?;
                        Ok(Some(file.path().to_path_buf()))
                    },
                    |r| Message::Settings(Msg::BackupSaved(r)),
                );
            }
            Msg::BackupSaved(r) => {
                state.busy = None;
                match r {
                    Ok(Some(p)) => self.toast(format!(
                        "Backup saved to {} — restore it in Mihon on your phone",
                        p.display()
                    )),
                    Ok(None) => {}
                    Err(e) => self.error(format!("Couldn't create the Backup: {e}")),
                }
            }
            Msg::RestoreBackup => {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .set_title("Choose a Mihon backup")
                            .add_filter("Mihon backup", &["tachibk", "proto.gz"])
                            .pick_file()
                            .await
                            .map(|f| f.path().to_path_buf())
                    },
                    |p| Message::Settings(Msg::RestorePicked(p)),
                );
            }
            Msg::RestorePicked(Some(path)) => {
                state.busy = Some("Restoring…");
                let data = self.data.clone();
                let profile = s.profile.id;
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let backup = tachibk::Backup::read_file(&path).map_err(|e| e.to_string())?;
                            let store = ProfileStore::open(&data, profile).map_err(|e| e.to_string())?;
                            let report = inkreel_core::backup::restore(&store, &backup).map_err(|e| e.to_string())?;
                            Ok((report, PhoneSettings::from_backup(&backup)))
                        })
                        .await
                        .map_err(|e| e.to_string())?
                    },
                    move |r| Message::Settings(Msg::Restored(profile, r)),
                );
            }
            Msg::RestorePicked(None) => {}
            Msg::Restored(..) | Msg::Synced(..) => {}
            Msg::SyncFolder(v) => {
                let _ = s.store.set_setting("sync_folder", &v);
                state.sync_folder = v;
            }
            Msg::SyncKey(v) => {
                let _ = s.store.set_setting("sync_key", &v);
                state.sync_key = v;
            }
            Msg::SyncNewKey => {
                state.sync_key = inkreel_core::sync::SyncKey::generate().to_text();
                let _ = s.store.set_setting("sync_key", &state.sync_key);
            }
            Msg::SyncNow => {
                state.busy = Some("Syncing…");
                let data = self.data.clone();
                let profile = s.profile.id;
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let store = ProfileStore::open(&data, profile).map_err(|e| e.to_string())?;
                            sync_now_all(&store, false)
                        })
                        .await
                        .map_err(|e| e.to_string())?
                    },
                    move |r| Message::Settings(Msg::Synced(profile, r)),
                );
            }
            Msg::NewPin(v) => state.new_pin = v.chars().filter(char::is_ascii_digit).take(6).collect(),
            Msg::SetPin => match self.profiles.set_pin(s.profile.id, Some(&state.new_pin)) {
                Ok(()) => {
                    state.new_pin.clear();
                    s.profile.has_pin = true;
                    self.toast("PIN set");
                }
                Err(e) => self.error(e.to_string()),
            },
            Msg::RemovePin => match self.profiles.set_pin(s.profile.id, None) {
                Ok(()) => {
                    s.profile.has_pin = false;
                    self.toast("PIN removed");
                }
                Err(e) => self.error(format!("Couldn't remove the PIN: {e}. Show the profile on the picker first.")),
            },
            Msg::Color(c) => {
                if self.profiles.set_color(s.profile.id, c).is_ok() {
                    s.profile.color = c;
                }
            }
            Msg::Hidden(on) => match self.profiles.set_hidden(s.profile.id, on) {
                Ok(()) => {
                    s.profile.hidden = on;
                    // Shown again: its theme now (not the one from before it was hidden) is the picker's.
                    crate::appearance::remember_for_picker(&self.profiles, &s.profile, ui::theme_kind());
                    self.toast(if on {
                        "Hidden. To open it: Ctrl+Shift+N on the profile picker, then your PIN"
                    } else {
                        "Shown on the profile picker again"
                    });
                }
                Err(e) => self.error(e.to_string()),
            },
            Msg::PickPicture => {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .set_title("Choose a picture")
                            .add_filter("Pictures", &["png", "jpg", "jpeg", "webp", "gif", "bmp"])
                            .pick_file()
                            .await
                            .map(|f| f.path().to_path_buf())
                    },
                    |p| Message::Settings(Msg::PicturePicked(p)),
                );
            }
            Msg::PicturePicked(path) => {
                let Some(path) = path else { return Task::none() };
                state.busy = Some("Loading picture…");
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || crate::screens::profiles::square_png(&path))
                            .await
                            .map_err(|e| e.to_string())?
                    },
                    |r| Message::Settings(Msg::PictureReady(r)),
                );
            }
            Msg::PictureReady(result) => {
                state.busy = None;
                match result.and_then(|png| self.profiles.set_avatar(s.profile.id, Some(&png)).map_err(|e| e.to_string())) {
                    Ok(()) => self.refresh_avatars(),
                    Err(e) => self.error(format!("Couldn't use that picture: {e}")),
                }
            }
            Msg::RemovePicture => {
                let _ = self.profiles.set_avatar(s.profile.id, None);
                self.refresh_avatars();
            }
            Msg::Rename(v) => state.rename = v,
            Msg::SaveName => match self.profiles.rename(s.profile.id, &state.rename) {
                Ok(()) => {
                    s.profile.name = state.rename.trim().to_owned();
                    state.rename.clear();
                }
                Err(e) => self.error(e.to_string()),
            },
            Msg::AskDelete => state.confirming_delete = true,
            Msg::CancelDelete => {
                state.confirming_delete = false;
                state.delete_confirm.clear();
                state.delete_pin.clear();
            }
            Msg::DeleteConfirm(v) => state.delete_confirm = v,
            Msg::DeletePin(v) => state.delete_pin = v.chars().filter(char::is_ascii_digit).take(6).collect(),
            Msg::Delete => {
                if state.delete_confirm.trim() != s.profile.name {
                    self.error("Type the Profile's name exactly to delete it");
                    return Task::none();
                }
                if s.profile.has_pin && self.profiles.verify_pin(s.profile.id, &state.delete_pin).is_err() {
                    self.error("Wrong PIN");
                    return Task::none();
                }
                let id = s.profile.id;
                let runner = s.runner.clone();
                self.session = None;
                ui::set_theme(crate::appearance::picker_theme(&self.profiles));
                self.screen = Screen::Profiles(crate::screens::profiles::State::new(&self.profiles));
                // Stop this Profile's runner before removing its folder.
                return Task::perform(
                    async move {
                        runner.stop().await;
                        id
                    },
                    Message::DeleteProfile,
                );
            }
        }
        if refresh_phone {
            self.refresh_phone_server();
        }
        Task::none()
    }
}

fn human_bytes(b: i64) -> String {
    let b = b as f64;
    if b >= 1e9 {
        format!("{:.1} GB", b / 1e9)
    } else {
        format!("{:.0} MB", b / 1e6)
    }
}

/// Linux only: novels open in their own window (native Wayland), or inside this one via XWayland.
fn novel_window<'a>() -> Element<'a, Message> {
    if !cfg!(target_os = "linux") {
        return space().height(0).into();
    }
    column![
        checkbox(crate::novel::embed_wanted())
            .font(ui::look().font).label("Show EPUB novels inside the main window")
            .on_toggle(|on| Message::Settings(Msg::NovelEmbed(on))),
        ui::muted(
            "Off: novels open in their own window. On: Inkreel runs through XWayland so the novel can sit inside its window \
             (text may look slightly soft with fractional scaling). Takes effect the next time Inkreel starts.",
        ),
    ]
    .spacing(4)
    .into()
}

fn today() -> String {
    let ms = inkreel_core::now_millis();
    crate::screens::manga::format_date(ms)
}

pub fn view<'a>(state: &'a State, s: &'a crate::app::Session, app: &'a App) -> Element<'a, Message> {
    let reading = ui::card(
        column![
            ui::text("Reading").size(16),
            row![
                ui::muted("Default Reading Mode").width(220),
                pick_list(&ReadingMode::ALL[..], Some(state.mode), |m| Message::Settings(Msg::Mode(m))).style(ui::select).font(ui::look().font).text_size(14),
            ]
            .align_y(Alignment::Center),
            ui::muted("Each manga can override this from its page or inside the reader."),
            row![
                ui::muted("Pages per screen (paged)").width(220),
                pick_list(&SpreadMode::ALL[..], Some(state.spread), |sp| Message::Settings(Msg::Spread(sp))).style(ui::select).font(ui::look().font).text_size(14),
            ]
            .align_y(Alignment::Center),
            checkbox(state.auto_webtoon)
                .font(ui::look().font)
                .label("Automatically switch to Webtoon for long-strip chapters")
                .on_toggle(|on| Message::Settings(Msg::AutoWebtoon(on))),
            checkbox(state.bg_match)
                .font(ui::look().font)
                .label("Match reader background to the page")
                .on_toggle(|on| Message::Settings(Msg::BgMatch(on))),
            novel_window(),
        ]
        .spacing(10),
    );

    let similar = ui::card(
        column![
            ui::text("Similar titles").size(16),
            ui::muted(
                "On a manga's page: what else its Source has under the words of its title, and what AniList's readers also liked. Clicking an author's name there searches every Source for it."
            ),
            checkbox(state.similar_auto)
                .font(ui::look().font)
                .label("Load Similar titles when a manga's page opens")
                .on_toggle(|on| Message::Settings(Msg::SimilarAuto(on))),
            checkbox(state.similar_anilist)
                .font(ui::look().font)
                .label("Ask AniList for what readers also liked")
                .on_toggle(|on| Message::Settings(Msg::SimilarAniList(on))),
            ui::muted("Sends the manga's title to AniList, and nothing else. Off: that row isn't shown and nothing is sent."),
        ]
        .spacing(10),
    );

    let downloads = ui::card(
        column![
            ui::text("Downloads").size(16),
            ui::muted(
                "Chapters stream while you read. Download them from a manga's page to read offline. Downloads belong to this Profile only."
            ),
            checkbox(state.delete_after_read)
                .font(ui::look().font).label("Delete a downloaded chapter after reading it")
                .on_toggle(|on| Message::Settings(Msg::DeleteAfterRead(on))),
            row![
                ui::muted(format!("{} chapters · {}", state.downloads.0, human_bytes(state.downloads.1))),
                button(ui::text("Open folder").size(13)).on_press(Message::Settings(Msg::OpenDownloads)).style(ui::ghost),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        ]
        .spacing(10),
    );

    let intervals: Vec<Interval> = INTERVAL_CHOICES.iter().map(|h| Interval(*h)).collect();
    let library = ui::card(
        column![
            ui::text("Library Update").size(16),
            ui::muted("New chapters are checked when the app opens and when you ask. Nothing runs while Inkreel is closed."),
            row![
                ui::muted("Also check").width(220),
                pick_list(intervals, Some(state.interval), |i| Message::Settings(Msg::Interval(i))).style(ui::select).font(ui::look().font).text_size(14),
            ]
            .align_y(Alignment::Center),
        ]
        .spacing(10),
    );

    let merged = ui::card(
        column![
            ui::text("Merged manga").size(16),
            ui::muted(
                "A merged manga is one Library entry for the same manga on several Sources, with one chapter list. Merge from a manga's page. Its Sources stay in the Library but aren't shown there."
            ),
            checkbox(state.merged_sources)
                .font(ui::look().font)
                .label("Show a merged manga's Sources in the Library too")
                .on_toggle(|on| Message::Settings(Msg::MergedSources(on))),
            checkbox(state.reader_show_source)
                .font(ui::look().font)
                .label("Show each chapter's Source in the reader")
                .on_toggle(|on| Message::Settings(Msg::ReaderShowSource(on))),
        ]
        .spacing(10),
    );

    let mut cats = column![ui::text("Categories").size(16)].spacing(8);
    if s.categories.len() > 1 {
        cats = cats.push(ui::muted("The Library shows category tabs in this order."));
    }
    if !s.categories.is_empty() {
        cats = cats.push(ui::muted(
            "Hiding a category takes away its tab, and leaves manga that are in no other out of the Library list. They still get new chapters.",
        ));
    }
    let last = s.categories.len().saturating_sub(1);
    for (i, c) in s.categories.iter().enumerate() {
        let id = c.id;
        let arrow = |label: &'static str, delta: i64, enabled: bool| {
            button(ui::text(label).size(13))
                .on_press_maybe(enabled.then_some(Message::Settings(Msg::MoveCategory(id, delta))))
                .style(ui::ghost)
        };
        let line = match &state.renaming {
            Some((rid, name)) if *rid == id => row![
                ui::text_input("Category name", name)
                    .id(category_name_box())
                    .on_input(|v| Message::Settings(Msg::CategoryName(v)))
                    .on_submit(Message::Settings(Msg::SaveCategoryName)),
                button(ui::text("Save").size(13)).on_press(Message::Settings(Msg::SaveCategoryName)).style(ui::secondary),
                button(ui::text("Cancel").size(13)).on_press(Message::Settings(Msg::CancelCategoryName)).style(ui::ghost),
            ]
            .spacing(6),
            _ => row![
                row![ui::text(c.name.trim()).size(14), c.hidden.then(|| ui::muted("hidden").size(12))]
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .width(Length::Fill),
                arrow("↑", -1, i > 0),
                arrow("↓", 1, i < last),
                // A fixed width keeps the arrows of all rows in line.
                button(ui::text(if c.hidden { "Show" } else { "Hide" }).size(13).width(Length::Fill).align_x(Alignment::Center))
                    .width(60)
                    .on_press(Message::Settings(Msg::HideCategory(id, !c.hidden)))
                    .style(ui::ghost),
                button(ui::text("Rename").size(13)).on_press(Message::Settings(Msg::RenameCategory(id))).style(ui::ghost),
                button(ui::text("Delete").size(13)).on_press(Message::Settings(Msg::DeleteCategory(id))).style(ui::ghost),
            ]
            .spacing(2),
        };
        cats = cats.push(line.align_y(Alignment::Center));
    }
    cats = cats.push(
        row![
            ui::text_input("New category", &state.new_category)
                .on_input(|v| Message::Settings(Msg::NewCategory(v)))
                .on_submit(Message::Settings(Msg::AddCategory)),
            button(ui::text("Add")).on_press(Message::Settings(Msg::AddCategory)).style(ui::secondary),
        ]
        .spacing(8),
    );

    let busy = state.busy.is_some();
    let backup = ui::card(
        column![
            ui::text("Backups").size(16),
            ui::muted(
                "Backups use Mihon's format and contain only this Profile's data. Restoring adds what's missing and never removes anything."
            ),
            checkbox(state.source_settings)
                .font(ui::look().font)
                .label("Include Source settings")
                .on_toggle(|v| Message::Settings(Msg::SourceSettings(v))),
            ui::muted(
                "Creating: the ones you changed here go along to your phone. Restoring: the ones in the Backup replace yours here. \
                 A login typed into a Source's settings can be read in the file."
            ),
            row![
                button(ui::text("Create Backup…")).on_press_maybe((!busy).then_some(Message::Settings(Msg::CreateBackup))).style(ui::primary),
                button(ui::text("Restore a Backup…")).on_press_maybe((!busy).then_some(Message::Settings(Msg::RestoreBackup))).style(ui::secondary),
                ui::muted(state.busy.unwrap_or("")),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        ]
        .spacing(10),
    );

    let mut sync = column![
        ui::text("Sync").size(16),
        ui::muted(
            "Keeps this Profile in step with Inkreel on your other computers through a folder they share (Syncthing, a network drive, a USB stick). No account and no server. The files are encrypted: only someone with this key can read them, so put the same key on the other computer. Each Profile needs a key of its own."
        ),
    ]
    .spacing(10);
    // Shown only inside the hidden Profile itself.
    if s.profile.hidden {
        sync = sync.push(ui::muted(
            "This Profile is hidden: give it a folder of its own. Next to your other Profiles' files, its files would show that one more Profile syncs there.",
        ));
    }
    let sync = ui::card(
        sync.push(column![

            ui::text_input("Folder, for example /home/you/Sync/inkreel", &state.sync_folder).on_input(|v| Message::Settings(Msg::SyncFolder(v))),
            row![
                ui::text_input("Key", &state.sync_key).on_input(|v| Message::Settings(Msg::SyncKey(v))),
                button(ui::text("New key")).on_press(Message::Settings(Msg::SyncNewKey)).style(ui::secondary),
            ]
            .spacing(8),
            row![
                button(ui::text("Sync now")).on_press_maybe((!busy).then_some(Message::Settings(Msg::SyncNow))).style(ui::primary),
                ui::muted(sync_status(&state.sync_last)),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        ]
        .spacing(10))
        .push(phone_view(state, s, app)),
    );

    let pin_row = if s.profile.has_pin {
        row![
            ui::text_input("New PIN", &state.new_pin).secure(true).on_input(|v| Message::Settings(Msg::NewPin(v))).width(160),
            button(ui::text("Change PIN")).on_press(Message::Settings(Msg::SetPin)).style(ui::secondary),
            button(ui::text("Remove PIN")).on_press(Message::Settings(Msg::RemovePin)).style(ui::ghost),
        ]
    } else {
        row![
            ui::text_input("PIN (4–6 digits)", &state.new_pin).secure(true).on_input(|v| Message::Settings(Msg::NewPin(v))).width(160),
            button(ui::text("Set PIN")).on_press(Message::Settings(Msg::SetPin)).style(ui::secondary),
        ]
    };
    let has_picture = app.avatars.contains_key(&s.profile.id);
    let mut picture = column![
        button(ui::text(if has_picture { "Change picture" } else { "Add picture" }).size(13))
            .on_press_maybe(state.busy.is_none().then_some(Message::Settings(Msg::PickPicture)))
            .style(ui::secondary),
    ]
    .spacing(4)
    .align_x(Alignment::Center);
    if has_picture {
        picture = picture.push(button(ui::text("Remove").size(13)).on_press(Message::Settings(Msg::RemovePicture)).style(ui::ghost));
    }
    let swatches = row((0..ui::AVATAR_COLORS.len() as i64).map(|c| -> Element<'a, Message> {
        let selected = c == s.profile.color;
        button(space().width(22).height(22))
            .on_press(Message::Settings(Msg::Color(c)))
            .padding(0)
            .style(move |_, _| button::Style {
                background: Some(ui::AVATAR_COLORS[c as usize].into()),
                border: iced::Border { radius: 999.0.into(), width: if selected { 3.0 } else { 0.0 }, color: ui::look().strong },
                ..Default::default()
            })
            .into()
    }))
    .spacing(8);
    let hidden = column![
        checkbox(s.profile.hidden)
            .font(ui::look().font).label("Hide this profile from the profile picker")
            .on_toggle_maybe(s.profile.has_pin.then_some(|on| Message::Settings(Msg::Hidden(on)))),
        ui::muted(if s.profile.has_pin {
            "To open a hidden profile, press Ctrl+Shift+N on the profile picker and type its PIN. \
             Wrong PINs lock PIN entry for a while. It's hidden, not encrypted: someone with access to your \
             computer account can still find its files."
        } else {
            "Set a PIN first: a hidden profile always needs one."
        }),
    ]
    .spacing(6);
    let mut profile = column![
        ui::text("Your profile").size(16),
        row![
            column![app.avatar(&s.profile, 88.0), picture].spacing(8).align_x(Alignment::Center),
            column![
                row![
                    ui::text_input(&s.profile.name, &state.rename).on_input(|v| Message::Settings(Msg::Rename(v))).on_submit(Message::Settings(Msg::SaveName)).width(240),
                    button(ui::text("Rename")).on_press(Message::Settings(Msg::SaveName)).style(ui::secondary),
                ]
                .spacing(8),
                row![ui::muted("Colour").width(60), swatches].align_y(Alignment::Center),
                pin_row.spacing(8).align_y(Alignment::Center),
                ui::muted("A PIN keeps other people at this computer out of your Profile. It doesn't encrypt anything."),
            ]
            .spacing(12),
        ]
        .spacing(24),
        container(space()).height(1).width(Length::Fill).style(|_| container::Style { background: Some(ui::look().border.into()), ..Default::default() }),
        hidden,
    ]
    .spacing(14);
    if state.confirming_delete {
        let mut confirm = column![
            ui::text(format!(
                "Delete \"{}\"? This removes its Library, progress, history, Extensions and settings. Files in its Local Library are not touched.",
                s.profile.name
            ))
            .size(14),
            button(ui::text("Create a Backup first…")).on_press(Message::Settings(Msg::CreateBackup)).style(ui::secondary),
            ui::text_input("Type the Profile's name to confirm", &state.delete_confirm)
                .on_input(|v| Message::Settings(Msg::DeleteConfirm(v))),
        ]
        .spacing(8);
        if s.profile.has_pin {
            confirm = confirm.push(
                ui::text_input("PIN", &state.delete_pin).secure(true).on_input(|v| Message::Settings(Msg::DeletePin(v))),
            );
        }
        confirm = confirm.push(
            row![
                button(ui::text("Delete Profile")).on_press(Message::Settings(Msg::Delete)).style(ui::danger),
                button(ui::text("Cancel")).on_press(Message::Settings(Msg::CancelDelete)).style(ui::ghost),
            ]
            .spacing(8),
        );
        profile = profile.push(confirm);
    } else {
        profile = profile.push(button(ui::text("Delete this Profile…")).on_press(Message::Settings(Msg::AskDelete)).style(ui::ghost));
    }

    let themes = row(ui::ThemeKind::ALL.map(|k| -> Element<'a, Message> {
        button(ui::text(k.label()).size(14))
            .on_press(Message::SetTheme(k))
            .padding([6, 16])
            .style(ui::chip(k == ui::theme_kind()))
            .into()
    }))
    .spacing(8);
    let appearance = ui::card(
        column![
            ui::text("Appearance").size(16),
            row![ui::muted("Theme").width(220), themes].align_y(Alignment::Center),
            ui::muted("Book: paper, ink and a book typeface. Each Profile keeps its own."),
        ]
        .spacing(10),
    );

    scrollable(
        column![
            appearance,
            ui::card(profile),
            reading,
            similar,
            downloads,
            library,
            merged,
            ui::card(cats),
            backup,
            sync,
            ui::card(
                column![
                    ui::text("App updates").size(16),
                    checkbox(state.check_updates)
                        .font(ui::look().font).label("Check for a new Inkreel version when the app opens")
                        .on_toggle(|on| Message::Settings(Msg::CheckUpdates(on))),
                    ui::muted("Only shows a notice with a download link. Nothing is installed automatically."),
                ]
                .spacing(10)
            ),
            ui::muted(format!("Inkreel {} · Data folder: {}", env!("CARGO_PKG_VERSION"), s.store.covers_dir().parent().and_then(|p| p.parent()).and_then(|p| p.parent()).map(|p| p.display().to_string()).unwrap_or_default())),
        ]
        .spacing(14)
        .padding(20)
        .max_width(860),
    )
    .id(scroll_id())
    .height(Length::Fill)
    .into()
}

/// Sync now: through the folder, then with the phone's own server, each if set up (the folder
/// when neither is, to say what's missing). Changes taken and sent by both; any phone preview
/// waiting for Go; the errors of any.
pub(crate) fn sync_now_all(store: &ProfileStore, confirmed: bool) -> Result<(usize, usize, Option<BridgePreview>), String> {
    let folder_set = store.setting("sync_folder").ok().flatten().is_some_and(|f| !f.trim().is_empty());
    let phone_on = crate::phone_client::is_on(store);
    let (mut taken, mut sent, mut pending, mut errors) = (0usize, 0usize, None, Vec::new());
    if folder_set || !phone_on {
        match store.sync_now() {
            Ok(r) => {
                taken += r.pulled;
                sent += r.local_changes;
            }
            Err(e) => errors.push(e.to_string()),
        }
    }
    if phone_on {
        match crate::phone_client::sync_with_server_checked(store, inkreel_core::now_millis() as u64, confirmed) {
            Ok(crate::phone_client::PhoneSyncOutcome::Done(t, s)) => {
                taken += t;
                sent += s;
            }
            Ok(crate::phone_client::PhoneSyncOutcome::NeedsGo(preview)) => pending = Some(preview),
            Err(e) => errors.push(format!("phone: {e}")),
        }
    }
    if !errors.is_empty() {
        return Err(errors.join("; "));
    }
    Ok((taken, sent, pending))
}

/// Settings → Sync → Phone (Komikku).
fn phone_view<'a>(state: &'a State, s: &'a crate::app::Session, app: &'a App) -> Element<'a, Message> {
    let choice = |label: &'static str, m: PhoneMode| button(ui::text(label)).on_press(Message::Settings(Msg::PhoneMode(m))).style(ui::chip(state.phone_mode == m));
    let mut col = column![
        ui::text("Phone (Komikku)").size(15),
        ui::muted("Komikku's own sync, with WebDAV: your Library, reading progress, history, categories, Edit info and saved searches, both ways."),
        row![choice("Off", PhoneMode::Off), choice("Inkreel is the server", PhoneMode::Serve), choice("My own server", PhoneMode::Dav)].spacing(6),
    ]
    .spacing(10);
    if state.phone_mode == PhoneMode::Serve {
        if let Some(e) = &app.phone_server_error {
            col = col.push(ui::text(e).size(13).color(ui::look().danger));
        }
        let field = |name: &'static str, value: String| row![ui::muted(name).width(100), ui::text(value)].spacing(10).align_y(Alignment::Center);
        let address = state.phone_address.clone().unwrap_or_else(|| "This computer isn't on a network".into());
        col = col
            .push(ui::muted("In Komikku's sync settings choose WebDAV and enter:"))
            .push(
                column![
                    field("Address", address),
                    field("Folder", "komikku".into()),
                    field("Username", state.phone_user.clone()),
                    row![
                        field("Password", state.phone_pass.clone()),
                        button(ui::text("New password")).on_press(Message::Settings(Msg::PhoneNewPassword)).style(ui::secondary),
                    ]
                    .spacing(16)
                    .align_y(Alignment::Center),
                ]
                .spacing(6),
            )
            .push(ui::muted(phone_status(&state.phone_last, PhoneMode::Serve)))
            .push(ui::muted("Komikku's sync file isn't encrypted. This way it stays on this computer. Inkreel must be open for the phone to sync."));
        // Shown only inside the hidden Profile itself.
        if s.profile.hidden {
            col = col.push(ui::muted("This Profile is hidden: while this is on, Inkreel answers phones on the network even when no other Profile has it on."));
        }
    }
    if state.phone_mode == PhoneMode::Dav {
        let field = |i: usize, name: &'static str, hint: &'static str| {
            let input = ui::text_input(hint, &state.phone_dav[i]).secure(i == 2).on_input(move |v| Message::Settings(Msg::PhoneDav(i, v)));
            row![ui::muted(name).width(100), input].spacing(10).align_y(Alignment::Center)
        };
        let busy = state.busy.is_some();
        col = col
            .push(ui::muted("Enter the same in Komikku's sync settings (WebDAV):"))
            .push(
                column![
                    field(0, "Address", "https://dav.example.com/remote.php/dav/files/you"),
                    field(1, "Username", "Username"),
                    field(2, "Password", "Password"),
                    field(3, "Folder", "komikku"),
                ]
                .spacing(6),
            )
            .push(
                row![
                    button(ui::text("Sync now")).on_press_maybe((!busy).then_some(Message::Settings(Msg::SyncNow))).style(ui::secondary),
                    ui::muted(phone_status(&state.phone_last, PhoneMode::Dav)),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
        if let Some(preview) = &state.phone_pending {
            col = col.push(
                container(
                    column![
                        ui::text(preview.summary()).size(13),
                        row![
                            button(ui::text("Go")).on_press_maybe((!busy).then_some(Message::Settings(Msg::PhoneConfirmGo))).style(ui::primary),
                            button(ui::text("Cancel")).on_press(Message::Settings(Msg::PhoneConfirmCancel)).style(ui::ghost),
                        ]
                        .spacing(8),
                    ]
                    .spacing(8),
                )
                .padding(12)
                .style(|_| container::Style {
                    border: iced::Border { radius: 8.0.into(), width: 1.0, color: ui::look().border },
                    ..Default::default()
                }),
            );
        }
        col = col.push(ui::muted(
            "The phone's sync file isn't encrypted: whoever runs that server can read your Library and anything else Komikku puts in it. \
             Inkreel syncs with it when you open or leave this Profile, every 5 minutes while it's open, when you close Inkreel, and with Sync now.",
        ));
    }
    col.into()
}

/// "just now", "5 minutes ago", …
fn ago(at: i64) -> String {
    match (inkreel_core::now_millis() - at).max(0) / 60_000 {
        0 => "just now".to_string(),
        1 => "a minute ago".to_string(),
        m if m < 120 => format!("{m} minutes ago"),
        m if m < 2880 => format!("{} hours ago", m / 60),
        m => format!("{} days ago", m / 1440),
    }
}

/// The phone's last sync, from the `phone_last` setting: the phone's own (Inkreel is the
/// server) or Inkreel's with the server (my own server).
fn phone_status(last: &str, mode: PhoneMode) -> String {
    let mut it = last.splitn(3, '|');
    let (kind, at, rest) = (it.next().unwrap_or(""), it.next().and_then(|t| t.parse::<i64>().ok()), it.next().unwrap_or(""));
    let dav = mode == PhoneMode::Dav;
    let Some(at) = at else { return if dav { "Not synced with the server yet" } else { "The phone hasn't synced yet" }.into() };
    match kind {
        "ok" => {
            let mut n = rest.split('|');
            let (taken, sent) = (n.next().unwrap_or("0"), n.next().unwrap_or("0"));
            if dav {
                format!("Last synced with the server {}: {taken} changes taken, {sent} sent", ago(at))
            } else {
                format!("The phone last synced {}: {taken} changes taken", ago(at))
            }
        }
        "wait" => format!("Waiting for Go ({}): {rest}", ago(at)),
        _ if dav => format!("The last sync with the server failed {}: {rest}", ago(at)),
        _ => format!("The phone's last sync failed {}: {rest}", ago(at)),
    }
}

/// The line beside "Sync now", from the `sync_last` setting.
fn sync_status(last: &str) -> String {
    let mut it = last.splitn(3, '|');
    let (kind, at, rest) = (it.next().unwrap_or(""), it.next().and_then(|t| t.parse::<i64>().ok()), it.next().unwrap_or(""));
    let Some(at) = at else { return "Not synced yet".into() };
    let ago = ago(at);
    match kind {
        "ok" => {
            let (taken, sent) = rest.split_once('|').unwrap_or(("0", "0"));
            format!("Last sync {ago}: {taken} changes taken, {sent} sent")
        }
        _ => format!("Last sync failed {ago}: {rest}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "My own server": it's Inkreel that synced with the server, not the phone.
    #[test]
    fn phone_status_says_who_synced() {
        let now = inkreel_core::now_millis();
        assert_eq!(phone_status(&format!("ok|{now}|3|1"), PhoneMode::Serve), "The phone last synced just now: 3 changes taken");
        assert_eq!(phone_status(&format!("ok|{now}|3|1"), PhoneMode::Dav), "Last synced with the server just now: 3 changes taken, 1 sent");
        assert_eq!(phone_status(&format!("err|{now}|no route"), PhoneMode::Dav), "The last sync with the server failed just now: no route");
        assert_eq!(phone_status(&format!("wait|{now}|First sync"), PhoneMode::Dav), "Waiting for Go (just now): First sync");
        assert_eq!(phone_status("", PhoneMode::Dav), "Not synced with the server yet");
        assert_eq!(phone_status("", PhoneMode::Serve), "The phone hasn't synced yet");
    }
}
