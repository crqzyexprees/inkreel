//! Application state, routing between screens, and things shared by every screen
//! (the open Profile, the runner, cover cache, toasts).

use std::collections::HashMap;

use iced::{
    Alignment, Element, Length, Size, Subscription, Task, Theme, event, keyboard,
    time::Instant,
    widget::{button, column, container, image::Handle, row, space, stack},
    window,
};
use inkreel_core::{Category, DataDir, LibraryEntry, Profile, ProfileStore, Profiles};
use inkreel_runner::{RunnerConfig, Runtime, SourceInfo};

use crate::{
    covers::{self, CoverRequest},
    runner_handle::RunnerHandle,
    fx::{Fx, TAB_WIDTH},
    screens::{browse, extensions, home, library, local, manga, migrate, profiles, reader, settings, source_settings, stats},
    ui,
    update::{self, UpdateState},
};

/// Stop the runner after this long without use (ADR 0001).
pub const RUNNER_IDLE_STOP: std::time::Duration = std::time::Duration::from_secs(10 * 60);
/// Page cache cap (ADR 0001): recently read pages stay instant and readable offline.
pub const PAGE_CACHE_BYTES: u64 = 500 * 1024 * 1024;
/// An `update` slower than this is logged: heavy work belongs in a `Task` / `spawn_blocking`.
const SLOW_UPDATE: std::time::Duration = std::time::Duration::from_millis(100);
/// Browse / Search covers on disk (`covers/browse/`) are trimmed to this on Profile open,
/// least recently written first; Library covers are kept.
pub const BROWSE_COVER_BYTES: u64 = 150 * 1024 * 1024;
/// A cover that failed is tried again when it is next shown, after this long.
const COVER_RETRY: std::time::Duration = std::time::Duration::from_secs(60);

pub struct App {
    pub data: DataDir,
    pub profiles: Profiles,
    pub screen: Screen,
    pub session: Option<Session>,
    pub toast: Option<Toast>,
    pub window: Size,
    pub fullscreen: bool,
    /// Last mouse movement (shows the full-screen reader's controls).
    pub last_pointer: Instant,
    pub window_id: Option<window::Id>,
    pub modifiers: keyboard::Modifiers,
    pub autopilot: Option<crate::autopilot::Autopilot>,
    pub app_update: Option<crate::app_update::Available>,
    app_update_checked: bool,
    pub fx: Fx,
    /// The screen to go back to when the picker was opened from inside a Profile.
    pub profiles_return: Option<Box<Screen>>,
    /// Profile pictures, by Profile id.
    pub avatars: HashMap<i64, Handle>,
    /// Answering Komikku, while some Profile has "Inkreel is the server" on.
    pub phone_server: Option<crate::phone_server::PhoneServer>,
    /// Why it couldn't start, for Settings → Sync.
    pub phone_server_error: Option<String>,
}

pub struct Toast {
    pub text: String,
    pub error: bool,
    /// A button on the toast, e.g. "See why" on a Library Update with failures.
    pub action: Option<(String, Message)>,
}

pub struct Session {
    pub profile: Profile,
    pub store: ProfileStore,
    pub runner: RunnerHandle,
    pub runner_state: RunnerState,
    pub covers: HashMap<CoverKey, CoverState>,
    pub library: Vec<LibraryEntry>,
    /// Every manga in the Library: `library`, and the Sources of merged manga it leaves out.
    pub library_all: Vec<LibraryEntry>,
    /// Every manga whose Source is read from: `library_all`, plus the Sources of merged
    /// manga that aren't in the Library themselves. What needs an Extension.
    pub extension_users: Vec<LibraryEntry>,
    /// Sources of merged manga in the Library with "Check for new chapters" off.
    pub unchecked_sources: std::collections::HashSet<i64>,
    /// Manga that a merged manga stands for (its Sources; it may be out of the Library).
    pub merged_sources: std::collections::HashSet<i64>,
    /// What the Library search looks at, for each of `library`; made at the first search after a reload.
    pub library_text: std::cell::OnceCell<Vec<crate::library_search::SearchText>>,
    pub categories: Vec<Category>,
    pub sources: Vec<SourceInfo>,
    pub update: UpdateState,
    /// Extension Repos found in a restored Backup, waiting for the person to confirm each.
    pub pending_repos: Vec<tachibk::BackupExtensionRepo>,
    /// After a Restore: the Extensions its Library needs, to install with one click.
    pub install_offer: Option<crate::install_all::Offer>,
    pub installing: Option<crate::install_all::Installing>,
    pub extension_updates: usize,
    pub downloads: crate::downloads::Queue,
    /// Icon URLs by key, for Sources and Extensions seen so far.
    pub icon_urls: HashMap<u64, String>,
    /// Language shown in Browse and Extensions (a code like "en", or "" for all languages).
    pub source_lang: String,
    /// Whether 18+ Sources and Extensions are listed (Profile setting `show_nsfw`).
    pub show_nsfw: bool,
    /// The EPUB novel open in the novel reader, if any.
    pub novel: Option<crate::novel::Open>,
    /// The Library's filters (saved per Profile).
    pub library_filters: crate::screens::library::Filters,
    /// The Library and Browse as last left (category, sort, search, open Source, results),
    /// restored when their tab is opened again.
    pub library_view: Option<library::State>,
    pub browse_view: Option<browse::State>,
    /// Browse's Feed page: its rows and what they've loaded.
    pub feed: crate::screens::feed::State,
    /// Library manga failing to update (saved per Profile), by title.
    pub update_failures: Vec<inkreel_core::UpdateFailure>,
    /// Whether the runner has said which Sources are installed yet (until then, nothing can
    /// be said about manga whose Extension is missing).
    pub sources_loaded: bool,
    /// `store.writes()` when what's been done here was last noted for the phone's sync.
    pub noted_writes: u64,
    /// Cached `phone_client::is_on(&store)` for the 5-minute WebDAV poll subscription.
    pub phone_dav_on: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RunnerState {
    Stopped,
    Starting,
    Ready,
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CoverKey {
    Manga(i64),
    Runner(i64),
    Local(i64),
    /// A Source / Extension icon, by [`icon_key`] of its URL.
    Icon(u64),
}

/// Key for an icon URL (the URL itself is kept in [`Session::icon_urls`]).
/// Where a Browse or search result's cover is kept: by the manga's Source and address. Not by
/// the id the runner gave it, which the small engine hands out afresh each session (the cover
/// kept under it would show for whatever manga gets that id next).
pub fn browse_cover_file(covers_dir: &std::path::Path, source: i64, url: &str) -> std::path::PathBuf {
    crate::pages::cache_file(&covers_dir.join("browse"), &format!("cover|{source}|{url}"))
}

pub fn icon_key(url: &str) -> CoverKey {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    url.hash(&mut h);
    CoverKey::Icon(h.finish())
}

#[derive(Clone, Debug)]
pub enum CoverState {
    /// Asked for, with the ticket its answer must carry ([`ask_cover`]).
    Loading(u64),
    /// The cover and when it finished loading (for the fade-in).
    Ready(Handle, Instant),
    /// When it failed: it is asked for again once it comes back into view a while later.
    Failed(Instant),
}

pub enum Screen {
    Profiles(profiles::State),
    Home(home::State),
    Library(library::State),
    Manga(manga::State),
    Reader(reader::State),
    Browse(browse::State),
    Extensions(extensions::State),
    Stats(stats::State),
    Settings(settings::State),
    Local(local::State),
    Migrate(migrate::State),
    SourceSettings(source_settings::State),
    /// The novel reader inside this window (embedded mode), or why a novel couldn't open.
    Novel(crate::novel::State),
    Downloads(crate::screens::downloads::State),
    History(crate::screens::history::State),
    UpdateFailures(crate::screens::update_failures::State),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Home,
    Library,
    History,
    Local,
    Browse,
    Extensions,
    Stats,
    Settings,
    /// Not in the bar: reached from the download status.
    Downloads,
}

/// The Inkreel emblem for the top bar (one handle, so it's uploaded once).
static LOGO: std::sync::LazyLock<Handle> =
    std::sync::LazyLock::new(|| Handle::from_bytes(&include_bytes!("../../assets/icons/inkreel-64.png")[..]));

impl Tab {
    /// Tabs shown in the top bar, in order (Home is reached through the wordmark).
    pub const BAR: [Tab; 7] = [Tab::Library, Tab::History, Tab::Local, Tab::Browse, Tab::Extensions, Tab::Stats, Tab::Settings];

    pub fn index(self) -> Option<usize> {
        Self::BAR.iter().position(|t| *t == self)
    }

    fn label(self) -> &'static str {
        match self {
            Tab::Home => "Home",
            Tab::Library => "Library",
            Tab::History => "History",
            Tab::Local => "Local",
            Tab::Browse => "Browse",
            Tab::Extensions => "Extensions",
            Tab::Stats => "Stats",
            Tab::Settings => "Settings",
            Tab::Downloads => "Download queue",
        }
    }
}

#[derive(Clone, Debug)]
pub enum Message {
    /// A display frame while something animates (only redraws).
    Frame,
    Hover(CoverKey, bool),
    Home(home::Msg),
    Tick,
    Event(iced::Event, window::Id),
    CloseRequested(window::Id),
    /// The sync on opening a Profile finished: changes taken from other devices, or why not.
    /// The Profile it was for, then changes taken (`None`: no sync set up there).
    AutoSynced(i64, Result<Option<usize>, String>),
    /// Time to look at what phones uploaded.
    PhoneEvents,
    /// Every 5 minutes while a Profile with "My own server" is open, check the WebDAV server.
    PhonePoll,
    DismissToast,
    Nav(Tab),
    SwitchProfile,
    /// The app's theme, for the open Profile (Settings → Appearance).
    SetTheme(ui::ThemeKind),
    RunnerStarted(Result<Vec<SourceInfo>, String>),
    RunnerStopped,
    WantCover(CoverKey),
    CoverLoaded(CoverKey, u64, Result<Handle, String>),
    AcceptRepo(bool),
    InstallAll(crate::install_all::Msg),
    PhoneSettingsUsed(Box<settings::PhoneSettingsUsed>),
    RepoAdded(Result<(), String>),
    DeleteProfile(i64),
    AppUpdate(Result<Option<crate::app_update::Available>, String>),
    DismissAppUpdate,
    OpenUrl(String),
    Download(crate::downloads::Msg),
    Autopilot(crate::autopilot::Msg),
    Modifiers(keyboard::Modifiers),
    Profiles(profiles::Msg),
    Library(library::Msg),
    Manga(manga::Msg),
    Merge(crate::screens::merge::Msg),
    EditInfo(crate::screens::edit_info::Msg),
    Reader(reader::Msg),
    Browse(browse::Msg),
    Feed(crate::screens::feed::Msg),
    Similar(crate::similar::Msg),
    Extensions(extensions::Msg),
    Settings(settings::Msg),
    Local(local::Msg),
    Update(update::Msg),
    Migrate(migrate::Msg),
    SourceSettings(source_settings::Msg),
    Novel(crate::novel::Msg),
    History(crate::screens::history::Msg),
    Failures(crate::screens::update_failures::Msg),
    /// Search-all-sources results: (search generation, source, result).
    Found(u64, i64, Result<Vec<inkreel_runner::RunnerManga>, String>),
}

impl Message {
    /// The message's name, for logs.
    fn kind(&self) -> &'static str {
        match self {
            Message::Frame => "Frame",
            Message::Hover(..) => "Hover",
            Message::Home(_) => "Home",
            Message::Tick => "Tick",
            Message::Event(..) => "Event",
            Message::CloseRequested(_) => "CloseRequested",
            Message::AutoSynced(..) => "AutoSynced",
            Message::PhoneEvents => "PhoneEvents",
            Message::PhonePoll => "PhonePoll",
            Message::DismissToast => "DismissToast",
            Message::Nav(_) => "Nav",
            Message::SwitchProfile => "SwitchProfile",
            Message::SetTheme(_) => "SetTheme",
            Message::RunnerStarted(_) => "RunnerStarted",
            Message::RunnerStopped => "RunnerStopped",
            Message::WantCover(_) => "WantCover",
            Message::CoverLoaded(..) => "CoverLoaded",
            Message::AcceptRepo(_) => "AcceptRepo",
            Message::InstallAll(_) => "InstallAll",
            Message::PhoneSettingsUsed(_) => "PhoneSettingsUsed",
            Message::RepoAdded(_) => "RepoAdded",
            Message::DeleteProfile(_) => "DeleteProfile",
            Message::AppUpdate(_) => "AppUpdate",
            Message::DismissAppUpdate => "DismissAppUpdate",
            Message::OpenUrl(_) => "OpenUrl",
            Message::Download(_) => "Download",
            Message::Autopilot(_) => "Autopilot",
            Message::Modifiers(_) => "Modifiers",
            Message::Profiles(_) => "Profiles",
            Message::Library(_) => "Library",
            Message::Manga(_) => "Manga",
            Message::Merge(_) => "Merge",
            Message::EditInfo(_) => "EditInfo",
            Message::Reader(_) => "Reader",
            Message::Browse(_) => "Browse",
            Message::Feed(_) => "Feed",
            Message::Similar(_) => "Similar",
            Message::Extensions(_) => "Extensions",
            Message::Settings(_) => "Settings",
            Message::Local(_) => "Local",
            Message::Update(_) => "Update",
            Message::Migrate(_) => "Migrate",
            Message::Found(..) => "Found",
            Message::SourceSettings(_) => "SourceSettings",
            Message::Novel(_) => "Novel",
            Message::History(_) => "History",
            Message::Failures(_) => "Failures",
        }
    }
}

impl App {
    pub fn new() -> (Self, Task<Message>) {
        let data = DataDir::default_location();
        let profiles = Profiles::open(data.clone()).expect("could not open Inkreel's data folder");
        ui::set_theme(crate::appearance::picker_theme(&profiles));
        let screen = Screen::Profiles(profiles::State::new(&profiles));
        let app = Self {
            data,
            profiles,
            screen,
            session: None,
            toast: None,
            window: Size::new(1280.0, 820.0),
            fullscreen: false,
            last_pointer: Instant::now(),
            window_id: None,
            modifiers: keyboard::Modifiers::default(),
            autopilot: crate::autopilot::Autopilot::from_env(),
            app_update: None,
            app_update_checked: false,
            fx: Fx::default(),
            profiles_return: None,
            avatars: HashMap::new(),
            phone_server: None,
            phone_server_error: None,
        };
        let mut app = app;
        app.refresh_avatars();
        app.refresh_phone_server();
        (app, Task::none())
    }

    /// Starts, updates or stops the phone server: on while a Profile has "Inkreel is the
    /// server" on, with those Profiles' logins (hidden ones too: nothing it answers tells them
    /// apart).
    pub fn refresh_phone_server(&mut self) {
        use crate::phone_server::{Account, PHONE_PORT, PhoneServer};
        let accounts: Vec<Account> = self
            .profiles
            .list()
            .unwrap_or_default()
            .iter()
            .filter_map(|p| {
                let store = ProfileStore::open(&self.data, p.id).ok()?;
                if store.setting("phone_mode").ok().flatten().as_deref() != Some("serve") {
                    return None;
                }
                let (user, pass) = store.phone_login().ok()?;
                Some(Account { profile: p.id, user, pass })
            })
            .collect();
        if accounts.is_empty() {
            if let Some(server) = self.phone_server.take() {
                server.stop();
            }
            self.phone_server_error = None;
            return;
        }
        match &self.phone_server {
            Some(server) => server.set_accounts(accounts),
            None => match PhoneServer::start(self.data.clone(), accounts) {
                Ok(server) => {
                    self.phone_server = Some(server);
                    self.phone_server_error = None;
                }
                Err(e) => {
                    tracing::warn!("phone server: {e}");
                    self.phone_server_error = Some(if e.kind() == std::io::ErrorKind::AddrInUse {
                        format!("Another program is using port {PHONE_PORT}")
                    } else {
                        format!("Inkreel couldn't answer phones: {e}")
                    });
                }
            },
        }
    }

    /// What phones uploaded since the last look. Shown only in the Profile it was for: never
    /// a hidden Profile's in another one or on the picker.
    fn phone_events(&mut self) -> Task<Message> {
        let events = self.phone_server.as_ref().map(|s| s.take_events()).unwrap_or_default();
        let mut tasks = Vec::new();
        for ev in events {
            let Some(s) = self.session.as_mut().filter(|s| s.profile.id == ev.profile) else { continue };
            if let Screen::Settings(state) = &mut self.screen {
                state.phone_last = s.store.setting("phone_last").ok().flatten().unwrap_or_default();
            }
            let Ok((taken, _)) = ev.outcome else { continue };
            if taken == 0 {
                continue;
            }
            self.toast(format!("Phone synced: {taken} changes taken"));
            tasks.push(self.sync_took_changes());
        }
        Task::batch(tasks)
    }

    /// Reload every Profile's picture from disk.
    pub fn refresh_avatars(&mut self) {
        self.avatars = self
            .profiles
            .list()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|p| Some((p.id, Handle::from_path(self.profiles.avatar(p.id)?))))
            .collect();
    }

    /// A Profile's picture, or its coloured initial.
    pub fn avatar<'a>(&self, p: &Profile, size: f32) -> Element<'a, Message> {
        match self.avatars.get(&p.id) {
            Some(h) => container(iced::widget::image(h.clone()).width(size).height(size).border_radius(size / 4.0)).into(),
            None => ui::avatar(&p.name, p.color, size),
        }
    }

    pub fn title(&self) -> String {
        match &self.session {
            Some(s) => format!("Inkreel — {}", s.profile.name),
            None => "Inkreel".into(),
        }
    }

    pub fn theme(&self) -> Theme {
        ui::theme()
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            event::listen_with(|e, _status, id| match &e {
                iced::Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => Some(Message::Modifiers(*m)),
                iced::Event::Keyboard(keyboard::Event::KeyPressed { .. } | keyboard::Event::KeyReleased { .. })
                | iced::Event::Window(window::Event::Unfocused)
                | iced::Event::Mouse(iced::mouse::Event::CursorMoved { .. })
                | iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Back))
                | iced::Event::Window(window::Event::Resized(_))
                | iced::Event::Window(window::Event::Opened { .. }) => Some(Message::Event(e, id)),
                _ => None,
            }),
            window::close_requests().map(Message::CloseRequested),
        ];
        if let Some(s) = &self.session {
            subs.push(iced::time::every(std::time::Duration::from_secs(30)).map(|_| Message::Tick));
            if s.phone_dav_on {
                subs.push(iced::time::every(std::time::Duration::from_secs(300)).map(|_| Message::PhonePoll));
            }
        }
        if self.phone_server.is_some() {
            subs.push(iced::time::every(std::time::Duration::from_secs(1)).map(|_| Message::PhoneEvents));
        }
        // Full-screen reader: redraw so its controls hide again once the mouse rests.
        if self.fullscreen && matches!(self.screen, Screen::Reader(_)) && self.controls_shown() {
            subs.push(iced::time::every(std::time::Duration::from_millis(400)).map(|_| Message::Frame));
        }
        if let Some(ap) = &self.autopilot {
            subs.push(
                iced::time::every(std::time::Duration::from_millis(300))
                    .map(|_| Message::Autopilot(crate::autopilot::Msg::Step)),
            );
            if ap.wants_frames() {
                subs.push(window::frames().map(|at| Message::Autopilot(crate::autopilot::Msg::Drawn(at))));
            }
        }
        if let Some(t) = &self.toast {
            // A toast with a button stays longer, so there's time to press it.
            let secs = if t.action.is_some() { 12 } else { 5 };
            subs.push(iced::time::every(std::time::Duration::from_secs(secs)).map(|_| Message::DismissToast));
        }
        if self.animating(Instant::now()) {
            subs.push(window::frames().map(|_| Message::Frame));
        }
        Subscription::batch(subs)
    }

    pub fn toast(&mut self, text: impl Into<String>) {
        self.toast = Some(Toast { text: text.into(), error: false, action: None });
        self.fx.show_toast(Instant::now());
    }

    pub fn error(&mut self, text: impl Into<String>) {
        self.toast = Some(Toast { text: text.into(), error: true, action: None });
        self.fx.show_toast(Instant::now());
    }

    /// An error toast with a button that does `action`.
    pub fn error_with(&mut self, text: impl Into<String>, label: impl Into<String>, action: Message) {
        self.toast = Some(Toast { text: text.into(), error: true, action: Some((label.into(), action)) });
        self.fx.show_toast(Instant::now());
    }

    /// Anything moving on screen right now (drives the frame subscription).
    pub fn animating(&self, now: Instant) -> bool {
        self.fx.animating(now)
            || matches!(&self.screen, Screen::Reader(r) if r.gliding())
            || self.session.as_ref().is_some_and(|s| {
                s.covers.values().any(|c| matches!(c, CoverState::Ready(_, t) if now.saturating_duration_since(*t) < crate::fx::COVER_FADE))
            })
    }

    /// Identity of the current screen, so a change of screen can be animated.
    fn screen_id(&self) -> (u8, i64) {
        match &self.screen {
            Screen::Profiles(_) => (0, 0),
            Screen::Home(_) => (1, 0),
            Screen::Library(_) => (2, 0),
            Screen::Manga(m) => (3, m.entry.id),
            Screen::Reader(_) => (4, 0),
            Screen::Browse(_) => (5, 0),
            Screen::Extensions(_) => (6, 0),
            Screen::Stats(_) => (7, 0),
            Screen::Settings(_) => (8, 0),
            Screen::Local(st) => (9, st.series.is_some() as i64),
            Screen::Migrate(m) => (10, m.from.id),
            Screen::SourceSettings(st) => (11, st.source),
            Screen::Novel(_) => (12, 0),
            Screen::Downloads(_) => (13, 0),
            Screen::History(_) => (14, 0),
            Screen::UpdateFailures(_) => (15, 0),
        }
    }

    /// Open a Profile: load its Library, start the runner in the background, run a Library Update.
    pub fn open_profile(&mut self, profile: Profile) -> Task<Message> {
        let profile_id = profile.id;
        let store = match self.profiles.open_store(profile.id) {
            Ok(s) => s,
            Err(e) => {
                self.error(e.to_string());
                return Task::none();
            }
        };
        let cfg = match Runtime::locate(self.data.path()) {
            Ok(rt) => RunnerConfig::new(rt, store.runner_dir()),
            Err(e) => {
                self.error(e.to_string());
                return Task::none();
            }
        };
        let theme = crate::appearance::profile_theme(&store);
        ui::set_theme(theme);
        crate::appearance::remember_for_picker(&self.profiles, &profile, theme);
        let pages = store.covers_dir().parent().map(|p| p.join("pages"));
        let browse_covers = store.covers_dir().join("browse");
        std::thread::spawn(move || {
            if let Some(dir) = pages {
                crate::pages::trim_cache(&dir, PAGE_CACHE_BYTES);
            }
            crate::pages::trim_cache(&browse_covers, BROWSE_COVER_BYTES);
        });
        let session = new_session(profile, store, cfg);
        let check_updates = !self.app_update_checked
            && session.store.setting(crate::app_update::CHECK_KEY).ok().flatten().as_deref() != Some("0");
        let home = home::State::load(&session.store, &session.library);
        self.session = Some(session);
        self.screen = Screen::Home(home);
        let update = if check_updates {
            self.app_update_checked = true;
            Task::perform(crate::app_update::check(), Message::AppUpdate)
        } else {
            Task::none()
        };
        // The Download queue left when this Profile was last open carries on (unless paused).
        // Sync on opening, off the UI thread; whatever happens, the Profile is already open.
        let (data, id) = (self.data.clone(), profile_id);
        let sync = Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let store = inkreel_core::ProfileStore::open(&data, id).map_err(|e| e.to_string())?;
                    sync_auto_all(&store)
                })
                .await
                .map_err(|e| e.to_string())?
            },
            move |r| Message::AutoSynced(id, r),
        );
        Task::batch([self.start_runner(), update, self.resume_saved_downloads(), sync])
    }

    pub fn start_runner(&mut self) -> Task<Message> {
        let Some(s) = &mut self.session else { return Task::none() };
        s.runner_state = RunnerState::Starting;
        let runner = s.runner.clone();
        Task::perform(
            async move {
                let client = runner.client().await?;
                client.sources().await.map_err(|e| e.to_string())
            },
            Message::RunnerStarted,
        )
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        if let Some(ap) = &mut self.autopilot {
            if matches!(message, Message::Frame) {
                ap.animated();
            } else if crate::autopilot::changes_view(&message) {
                ap.changed();
            }
        }
        // Everything here runs on the UI thread: nothing may block it (the window can't redraw).
        let started = std::time::Instant::now();
        let kind = message.kind();
        let task = self.update_inner(message);
        let took = started.elapsed();
        if took > SLOW_UPDATE {
            tracing::warn!("slow update: {kind} took {} ms on the UI thread", took.as_millis());
        }
        let (screen, tab) = (self.screen_id(), self.current_tab());
        self.fx.observe(screen, tab, Instant::now());
        task
    }

    fn update_inner(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Frame => match &mut self.screen {
                Screen::Reader(r) if r.gliding() => r.glide_frame(self.window),
                _ => Task::none(),
            },
            Message::Hover(key, on) => {
                self.fx.hover(key, on, Instant::now());
                Task::none()
            }
            Message::Home(msg) => self.update_home(msg),
            Message::Tick => self.tick(),
            Message::Event(event, id) => self.on_event(event, id),
            Message::CloseRequested(id) => {
                // Close at once: the window used to stay up (showing "No profile open") while
                // the runner shut down, which looked like the first click hadn't worked.
                if let Some(s) = &self.session {
                    if let Screen::Reader(r) = &mut self.screen {
                        r.save_progress(&s.store);
                    }
                    s.runner.stop_on_exit();
                    // Sync on closing: wait a few seconds at most, then close whatever happened.
                    let done = sync_in_background(self.data.clone(), s.profile.id);
                    let _ = done.recv_timeout(std::time::Duration::from_secs(4));
                }
                window::close(id)
            }
            Message::DismissToast => {
                self.toast = None;
                Task::none()
            }
            Message::Nav(tab) => self.leave_for(tab),
            // Only into the Profile it was for: a hidden Profile's sync that ends after it was
            // left must not show on the picker or in another Profile.
            Message::AutoSynced(profile, _) if self.session.as_ref().is_none_or(|s| s.profile.id != profile) => {
                Task::none()
            }
            Message::PhoneEvents => self.phone_events(),
            Message::PhonePoll => {
                let Some(s) = &self.session else { return Task::none() };
                if !s.phone_dav_on {
                    return Task::none();
                }
                let (data, id) = (self.data.clone(), s.profile.id);
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let store = inkreel_core::ProfileStore::open(&data, id).map_err(|e| e.to_string())?;
                            note_for_phone(&store);
                            match crate::phone_client::sync_auto(&store) {
                                Some(Ok(crate::phone_client::PhoneSyncOutcome::Done(t, _))) => Ok(Some(t)),
                                Some(Ok(crate::phone_client::PhoneSyncOutcome::NeedsGo(_))) => Ok(Some(0)),
                                Some(Err(e)) => Err(format!("phone: {e}")),
                                None => Ok(None),
                            }
                        })
                        .await
                        .map_err(|e| e.to_string())?
                    },
                    move |r| Message::AutoSynced(id, r),
                )
            }
            Message::AutoSynced(_, r) => {
                if let (Screen::Settings(state), Some(s)) = (&mut self.screen, &self.session) {
                    state.sync_last = s.store.setting("sync_last").ok().flatten().unwrap_or_default();
                    state.phone_last = s.store.setting("phone_last").ok().flatten().unwrap_or_default();
                }
                match r {
                    Ok(Some(taken)) if taken > 0 => {
                        self.toast(format!("Synced: {taken} changes from your other devices"));
                        return self.sync_took_changes();
                    }
                    Ok(_) => {}
                    // Settings → Sync shows why; nothing here gets in the way of reading.
                    Err(e) => tracing::warn!("sync on opening the Profile failed: {e}"),
                }
                Task::none()
            }
            Message::SwitchProfile => {
                if let (Screen::Reader(r), Some(s)) = (&mut self.screen, &self.session) {
                    r.save_progress(&s.store);
                }
                if let Some(s) = &self.session {
                    let _ = sync_in_background(self.data.clone(), s.profile.id);
                }
                if self.fullscreen {
                    let _ = self.set_fullscreen(false);
                }
                let picker = Screen::Profiles(profiles::State::new(&self.profiles));
                // A hidden Profile locks when you leave it: no "Back" for the next person to press.
                if let Some(s) = self.session.take_if(|s| s.profile.hidden) {
                    self.screen = picker;
                    // Nothing of it stays on screen, such as a "Synced" message that just came in.
                    self.toast = None;
                    // Its theme goes with it: the picker shows the last visible Profile's.
                    ui::set_theme(crate::appearance::picker_theme(&self.profiles));
                    self.profiles_return = None;
                    let runner = s.runner.clone();
                    return Task::perform(async move { runner.stop().await }, |_| Message::RunnerStopped);
                }
                // Keep this Profile open underneath, so "Back" returns to exactly where it was.
                self.profiles_return = Some(Box::new(std::mem::replace(&mut self.screen, picker)));
                self.refresh_avatars();
                Task::none()
            }
            Message::SetTheme(kind) => {
                ui::set_theme(kind);
                let Some(s) = &self.session else { return Task::none() };
                crate::appearance::remember_for_picker(&self.profiles, &s.profile, kind);
                if let Err(e) = crate::appearance::save_profile_theme(&s.store, kind) {
                    self.error(e.to_string());
                }
                Task::none()
            }
            Message::RunnerStarted(result) => {
                let Some(s) = &mut self.session else { return Task::none() };
                match result {
                    Ok(sources) => {
                        s.runner_state = RunnerState::Ready;
                        s.sources_loaded = true;
                        for src in &sources {
                            let _ = s.store.set_source_name(src.id, &src.display_name);
                        }
                        s.set_sources(sources);
                        let mut tasks = vec![self.sync_repos_to_runner(), self.check_install_offer()];
                        // A Feed page opened before the Sources were known loads now.
                        if matches!(&self.screen, Screen::Browse(b) if b.show_feed) {
                            tasks.push(Task::done(Message::Feed(crate::screens::feed::Msg::Open)));
                        }
                        // A Library Update runs every time the app opens (in the background).
                        if !self.session.as_ref().is_some_and(|s| s.update.ran_this_launch) {
                            tasks.push(self.start_library_update());
                        }
                        Task::batch(tasks)
                    }
                    Err(e) => {
                        s.runner_state = RunnerState::Failed(e.clone());
                        self.error(format!("Sources aren't available: {e}"));
                        Task::none()
                    }
                }
            }
            Message::RunnerStopped => {
                if let Some(s) = &mut self.session {
                    s.runner_state = RunnerState::Stopped;
                }
                Task::none()
            }
            Message::WantCover(key) => self.want_cover(key),
            Message::CoverLoaded(key, ticket, result) => {
                if let Some(s) = &mut self.session {
                    cover_answer(&mut s.covers, key, ticket, result);
                }
                Task::none()
            }
            Message::AcceptRepo(accept) => {
                let Some(s) = &mut self.session else { return Task::none() };
                if s.pending_repos.is_empty() {
                    return Task::none();
                }
                let repo = s.pending_repos.remove(0);
                if !accept {
                    return self.check_install_offer();
                }
                if let Err(e) = s.store.add_extension_repo(&repo) {
                    self.error(format!("Couldn't add the Repo: {e}"));
                    return self.check_install_offer();
                }
                let runner = s.runner.clone();
                let url = repo.index_url.clone().unwrap_or_default();
                Task::perform(
                    async move {
                        let c = runner.client().await?;
                        c.add_repo(&url).await.map_err(|e| e.to_string())
                    },
                    Message::RepoAdded,
                )
            }
            Message::RepoAdded(result) => {
                match result {
                    Ok(()) => self.toast("Extension Repo added"),
                    Err(e) => self.error(format!("Couldn't add the Repo: {e}")),
                }
                self.check_install_offer()
            }
            Message::Autopilot(msg) => self.update_autopilot(msg),
            Message::Download(msg) => self.update_downloads(msg),
            Message::AppUpdate(r) => {
                if let Ok(found) = r {
                    self.app_update = found;
                }
                Task::none()
            }
            Message::OpenUrl(url) => {
                let _ = open::that_detached(url);
                Task::none()
            }
            Message::DismissAppUpdate => {
                self.app_update = None;
                Task::none()
            }
            Message::DeleteProfile(id) => {
                match self.profiles.delete(id) {
                    Ok(()) => {
                        self.refresh_avatars();
                        self.refresh_phone_server();
                        self.toast("Profile deleted")
                    }
                    Err(e) => self.error(format!("Couldn't delete the Profile: {e}")),
                }
                self.screen = Screen::Profiles(profiles::State::new(&self.profiles));
                Task::none()
            }
            Message::Modifiers(m) => {
                self.modifiers = m;
                Task::none()
            }
            Message::Profiles(msg) => self.update_profiles(msg),
            Message::Library(msg) => self.update_library(msg),
            Message::Manga(msg) => self.update_manga(msg),
            Message::Merge(msg) => self.update_merge(msg),
            Message::EditInfo(msg) => self.update_edit_info(msg),
            Message::Reader(msg) => self.update_reader(msg),
            Message::Browse(msg) => self.update_browse(msg),
            Message::Feed(msg) => self.update_feed(msg),
            Message::Similar(msg) => self.update_similar(msg),
            Message::Migrate(msg) => self.update_migrate(msg),
            Message::SourceSettings(msg) => self.update_source_settings(msg),
            Message::Found(generation, source, result) => {
                self.found(generation, source, result);
                Task::none()
            }
            Message::Extensions(msg) => self.update_extensions(msg),
            Message::InstallAll(msg) => self.update_install_all(msg),
            Message::PhoneSettingsUsed(done) => self.phone_settings_used(*done),
            Message::Settings(msg) => self.update_settings(msg),
            Message::Local(msg) => self.update_local(msg),
            Message::Update(msg) => self.update_library_update(msg),
            Message::Novel(msg) => self.update_novel(msg),
            Message::History(msg) => self.update_history(msg),
            Message::Failures(msg) => self.update_failures(msg),
        }
    }

    fn tick(&mut self) -> Task<Message> {
        let Some(s) = &mut self.session else { return Task::none() };
        let mut tasks = Vec::new();
        let reading = matches!(self.screen, Screen::Reader(_));
        if !reading && !s.downloads.is_busy() && s.runner_state == RunnerState::Ready && s.runner.idle_for() > RUNNER_IDLE_STOP {
            tracing::info!("stopping idle extension runner");
            s.runner_state = RunnerState::Stopped;
            let runner = s.runner.clone();
            tasks.push(Task::perform(async move { runner.stop().await }, |_| Message::RunnerStopped));
        }
        // With the phone's sync on, what's been done here is noted every half minute (after a
        // write), off the UI thread, so it gets about the time it was done; see [`note_for_phone`].
        let writes = s.store.writes();
        if writes != s.noted_writes && crate::screens::settings::PhoneMode::of(&s.store) != crate::screens::settings::PhoneMode::Off {
            s.noted_writes = writes;
            let (data, id) = (self.data.clone(), s.profile.id);
            std::thread::spawn(move || {
                if let Ok(store) = ProfileStore::open(&data, id) {
                    note_for_phone(&store);
                }
            });
        }
        if s.update.timer_due(&s.store) {
            tasks.push(self.start_library_update());
        }
        Task::batch(tasks)
    }

    fn on_event(&mut self, event: iced::Event, id: window::Id) -> Task<Message> {
        self.window_id = Some(id);
        match event {
            iced::Event::Window(window::Event::Resized(size)) => {
                let changed = self.window != size;
                self.window = size;
                match &mut self.screen {
                    Screen::Reader(r) if changed => r.resized(size),
                    Screen::Novel(_) if changed => self.send_bounds(size),
                    _ => Task::none(),
                }
            }
            iced::Event::Window(window::Event::Opened { size, .. }) => {
                self.window = size;
                Task::none()
            }
            iced::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                if let Screen::Reader(_) = self.screen {
                    return self.update_reader(reader::Msg::Key(key, modifiers));
                }
                if let Screen::Novel(_) = self.screen {
                    return self.novel_key(&key);
                }
                // The way in to hidden Profiles: deliberately not shown anywhere.
                if let Screen::Profiles(_) = self.screen {
                    if modifiers.command() && modifiers.shift() && key.as_ref() == keyboard::Key::Character("n") {
                        return self.update_profiles(profiles::Msg::ShowUnlock);
                    }
                }
                if modifiers.alt() && key.as_ref() == keyboard::Key::Named(keyboard::key::Named::ArrowLeft) {
                    return self.go_back();
                }
                if modifiers.command() && key.as_ref() == keyboard::Key::Character("f") {
                    return self.focus_search();
                }
                Task::none()
            }
            // The mouse's Back button.
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Back)) => self.go_back(),
            iced::Event::Keyboard(keyboard::Event::KeyReleased { key, .. }) => {
                if let Screen::Reader(_) = self.screen {
                    return self.update_reader(reader::Msg::KeyUp(key));
                }
                Task::none()
            }
            iced::Event::Mouse(iced::mouse::Event::CursorMoved { .. }) => {
                self.last_pointer = Instant::now();
                Task::none()
            }
            iced::Event::Window(window::Event::Unfocused) => {
                if let Screen::Reader(_) = self.screen {
                    return self.update_reader(reader::Msg::Unfocused);
                }
                Task::none()
            }
            _ => Task::none(),
        }
    }

    /// Alt+Left / the mouse's Back button: what the screen's "← Back" button does.
    fn go_back(&mut self) -> Task<Message> {
        match &self.screen {
            Screen::Manga(_) => self.update_manga(manga::Msg::Back),
            Screen::SourceSettings(_) => self.update_source_settings(source_settings::Msg::Back),
            Screen::Migrate(_) => self.update_migrate(migrate::Msg::Back),
            Screen::Downloads(_) => self.update_downloads(crate::downloads::Msg::Back),
            Screen::Reader(_) => self.update_reader(reader::Msg::Back),
            Screen::UpdateFailures(_) => self.update_failures(crate::screens::update_failures::Msg::Back),
            Screen::Browse(b) if b.global_back.is_some() => self.update_browse(browse::Msg::CloseGlobal),
            _ => Task::none(),
        }
    }

    /// Ctrl+F: put the cursor in the screen's search box, with its text selected.
    fn focus_search(&self) -> Task<Message> {
        let id = match &self.screen {
            Screen::Library(_) => library::SEARCH_ID,
            Screen::Browse(b) if b.source.is_some() => browse::SOURCE_SEARCH_ID,
            Screen::Browse(_) => browse::GLOBAL_SEARCH_ID,
            _ => return Task::none(),
        };
        Task::batch([iced::widget::operation::focus(id), iced::widget::operation::select_all(id)])
    }

    /// In the full-screen reader, controls show while the mouse is moving (like a video player).
    pub fn controls_shown(&self) -> bool {
        self.last_pointer.elapsed() < std::time::Duration::from_millis(2500)
    }

    pub fn set_fullscreen(&mut self, on: bool) -> Task<Message> {
        self.last_pointer = Instant::now();
        if let Screen::Reader(r) = &mut self.screen {
            r.hold_place();
        }
        self.fullscreen = on;
        let Some(id) = self.window_id else { return Task::none() };
        window::set_mode(id, if on { window::Mode::Fullscreen } else { window::Mode::Windowed })
    }

    /// A tab was clicked: go there, unless unsaved edits (Edit info) have to be asked about first.
    pub fn leave_for(&mut self, tab: Tab) -> Task<Message> {
        if self.ask_about_edits(tab) { Task::none() } else { self.navigate(tab) }
    }

    pub fn navigate(&mut self, tab: Tab) -> Task<Message> {
        if let (Screen::Reader(r), Some(s)) = (&mut self.screen, &self.session) {
            r.save_progress(&s.store);
        }
        if let Screen::Novel(_) = self.screen {
            let _ = self.update_novel(crate::novel::Msg::Back);
        }
        let fullscreen = if self.fullscreen { self.set_fullscreen(false) } else { Task::none() };
        let left = std::mem::replace(&mut self.screen, Screen::Library(Default::default()));
        let Some(s) = &mut self.session else {
            self.screen = left;
            return fullscreen;
        };
        s.keep_tab_states(left);
        if tab != Tab::Browse {
            s.forget_runner_covers();
        }
        let task = match tab {
            Tab::Home => {
                s.reload_library();
                self.screen = Screen::Home(home::State::load(&s.store, &s.library));
                Task::none()
            }
            Tab::Library => {
                s.reload_library();
                self.screen = Screen::Library(s.take_library_view());
                Task::none()
            }
            Tab::Browse => {
                let mut st = s.browse_view.take().unwrap_or_default();
                // A list that was still loading when it was left (inside a manga page, where its
                // results couldn't be kept) is asked for again.
                let reload = st.loading && st.results.is_empty() && st.source.is_some();
                st.loading = false;
                st.reload_saved(s);
                st.close_saved_prompts();
                // The Feed page picks up Feeds that arrived meanwhile (a Restore, a Sync).
                let feed = st.show_feed && st.source.is_none();
                self.screen = Screen::Browse(st);
                if reload {
                    Task::done(Message::Browse(browse::Msg::Reload))
                } else if feed {
                    Task::done(Message::Feed(crate::screens::feed::Msg::Open))
                } else {
                    Task::none()
                }
            }
            Tab::Local => {
                let mut st = local::State::default();
                st.reload(&s.store);
                self.screen = Screen::Local(st);
                // Watched folders: look for new, moved and missing files every time it's opened.
                self.update_local(local::Msg::Rescan)
            }
            Tab::Extensions => {
                self.screen = Screen::Extensions(extensions::State::default());
                self.update_extensions(extensions::Msg::Refresh)
            }
            Tab::Stats => {
                self.screen = Screen::Stats(stats::State::load(&s.store));
                Task::none()
            }
            Tab::Settings => {
                self.screen = Screen::Settings(settings::State::load(&s.store));
                Task::none()
            }
            Tab::Downloads => {
                self.screen = Screen::Downloads(Default::default());
                Task::none()
            }
            Tab::History => {
                self.screen = Screen::History(crate::screens::history::State::load(&s.store));
                Task::none()
            }
        };
        Task::batch([fullscreen, task])
    }

    pub fn current_tab(&self) -> Option<Tab> {
        Some(match &self.screen {
            Screen::Home(_) => Tab::Home,
            Screen::Reader(r) if r.local.is_some() => Tab::Local,
            Screen::Library(_) | Screen::Manga(_) | Screen::Reader(_) | Screen::Migrate(_) | Screen::UpdateFailures(_) => {
                Tab::Library
            }
            Screen::Local(_) => Tab::Local,
            Screen::Browse(_) => Tab::Browse,
            Screen::Extensions(_) => Tab::Extensions,
            Screen::Stats(_) => Tab::Stats,
            Screen::Settings(_) => Tab::Settings,
            Screen::Downloads(_) => Tab::Downloads,
            Screen::History(_) => Tab::History,
            Screen::SourceSettings(st) => st.from,
            // The embedded novel reader has the whole window.
            Screen::Novel(n) if n.error.is_some() => Tab::Local,
            Screen::Profiles(_) | Screen::Novel(_) => return None,
        })
    }

    fn want_cover(&mut self, key: CoverKey) -> Task<Message> {
        let Some(s) = &mut self.session else { return Task::none() };
        match s.covers.get(&key) {
            Some(CoverState::Failed(at)) if at.elapsed() >= COVER_RETRY => {}
            Some(_) => return Task::none(),
            None => {}
        }
        if let CoverKey::Local(id) = key {
            let Ok(Some(item)) = s.store.local_item(id) else { return Task::none() };
            let cache = s.store.covers_dir().join("local").join(format!("{}.jpg", item.fingerprint));
            let ticket = ask_cover(&mut s.covers, key);
            return Task::perform(covers::load_local(cache, item), move |r| Message::CoverLoaded(key, ticket, r));
        }
        if let CoverKey::Icon(h) = key {
            let Some(url) = s.icon_urls.get(&h).cloned() else { return Task::none() };
            let cache = s.store.covers_dir().join("icons").join(format!("{h:016x}"));
            let ticket = ask_cover(&mut s.covers, key);
            let runner = s.runner.clone();
            return Task::perform(covers::load_icon(cache, url, runner), move |r| Message::CoverLoaded(key, ticket, r));
        }
        let req = match key {
            CoverKey::Local(_) | CoverKey::Icon(_) => unreachable!(),
            CoverKey::Manga(id) => {
                let Ok(Some(m)) = s.store.manga(id) else { return Task::none() };
                // A merged manga's cover is its Info Source's, fetched from that Source.
                let from = (m.source == inkreel_core::MERGED_SOURCE)
                    .then(|| {
                        let sources = s.store.merge_sources(id).unwrap_or_default();
                        let info = sources.iter().find(|x| x.info && x.manga_id.is_some()).or(sources.iter().find(|x| x.manga_id.is_some()))?;
                        s.store.manga(info.manga_id?).ok().flatten()
                    })
                    .flatten();
                let (source, url, source_title) = match from {
                    Some(f) => (f.source, f.url, f.source_title),
                    None => (m.source, m.url, m.source_title),
                };
                CoverRequest {
                    cache_file: s.store.covers_dir().join(format!("{id}.jpg")),
                    thumbnail_url: m.thumbnail_url,
                    source,
                    url,
                    title: source_title,
                    runner_id: None,
                    custom: m.custom_cover.map(|c| {
                        let kept = s.store.custom_cover_path(id, &c);
                        (kept, if let inkreel_core::CustomCover::Url(u) = c { Some(u) } else { None })
                    }),
                }
            }
            CoverKey::Runner(rid) => {
                // A Browse listing, or a search-all (Browse or Migrate).
                let found = match &self.screen {
                    Screen::Browse(b) => b
                        .results
                        .iter()
                        .find(|m| m.id == rid)
                        .or_else(|| b.global.as_ref()?.manga(rid))
                        .or_else(|| s.feed.manga(rid)),
                    Screen::Migrate(m) => m.search.manga(rid),
                    // "Similar titles" on a manga's page.
                    Screen::Manga(m) => m.similar.manga(rid),
                    _ => None,
                };
                let Some(m) = found else { return Task::none() };
                CoverRequest {
                    cache_file: browse_cover_file(&s.store.covers_dir(), m.source_id, &m.url),
                    thumbnail_url: m.thumbnail_url.clone(),
                    source: m.source_id,
                    url: m.url.clone(),
                    title: m.title.clone(),
                    runner_id: Some(rid),
                    custom: None,
                }
            }
        };
        let ticket = ask_cover(&mut s.covers, key);
        let runner = s.runner.clone();
        Task::perform(covers::load(req, runner), move |r| Message::CoverLoaded(key, ticket, r))
    }

    /// Make sure the runner knows every Extension Repo this Profile has.
    fn sync_repos_to_runner(&mut self) -> Task<Message> {
        let Some(s) = &self.session else { return Task::none() };
        let repos: Vec<String> = s.store.extension_repos().unwrap_or_default().into_iter().map(|r| r.0).collect();
        if repos.is_empty() {
            return Task::none();
        }
        let runner = s.runner.clone();
        Task::perform(
            async move {
                let c = runner.client().await?;
                for r in repos {
                    c.add_repo(&r).await.map_err(|e| e.to_string())?;
                }
                let exts = c.refresh_extensions().await.map_err(|e| e.to_string())?;
                Ok(exts.iter().filter(|e| e.is_installed && e.has_update).count())
            },
            |r: Result<usize, String>| Message::Extensions(extensions::Msg::UpdatesCounted(r)),
        )
    }

    pub fn view(&self) -> Element<'_, Message> {
        let body: Element<'_, Message> = match (&self.screen, &self.session) {
            (Screen::Profiles(state), _) => profiles::view(state, self),
            (_, None) => ui::text("No Profile open").into(),
            (Screen::Home(state), Some(s)) => home::view(state, s, &self.fx),
            (Screen::Library(state), Some(s)) => library::view(state, s, &self.fx),
            (Screen::Manga(state), Some(s)) => manga::view(state, s),
            (Screen::Reader(state), Some(s)) => {
                let chrome = reader::Chrome { fullscreen: self.fullscreen, controls: !self.fullscreen || self.controls_shown() };
                return self.with_toast(reader::view(state, s, self.window, chrome));
            }
            (Screen::Browse(state), Some(s)) => browse::view(state, s),
            (Screen::Extensions(state), Some(s)) => extensions::view(state, s),
            (Screen::Stats(state), Some(s)) => stats::view(state, s),
            (Screen::Settings(state), Some(s)) => settings::view(state, s, self),
            (Screen::Local(state), Some(s)) => local::view(state, s),
            (Screen::Migrate(state), Some(s)) => migrate::view(state, s),
            (Screen::SourceSettings(state), Some(s)) => source_settings::view(state, s),
            (Screen::Novel(state), Some(_)) => crate::novel::view(state),
            (Screen::Downloads(state), Some(s)) => crate::screens::downloads::view(state, s),
            (Screen::History(state), Some(s)) => crate::screens::history::view(state, s, &self.fx),
            (Screen::UpdateFailures(state), Some(s)) => crate::screens::update_failures::view(state, s),
        };
        // New screens fade up into place.
        let p = self.fx.screen_progress(Instant::now());
        // Same tree shape whether fading or not, so widget state (scroll positions) survives
        // the end of the fade.
        let veil = container(space()).width(Length::Fill).height(Length::Fill).style(move |_: &Theme| container::Style {
            background: (p < 1.0).then(|| ui::look().bg.scale_alpha(1.0 - p).into()),
            ..Default::default()
        });
        let body: Element<'_, Message> =
            stack![container(body).padding(iced::Padding { top: (1.0 - p) * 14.0, ..Default::default() }), veil].into();
        let content: Element<'_, Message> = match (&self.session, self.current_tab()) {
            (Some(s), Some(tab)) => column![self.nav_bar(s, tab), self.app_update_banner(), repo_prompt(s), crate::install_all::bar(s), body].into(),
            _ => body,
        };
        self.with_toast(content)
    }

    fn with_toast<'a>(&'a self, content: Element<'a, Message>) -> Element<'a, Message> {
        // Always the same layout (a stack), toast or not: swapping the tree shape would reset
        // widget state underneath, like the reader's scroll position.
        let Some(t) = &self.toast else { return stack![content, space()].into() };
        let error = t.error;
        let p = self.fx.toast.interpolate(0.0, 1.0, Instant::now());
        let dot = container(space()).width(8).height(8).style(move |_: &Theme| container::Style {
            background: Some((if error { ui::look().danger } else { ui::look().success }).into()),
            border: iced::Border { radius: 999.0.into(), ..Default::default() },
            ..Default::default()
        });
        let mut line = row![dot, ui::text(&t.text).size(14)].spacing(12).align_y(Alignment::Center);
        if let Some((label, msg)) = &t.action {
            line = line.push(button(ui::text(label.as_str()).size(13)).on_press(msg.clone()).style(ui::secondary).padding([4, 10]));
        }
        let line = line.push(
            button(ui::text("Dismiss").size(13).color(ui::look().text_dim)).on_press(Message::DismissToast).style(ui::ghost).padding([4, 8]),
        );
        let toast = container(line)
        .padding(iced::Padding { top: 10.0, right: 10.0, bottom: 10.0, left: 16.0 })
        .style(move |_: &Theme| container::Style {
            background: Some(ui::look().surface_hi.into()),
            text_color: Some(ui::look().text),
            border: iced::Border { radius: ui::look().card_radius.into(), width: 1.0, color: if error { ui::look().danger.scale_alpha(0.5) } else { ui::look().border } },
            shadow: iced::Shadow { color: ui::shadow(0.5 * p), offset: iced::Vector::new(0.0, 10.0), blur_radius: 30.0 },
            ..Default::default()
        });
        // Slides up from below the window edge.
        let lift = -60.0 + 84.0 * p;
        stack![
            content,
            container(toast)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Center)
                .align_y(Alignment::End)
                .padding(iced::Padding { bottom: lift.max(0.0), ..Default::default() })
        ]
        .into()
    }

    fn nav_bar<'a>(&'a self, s: &'a Session, active: Tab) -> Element<'a, Message> {
        let now = Instant::now();
        let tab = |t: Tab| -> Element<'a, Message> {
            let mut label = row![ui::text(t.label()).size(14).font(if t == active { ui::look().semibold } else { ui::look().font })]
                .spacing(6)
                .align_y(Alignment::Center);
            if t == Tab::Extensions && s.extension_updates > 0 {
                label = label.push(ui::badge(s.extension_updates.to_string()));
            }
            button(container(label).width(Length::Fill).height(Length::Fill).align_x(Alignment::Center).align_y(Alignment::Center))
                .on_press(Message::Nav(t))
                .width(TAB_WIDTH)
                .height(36)
                .padding([0, 8])
                .style(ui::nav_tab(t == active))
                .into()
        };
        // The highlight slides under the tabs as you move between them.
        let x = self.fx.tab_x.interpolate_with(|v| v, now);
        let shown = self.fx.tab_shown.interpolate(0.0, 1.0, now);
        // Book marks the tab with a ribbon alone: a wider, thicker underline and no pill.
        let ribbon = ui::look().ribbon;
        let pill = container(space())
            .width(TAB_WIDTH)
            .height(36)
            .style(move |_: &Theme| container::Style {
                background: (!ribbon).then(|| ui::look().accent_soft.scale_alpha(shown).into()),
                border: iced::Border {
                    radius: 10.0.into(),
                    width: if ribbon { 0.0 } else { 1.0 },
                    color: ui::look().accent.scale_alpha(0.35 * shown),
                },
                ..Default::default()
            });
        let inset = if ribbon { 14.0 } else { 22.0 };
        let underline = container(space())
            .width(TAB_WIDTH - 2.0 * inset)
            .height(if ribbon { 3 } else { 2 })
            .style(move |_: &Theme| container::Style {
                background: Some(ui::look().accent.scale_alpha(shown).into()),
                border: iced::Border { radius: if ribbon { 1.0 } else { 999.0 }.into(), ..Default::default() },
                ..Default::default()
            });
        // A stack takes its size from the first layer, so the highlight layer spans the whole bar.
        let highlight = container(row![space().width(x), column![pill, row![space().width(inset), underline]].spacing(2)])
            .width(TAB_WIDTH * Tab::BAR.len() as f32)
            .height(40);
        let tabs = stack![highlight, row(Tab::BAR.map(tab))];

        let on_home = active == Tab::Home;
        let mark = iced::widget::image(LOGO.clone()).width(30).height(30);
        let wordmark = button(
            row![mark, ui::text("Inkreel").size(19).font(ui::look().bold).color(if on_home { ui::look().text } else { ui::look().text.scale_alpha(0.92) })]
                .spacing(10)
                .align_y(Alignment::Center),
        )
        .on_press(Message::Nav(Tab::Home))
        .padding([6, 10])
        .style(ui::ghost);

        let status = |color: iced::Color, label: String| -> Element<'a, Message> {
            row![
                container(space()).width(7).height(7).style(move |_: &Theme| container::Style {
                    background: Some(color.into()),
                    border: iced::Border { radius: 999.0.into(), ..Default::default() },
                    ..Default::default()
                }),
                ui::muted(label).size(12),
            ]
            .spacing(6)
            .align_y(Alignment::Center)
            .into()
        };
        let runner = match &s.runner_state {
            RunnerState::Ready => status(ui::look().success, "Sources ready".into()),
            RunnerState::Starting => {
                let (done, total) = (
                    s.runner.download.0.load(std::sync::atomic::Ordering::Relaxed),
                    s.runner.download.1.load(std::sync::atomic::Ordering::Relaxed),
                );
                if total > 0 && done < total {
                    status(ui::look().warning, format!("Downloading sources engine {}%", done * 100 / total))
                } else {
                    status(ui::look().warning, "Starting sources…".into())
                }
            }
            RunnerState::Stopped => status(ui::look().text_dim, "Sources asleep".into()),
            RunnerState::Failed(_) => status(ui::look().danger, "Sources unavailable".into()),
        };
        let mut right = row![].spacing(16).align_y(Alignment::Center);
        // Download status; opens the Downloads view.
        let q = &s.downloads;
        if q.has_anything() && active != Tab::Downloads {
            let more = q.waiting.len();
            let tail = if more > 0 { format!(" · {more} queued") } else { String::new() };
            let failed = if q.failed.is_empty() { String::new() } else { format!(" · {} failed", q.failed.len()) };
            let (color, label) = match &q.active {
                Some(a) => {
                    let pct = if a.total > 0 { a.done * 100 / a.total } else { 0 };
                    (ui::look().accent, format!("Downloading {pct}%{tail}{failed}"))
                }
                None if q.paused && more > 0 => (ui::look().warning, format!("Download queue paused{tail}{failed}")),
                None => (ui::look().danger, format!("{} downloads failed", q.failed.len())),
            };
            right = right.push(
                button(status(color, label))
                    .on_press(Message::Download(crate::downloads::Msg::Show))
                    .padding([4, 8])
                    .style(ui::ghost),
            );
        }
        if let Some((done, total)) = &s.update.progress {
            right = right.push(
                row![
                    status(ui::look().accent, format!("Checking for new chapters {done}/{total}")),
                    button(ui::text("Cancel").size(12).color(ui::look().text_dim))
                        .on_press(Message::Update(update::Msg::Cancel))
                        .padding([2, 6])
                        .style(ui::ghost),
                ]
                .spacing(2)
                .align_y(Alignment::Center),
            );
        }
        right = right.push(runner).push(
            button(row![self.avatar(&s.profile, 28.0), ui::text(&s.profile.name).size(14)].spacing(8).align_y(Alignment::Center))
                .on_press(Message::SwitchProfile)
                .padding([4, 10])
                .style(ui::ghost),
        );
        column![
            container(row![wordmark, space().width(18), tabs, space().width(Length::Fill), right].align_y(Alignment::Center))
                .padding([10, 18])
                .width(Length::Fill)
                .style(|_: &Theme| container::Style { background: Some(ui::look().bar.into()), ..Default::default() }),
            container(space()).width(Length::Fill).height(1).style(|_: &Theme| container::Style {
                background: Some(ui::look().border.into()),
                ..Default::default()
            }),
        ]
        .into()
    }
}

impl App {
    fn app_update_banner(&self) -> Element<'_, Message> {
        let Some(u) = &self.app_update else { return space().height(0).into() };
        container(
            row![
                ui::text(format!("Inkreel {} is available (you have {}).", u.version, env!("CARGO_PKG_VERSION"))).size(15),
                space().width(Length::Fill),
                button(ui::text("Download page")).on_press(Message::OpenUrl(u.url.clone())).style(ui::primary),
                button(ui::text("Later")).on_press(Message::DismissAppUpdate).style(ui::secondary),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .padding([8, 20])
        .style(|t: &Theme| container::Style { background: Some(t.extended_palette().primary.weak.color.into()), ..Default::default() })
        .into()
    }
}

/// Said before any Repo is added, wherever it comes from.
pub const REPO_WARNING: &str = "Extensions are code from the internet; only add Repos you trust.";

fn repo_prompt(s: &Session) -> Element<'_, Message> {
    let Some(repo) = s.pending_repos.first() else { return space().height(0).into() };
    let name = repo.name.clone().unwrap_or_default();
    let url = repo.index_url.clone().unwrap_or_default();
    crate::install_all::prompt_bar(
        row![
            column![
                ui::text(format!("Add the Extension Repo \"{name}\" from your Backup?")).size(15),
                ui::muted(format!("{url}: {REPO_WARNING}")),
            ]
            .spacing(2)
            .width(Length::Fill),
            button(ui::text("Add")).on_press(Message::AcceptRepo(true)).style(ui::primary),
            button(ui::text("Skip")).on_press(Message::AcceptRepo(false)).style(ui::secondary),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
}

impl Session {
    pub fn reload_library(&mut self) {
        self.library_all = self.store.library_all().unwrap_or_default();
        self.merged_sources = self.store.merged_sources().unwrap_or_default();
        self.extension_users = self.library_all.iter().cloned().chain(self.store.merged_sources_outside().unwrap_or_default()).collect();
        self.unchecked_sources = update::unchecked_sources(&self.store);
        let show_sources = self.store.setting(inkreel_core::library::SHOW_MERGED_SOURCES_KEY).ok().flatten().as_deref() == Some("1");
        self.library = self.library_all.iter().filter(|m| show_sources || !self.merged_sources.contains(&m.id)).cloned().collect();
        self.library_text.take();
        self.categories = self.store.categories().unwrap_or_default();
        self.update_failures = self.store.update_failures().unwrap_or_default();
    }

    /// Manga failing to update, leaving out those whose Extension isn't installed (they
    /// aren't checked at all; [`Self::unchecked_missing_extension`] counts them instead).
    pub fn failing(&self) -> Vec<&inkreel_core::UpdateFailure> {
        self.update_failures
            .iter()
            .filter(|f| !self.sources_loaded || self.sources.iter().any(|x| x.id == f.source))
            .collect()
    }

    pub fn failure(&self, manga_id: i64) -> Option<&inkreel_core::UpdateFailure> {
        // A merged manga fails where one of its Sources does.
        self.failing().into_iter().find(|f| f.manga_id == manga_id || f.merged == Some(manga_id))
    }

    /// Library manga that Library Update would check but can't, because their Extension isn't
    /// installed in this Profile. 0 until the runner has listed the installed Sources.
    pub fn unchecked_missing_extension(&self) -> usize {
        if !self.sources_loaded {
            return 0;
        }
        let installed: std::collections::HashSet<i64> = self.sources.iter().map(|x| x.id).collect();
        // A merged manga has no Extension of its own; its Sources are counted as themselves,
        // those with "Check for new chapters" off not at all.
        self.extension_users
            .iter()
            .filter(|m| {
                m.source != inkreel_core::MERGED_SOURCE && update::checked(m) && !installed.contains(&m.source) && !self.unchecked_sources.contains(&m.id)
            })
            .count()
    }

    pub fn set_sources(&mut self, sources: Vec<SourceInfo>) {
        self.remember_icons(sources.iter().map(|x| x.icon_url.as_str()));
        self.sources = sources;
        self.library_text.take();
        if self.install_offer.as_mut().is_some_and(|o| !o.still_needed(&self.sources)) {
            self.install_offer = None;
        }
    }

    pub fn remember_icons<'u>(&mut self, urls: impl IntoIterator<Item = &'u str>) {
        for url in urls.into_iter().filter(|u| !u.is_empty()) {
            if let CoverKey::Icon(h) = icon_key(url) {
                self.icon_urls.entry(h).or_insert_with(|| url.to_owned());
            }
        }
    }

    /// Keep the Library's and Browse's state from a screen being left for another tab: the
    /// screen itself, or the one a manga page (or Migrate, Source settings…) would go back to.
    pub fn keep_tab_states(&mut self, left: Screen) {
        let mut screen = left;
        loop {
            match tab_under(screen) {
                Some(Screen::Library(st)) => self.library_view = Some(st),
                Some(Screen::Browse(mut st)) => match st.global_back.take() {
                    // A Search all run from a manga's page goes with that page. What's kept is
                    // the Browse put aside for it, and the Library or Browse under the page.
                    Some(back) => {
                        if let Some(kept) = back.browse {
                            self.browse_view = Some(*kept);
                        }
                        screen = *back.page;
                        continue;
                    }
                    None => self.browse_view = Some(st),
                },
                _ => {}
            }
            return;
        }
    }

    /// The Library as it was last left, for a screen that goes back to it.
    pub fn take_library_view(&mut self) -> library::State {
        let mut st = self.library_view.take().unwrap_or_else(|| library::State::load(&self.store, &self.categories));
        st.settle(&self.categories);
        st
    }

    /// Drop Browse / Search covers from memory (they stay on disk). Called when leaving Browse,
    /// so browsing many Sources in one session doesn't keep every cover seen decoded in RAM.
    pub fn forget_runner_covers(&mut self) {
        self.covers.retain(|k, _| !matches!(k, CoverKey::Runner(_)));
    }

    /// Show a search result's cover (the runner's manga `result`) as the Library manga's own,
    /// unless the person picked one for it.
    pub fn reuse_cover(&mut self, result: i64, manga: i64) {
        if self.store.manga(manga).ok().flatten().is_some_and(|m| m.custom_cover.is_none()) {
            reuse_cover(&mut self.covers, result, manga);
        }
    }

    pub fn cover(&self, key: CoverKey) -> Option<&CoverState> {
        self.covers.get(&key)
    }

    pub fn library_text(&self) -> &[crate::library_search::SearchText] {
        self.library_text.get_or_init(|| {
            let mut names: HashMap<i64, String> = HashMap::new();
            let mut name = |source: i64| names.entry(source).or_insert_with(|| self.source_name(source)).clone();
            let mut out = Vec::with_capacity(self.library.len());
            for m in &self.library {
                // A merged manga is on each of its Sources.
                let on = if m.source == inkreel_core::MERGED_SOURCE {
                    let sources = self.store.merge_sources(m.id).unwrap_or_default();
                    sources.iter().map(|x| name(x.source)).collect::<Vec<_>>().join(" · ")
                } else {
                    name(m.source)
                };
                out.push(crate::library_search::SearchText::new(m, &on));
            }
            out
        })
    }

    /// (Source, address) of every manga whose page is in the Library: Library manga, and the
    /// Sources of merged manga in it that aren't in it themselves (they open the merged manga).
    pub fn in_library_keys(&self) -> std::collections::HashSet<(i64, &str)> {
        self.extension_users.iter().map(|m| (m.source, m.url.as_str())).collect()
    }

    pub fn source_name(&self, id: i64) -> String {
        self.sources
            .iter()
            .find(|s| s.id == id)
            .map(|s| s.display_name.clone())
            .or_else(|| self.store.source_name(id).ok().flatten())
            .unwrap_or_else(|| format!("Source {id}"))
    }
}

/// A Profile's Session as it is when the Profile opens: its Library loaded, Sources not yet started.
fn new_session(profile: Profile, store: ProfileStore, cfg: RunnerConfig) -> Session {
    let mut session = Session {
        profile,
        store,
        runner: RunnerHandle::new(cfg),
        runner_state: RunnerState::Starting,
        covers: HashMap::new(),
        library: Vec::new(),
        library_all: Vec::new(),
        extension_users: Vec::new(),
        unchecked_sources: Default::default(),
        merged_sources: Default::default(),
        library_text: Default::default(),
        categories: Vec::new(),
        sources: Vec::new(),
        update: UpdateState::default(),
        pending_repos: Vec::new(),
        install_offer: None,
        installing: None,
        extension_updates: 0,
        icon_urls: HashMap::new(),
        source_lang: String::new(),
        show_nsfw: true,
        downloads: Default::default(),
        novel: None,
        library_filters: Default::default(),
        library_view: None,
        browse_view: None,
        feed: Default::default(),
        update_failures: Vec::new(),
        sources_loaded: false,
        noted_writes: 0,
        phone_dav_on: false,
    };
    session.phone_dav_on = crate::phone_client::is_on(&session.store);
    session.library_filters = crate::screens::library::Filters::load(&session.store);
    session.source_lang = session.store.setting(browse::LANG_KEY).ok().flatten().unwrap_or_else(|| "en".into());
    session.show_nsfw = session.store.setting(browse::NSFW_KEY).ok().flatten().as_deref() != Some("0");
    session.reload_library();
    session
}

#[cfg(test)]
impl App {
    /// An App with one Profile open on its (empty) Library, in a folder of its own. Nothing
    /// is started: the Tasks its updates return are never run.
    pub fn for_test() -> (tempfile::TempDir, Self) {
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::new(dir.path());
        let profiles = Profiles::open(data.clone()).unwrap();
        let profile = profiles.create("Test", None).unwrap();
        let store = profiles.open_store(profile.id).unwrap();
        let runtime = Runtime {
            java: "java".into(),
            jar: dir.path().join("none.jar"),
            cds_archive: dir.path().join("none.jsa"),
            browser_dir: dir.path().join("kcef"),
        };
        let cfg = RunnerConfig::new(runtime, store.runner_dir());
        let session = new_session(profile, store, cfg);
        let app = Self {
            data,
            profiles,
            screen: Screen::Library(Default::default()),
            session: Some(session),
            toast: None,
            window: Size::new(1280.0, 820.0),
            fullscreen: false,
            last_pointer: Instant::now(),
            window_id: None,
            modifiers: keyboard::Modifiers::default(),
            autopilot: None,
            app_update: None,
            app_update_checked: true,
            fx: Fx::default(),
            profiles_return: None,
            avatars: HashMap::new(),
            phone_server: None,
            phone_server_error: None,
        };
        (dir, app)
    }

    /// Put a manga in the open Profile and return its id.
    pub fn test_manga(&mut self, title: &str) -> i64 {
        self.test_manga_on(1, title)
    }

    /// A manga on a Source of your choosing (only Source 1 has a name, see `test_sources`).
    pub fn test_manga_on(&mut self, source: i64, title: &str) -> i64 {
        let s = self.session.as_mut().unwrap();
        let id = s
            .store
            .upsert_manga(&inkreel_core::library::MangaDetails {
                source,
                url: format!("/{title}"),
                title: title.to_owned(),
                author: Some("An Author".to_owned()),
                ..Default::default()
            })
            .unwrap();
        s.reload_library();
        id
    }

    /// As if the engine had started with one Source (id 1).
    pub fn test_sources(&mut self) {
        let s = self.session.as_mut().unwrap();
        s.sources = vec![serde_json::from_value(serde_json::json!({
            "id": "1", "name": "Test", "lang": "en", "displayName": "Test (EN)", "iconUrl": "",
            "supportsLatest": true, "contentWarning": "",
        }))
        .unwrap()];
        s.sources_loaded = true;
    }
}

impl Screen {
    /// The manga's page that `wanted` picks, whether it's showing or under what is (another
    /// manga's page, the reader, a Search all run from it…): the nearest one first. An answer
    /// to something a page asked for finds the page this way after it was covered.
    pub fn find_manga_mut(&mut self, wanted: &dyn Fn(&manga::State) -> bool) -> Option<&mut manga::State> {
        match self {
            Screen::Manga(m) => {
                if wanted(m) {
                    Some(m)
                } else {
                    m.back.find_manga_mut(wanted)
                }
            }
            Screen::Reader(r) => match &mut r.local {
                Some(l) => l.back.find_manga_mut(wanted),
                None => {
                    if wanted(&r.manga) {
                        Some(&mut r.manga)
                    } else {
                        r.manga.back.find_manga_mut(wanted)
                    }
                }
            },
            Screen::Browse(b) => b.global_back.as_mut()?.page.find_manga_mut(wanted),
            Screen::Migrate(m) => m.back.find_manga_mut(wanted),
            Screen::SourceSettings(st) => st.back.find_manga_mut(wanted),
            Screen::Downloads(d) => d.back.as_mut()?.find_manga_mut(wanted),
            Screen::UpdateFailures(f) => f.back.as_mut()?.find_manga_mut(wanted),
            Screen::Novel(n) => n.back.find_manga_mut(wanted),
            _ => None,
        }
    }
}

/// The Library or Browse a screen would go back to, or that screen itself.
fn tab_under(left: Screen) -> Option<Screen> {
    let mut screen = left;
    loop {
        screen = match screen {
            Screen::Library(_) | Screen::Browse(_) => return Some(screen),
            Screen::Manga(m) => *m.back,
            Screen::Migrate(m) => *m.back,
            Screen::SourceSettings(st) => *st.back,
            Screen::Downloads(d) => *d.back?,
            Screen::UpdateFailures(f) => *f.back?,
            Screen::Reader(r) => match r.local {
                Some(l) => *l.back,
                None => Screen::Manga(r.manga),
            },
            _ => return None,
        };
    }
}

/// Mark a cover as loading. Its answer must carry the returned ticket: one for an earlier
/// request (the cover was changed, or another Profile opened, meanwhile) is dropped.
fn ask_cover(covers: &mut HashMap<CoverKey, CoverState>, key: CoverKey) -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let ticket = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    covers.insert(key, CoverState::Loading(ticket));
    ticket
}

fn cover_answer(covers: &mut HashMap<CoverKey, CoverState>, key: CoverKey, ticket: u64, result: Result<Handle, String>) {
    if !matches!(covers.get(&key), Some(CoverState::Loading(t)) if *t == ticket) {
        return;
    }
    covers.insert(
        key,
        match result {
            Ok(h) => CoverState::Ready(h, Instant::now()),
            Err(e) => {
                tracing::debug!(?key, "cover failed: {e}");
                CoverState::Failed(Instant::now())
            }
        },
    );
}

/// Only a loaded cover can be shared: a loading one's answer goes to the search result alone.
fn reuse_cover(covers: &mut HashMap<CoverKey, CoverState>, result: i64, manga: i64) {
    let key = CoverKey::Manga(manga);
    if let Some(c @ CoverState::Ready(..)) = covers.get(&CoverKey::Runner(result)).cloned()
        && !matches!(covers.get(&key), Some(CoverState::Ready(..)))
    {
        covers.insert(key, c);
    }
}

/// Sync a Profile on its own thread and connection (leaving a Profile, closing the app). The
/// receiver hears when it is over; a failure is only logged and kept for Settings → Sync.
/// Sync through the folder, then with the phone's own server, each if set up: changes taken
/// (`None`: neither is). Each records its outcome for Settings → Sync; an error here only when
/// everything set up failed.
pub fn sync_auto_all(store: &ProfileStore) -> Result<Option<usize>, String> {
    note_for_phone(store);
    let (mut taken, mut errors) = (None, Vec::new());
    match store.sync_auto() {
        Ok(r) => taken = r.map(|r| r.pulled),
        Err(e) => errors.push(e.to_string()),
    }
    match crate::phone_client::sync_auto(store) {
        Some(Ok(crate::phone_client::PhoneSyncOutcome::Done(t, _))) => taken = Some(taken.unwrap_or(0) + t),
        Some(Ok(crate::phone_client::PhoneSyncOutcome::NeedsGo(_))) => taken = Some(taken.unwrap_or(0)),
        Some(Err(e)) => errors.push(format!("phone: {e}")),
        None => {}
    }
    match taken {
        Some(t) => {
            for e in errors {
                tracing::warn!("sync: {e}");
            }
            Ok(Some(t))
        }
        None if errors.is_empty() => Ok(None),
        None => Err(errors.join("; ")),
    }
}

/// With the phone's sync on, notes what's been done here since the last look, stamped now.
/// Inkreel's changes are otherwise noted only when a sync runs: with the phone away (or its
/// server unreachable) that can be hours after they were done, and a change noted late wins
/// over the phone's own changes made in between.
pub fn note_for_phone(store: &ProfileStore) {
    if crate::screens::settings::PhoneMode::of(store) == crate::screens::settings::PhoneMode::Off {
        return;
    }
    if let Err(e) = store.sync_capture(inkreel_core::now_millis() as u64) {
        tracing::warn!("couldn't note this Profile's changes for the phone: {e}");
    }
}

fn sync_in_background(data: inkreel_core::DataDir, profile: i64) -> std::sync::mpsc::Receiver<()> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        // Opening makes the Profile's folder: not for one deleted meanwhile.
        if !data.profile_dir(profile).join("profile.db").exists() {
            let _ = tx.send(());
            return;
        }
        match inkreel_core::ProfileStore::open(&data, profile).map_err(|e| e.to_string()).and_then(|s| sync_auto_all(&s)) {
            Ok(_) => {}
            Err(e) => tracing::warn!("sync on leaving the Profile failed: {e}"),
        }
        let _ = tx.send(());
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pic(n: u8) -> Handle {
        Handle::from_bytes(vec![n])
    }

    fn shown(covers: &HashMap<CoverKey, CoverState>, key: CoverKey) -> Option<Handle> {
        match covers.get(&key) {
            Some(CoverState::Ready(h, _)) => Some(h.clone()),
            _ => None,
        }
    }

    #[test]
    fn only_the_latest_cover_request_counts() {
        let key = CoverKey::Manga(1);
        let mut covers = HashMap::new();
        let old = ask_cover(&mut covers, key);
        // The cover is reset (or another Profile opened) while it loads, then asked for again.
        covers.remove(&key);
        cover_answer(&mut covers, key, old, Ok(pic(1)));
        assert!(covers.is_empty(), "nobody is waiting for it");
        let new = ask_cover(&mut covers, key);
        cover_answer(&mut covers, key, old, Ok(pic(1)));
        assert_eq!(shown(&covers, key), None);
        let latest = pic(2);
        cover_answer(&mut covers, key, new, Ok(latest.clone()));
        cover_answer(&mut covers, key, old, Err("late".into()));
        assert_eq!(shown(&covers, key), Some(latest));
    }

    #[test]
    fn the_library_under_other_screens_is_found_as_it_was_left() {
        let library = library::State { category: Some(3), show_hidden: true, search: "x".into(), ..Default::default() };
        let page = crate::screens::manga::State::bare(Default::default(), Vec::new());
        let page = Screen::Manga(crate::screens::manga::State { back: Box::new(Screen::Library(library)), ..page });
        let covered = Screen::Downloads(crate::screens::downloads::State { back: Some(Box::new(page)) });
        let Some(Screen::Library(st)) = tab_under(covered) else { panic!("no Library") };
        assert_eq!((st.category, st.show_hidden, st.search.as_str()), (Some(3), true, "x"));
        assert!(tab_under(Screen::Downloads(Default::default())).is_none());
    }

    #[test]
    fn a_browse_cover_is_kept_by_the_mangas_address() {
        let dir = std::path::Path::new("/covers");
        let a = browse_cover_file(dir, 7, "/manga/a");
        assert_eq!(a, browse_cover_file(dir, 7, "/manga/a"));
        assert!(a.starts_with("/covers/browse"));
        assert_ne!(a, browse_cover_file(dir, 7, "/manga/b"));
        assert_ne!(a, browse_cover_file(dir, 8, "/manga/a"));
    }

    #[test]
    fn a_search_results_cover_is_reused_only_once_loaded() {
        let (result, manga) = (CoverKey::Runner(5), CoverKey::Manga(1));
        let mut covers = HashMap::new();
        let ticket = ask_cover(&mut covers, result);
        reuse_cover(&mut covers, 5, 1);
        assert!(!covers.contains_key(&manga), "still loading, so the manga asks for its own");
        let h = pic(1);
        cover_answer(&mut covers, result, ticket, Ok(h.clone()));
        reuse_cover(&mut covers, 5, 1);
        assert_eq!(shown(&covers, manga), Some(h.clone()));
        // One already showing stays.
        covers.insert(result, CoverState::Ready(pic(9), Instant::now()));
        reuse_cover(&mut covers, 5, 1);
        assert_eq!(shown(&covers, manga), Some(h));
    }
}
