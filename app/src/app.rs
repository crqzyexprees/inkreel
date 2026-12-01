//! Application state, routing between screens, and things shared by every screen
//! (the open Profile, the runner, cover cache, toasts).

use std::collections::HashMap;

use iced::{
    Alignment, Element, Length, Size, Subscription, Task, Theme, event, keyboard,
    widget::{button, column, container, image::Handle, row, space, text},
    window,
};
use inkreel_core::{Category, DataDir, LibraryEntry, Profile, ProfileStore, Profiles};
use inkreel_runner::{RunnerConfig, Runtime, SourceInfo};

use crate::{
    covers::{self, CoverRequest},
    runner_handle::RunnerHandle,
    screens::{browse, extensions, library, local, manga, profiles, reader, settings, stats},
    ui,
    update::{self, UpdateState},
};

/// Stop the runner after this long without use (ADR 0001).
pub const RUNNER_IDLE_STOP: std::time::Duration = std::time::Duration::from_secs(10 * 60);
/// Page cache cap (ADR 0001): recently read pages stay instant and readable offline.
pub const PAGE_CACHE_BYTES: u64 = 500 * 1024 * 1024;

pub struct App {
    pub data: DataDir,
    pub profiles: Profiles,
    pub screen: Screen,
    pub session: Option<Session>,
    pub toast: Option<Toast>,
    pub window: Size,
    pub fullscreen: bool,
    pub window_id: Option<window::Id>,
    pub modifiers: keyboard::Modifiers,
    pub autopilot: Option<crate::autopilot::Autopilot>,
    pub app_update: Option<crate::app_update::Available>,
    app_update_checked: bool,
}

pub struct Toast {
    pub text: String,
    pub error: bool,
}

pub struct Session {
    pub profile: Profile,
    pub store: ProfileStore,
    pub runner: RunnerHandle,
    pub runner_state: RunnerState,
    pub covers: HashMap<CoverKey, CoverState>,
    pub library: Vec<LibraryEntry>,
    pub categories: Vec<Category>,
    pub sources: Vec<SourceInfo>,
    pub update: UpdateState,
    /// Extension Repos found in a restored Backup, waiting for the person to confirm each.
    pub pending_repos: Vec<tachibk::BackupExtensionRepo>,
    pub extension_updates: usize,
    pub downloads: crate::downloads::Queue,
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
}

#[derive(Clone, Debug)]
pub enum CoverState {
    Loading,
    Ready(Handle),
    Failed,
}

pub enum Screen {
    Profiles(profiles::State),
    Library(library::State),
    Manga(manga::State),
    Reader(reader::State),
    Browse(browse::State),
    Extensions(extensions::State),
    Stats(stats::State),
    Settings(settings::State),
    Local(local::State),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Library,
    Local,
    Browse,
    Extensions,
    Stats,
    Settings,
}

#[derive(Clone, Debug)]
pub enum Message {
    Tick,
    Event(iced::Event, window::Id),
    CloseRequested(window::Id),
    DismissToast,
    Nav(Tab),
    SwitchProfile,
    RunnerStarted(Result<Vec<SourceInfo>, String>),
    RunnerStopped,
    WantCover(CoverKey),
    CoverLoaded(CoverKey, Result<Handle, String>),
    AcceptRepo(bool),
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
    Reader(reader::Msg),
    Browse(browse::Msg),
    Extensions(extensions::Msg),
    Settings(settings::Msg),
    Local(local::Msg),
    Update(update::Msg),
}

impl App {
    pub fn new() -> (Self, Task<Message>) {
        let data = DataDir::default_location();
        let profiles = Profiles::open(data.clone()).expect("could not open Inkreel's data folder");
        let screen = Screen::Profiles(profiles::State::new(&profiles));
        let app = Self {
            data,
            profiles,
            screen,
            session: None,
            toast: None,
            window: Size::new(1280.0, 820.0),
            fullscreen: false,
            window_id: None,
            modifiers: keyboard::Modifiers::default(),
            autopilot: crate::autopilot::Autopilot::from_env(),
            app_update: None,
            app_update_checked: false,
        };
        (app, Task::none())
    }

    pub fn title(&self) -> String {
        match &self.session {
            Some(s) => format!("Inkreel — {}", s.profile.name),
            None => "Inkreel".into(),
        }
    }

    pub fn theme(&self) -> Theme {
        Theme::TokyoNight
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            event::listen_with(|e, _status, id| match &e {
                iced::Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => Some(Message::Modifiers(*m)),
                iced::Event::Keyboard(keyboard::Event::KeyPressed { .. })
                | iced::Event::Window(window::Event::Resized(_))
                | iced::Event::Window(window::Event::Opened { .. }) => Some(Message::Event(e, id)),
                _ => None,
            }),
            window::close_requests().map(Message::CloseRequested),
        ];
        if self.session.is_some() {
            subs.push(iced::time::every(std::time::Duration::from_secs(30)).map(|_| Message::Tick));
        }
        if self.autopilot.is_some() {
            subs.push(
                iced::time::every(std::time::Duration::from_millis(300))
                    .map(|_| Message::Autopilot(crate::autopilot::Msg::Step)),
            );
        }
        if self.toast.is_some() {
            subs.push(iced::time::every(std::time::Duration::from_secs(5)).map(|_| Message::DismissToast));
        }
        Subscription::batch(subs)
    }

    pub fn toast(&mut self, text: impl Into<String>) {
        self.toast = Some(Toast { text: text.into(), error: false });
    }

    pub fn error(&mut self, text: impl Into<String>) {
        self.toast = Some(Toast { text: text.into(), error: true });
    }

    /// Open a Profile: load its Library, start the runner in the background, run a Library Update.
    pub fn open_profile(&mut self, profile: Profile) -> Task<Message> {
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
        let cache = store.covers_dir().parent().map(|p| p.join("pages"));
        if let Some(dir) = cache {
            std::thread::spawn(move || crate::pages::trim_cache(&dir, PAGE_CACHE_BYTES));
        }
        let mut session = Session {
            profile,
            store,
            runner: RunnerHandle::new(cfg),
            runner_state: RunnerState::Starting,
            covers: HashMap::new(),
            library: Vec::new(),
            categories: Vec::new(),
            sources: Vec::new(),
            update: UpdateState::default(),
            pending_repos: Vec::new(),
            extension_updates: 0,
            downloads: Default::default(),
        };
        session.reload_library();
        let check_updates = !self.app_update_checked
            && session.store.setting(crate::app_update::CHECK_KEY).ok().flatten().as_deref() != Some("0");
        self.session = Some(session);
        self.screen = Screen::Library(library::State::default());
        let update = if check_updates {
            self.app_update_checked = true;
            Task::perform(crate::app_update::check(), Message::AppUpdate)
        } else {
            Task::none()
        };
        Task::batch([self.start_runner(), update])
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

    fn close_profile(&mut self) -> Task<Message> {
        let stop = match self.session.take() {
            Some(s) => {
                let runner = s.runner.clone();
                Task::perform(async move { runner.stop().await }, |_| Message::RunnerStopped)
            }
            None => Task::none(),
        };
        self.screen = Screen::Profiles(profiles::State::new(&self.profiles));
        stop
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Tick => self.tick(),
            Message::Event(event, id) => self.on_event(event, id),
            Message::CloseRequested(id) => {
                let stop = match self.session.take() {
                    Some(s) => {
                        if let Screen::Reader(r) = &mut self.screen {
                            r.save_progress(&s.store);
                        }
                        let runner = s.runner.clone();
                        Task::perform(async move { runner.stop().await }, |_| Message::RunnerStopped)
                    }
                    None => Task::none(),
                };
                stop.chain(window::close(id))
            }
            Message::DismissToast => {
                self.toast = None;
                Task::none()
            }
            Message::Nav(tab) => self.navigate(tab),
            Message::SwitchProfile => {
                if let (Screen::Reader(r), Some(s)) = (&mut self.screen, &self.session) {
                    r.save_progress(&s.store);
                }
                self.close_profile()
            }
            Message::RunnerStarted(result) => {
                let Some(s) = &mut self.session else { return Task::none() };
                match result {
                    Ok(sources) => {
                        s.runner_state = RunnerState::Ready;
                        for src in &sources {
                            let _ = s.store.set_source_name(src.id, &src.display_name);
                        }
                        s.sources = sources;
                        let mut tasks = vec![self.sync_repos_to_runner()];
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
            Message::CoverLoaded(key, result) => {
                if let Some(s) = &mut self.session {
                    s.covers.insert(
                        key,
                        match result {
                            Ok(h) => CoverState::Ready(h),
                            Err(e) => {
                                tracing::debug!(?key, "cover failed: {e}");
                                CoverState::Failed
                            }
                        },
                    );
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
                    return Task::none();
                }
                if let Err(e) = s.store.add_extension_repo(&repo) {
                    self.error(e.to_string());
                    return Task::none();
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
                Task::none()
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
                    Ok(()) => self.toast("Profile deleted"),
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
            Message::Reader(msg) => self.update_reader(msg),
            Message::Browse(msg) => self.update_browse(msg),
            Message::Extensions(msg) => self.update_extensions(msg),
            Message::Settings(msg) => self.update_settings(msg),
            Message::Local(msg) => self.update_local(msg),
            Message::Update(msg) => self.update_library_update(msg),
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
        if s.update.timer_due(&s.store) {
            tasks.push(self.start_library_update());
        }
        Task::batch(tasks)
    }

    fn on_event(&mut self, event: iced::Event, id: window::Id) -> Task<Message> {
        self.window_id = Some(id);
        match event {
            iced::Event::Window(window::Event::Resized(size)) => {
                self.window = size;
                Task::none()
            }
            iced::Event::Window(window::Event::Opened { size, .. }) => {
                self.window = size;
                Task::none()
            }
            iced::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                if let Screen::Reader(_) = self.screen {
                    return self.update_reader(reader::Msg::Key(key, modifiers));
                }
                Task::none()
            }
            _ => Task::none(),
        }
    }

    pub fn set_fullscreen(&mut self, on: bool) -> Task<Message> {
        self.fullscreen = on;
        let Some(id) = self.window_id else { return Task::none() };
        window::set_mode(id, if on { window::Mode::Fullscreen } else { window::Mode::Windowed })
    }

    pub fn navigate(&mut self, tab: Tab) -> Task<Message> {
        if let (Screen::Reader(r), Some(s)) = (&mut self.screen, &self.session) {
            r.save_progress(&s.store);
        }
        let fullscreen = if self.fullscreen { self.set_fullscreen(false) } else { Task::none() };
        let Some(s) = &mut self.session else { return fullscreen };
        let task = match tab {
            Tab::Library => {
                s.reload_library();
                self.screen = Screen::Library(library::State::default());
                Task::none()
            }
            Tab::Browse => {
                self.screen = Screen::Browse(browse::State::default());
                Task::none()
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
        };
        Task::batch([fullscreen, task])
    }

    pub fn current_tab(&self) -> Option<Tab> {
        Some(match &self.screen {
            Screen::Reader(r) if r.local.is_some() => Tab::Local,
            Screen::Library(_) | Screen::Manga(_) | Screen::Reader(_) => Tab::Library,
            Screen::Local(_) => Tab::Local,
            Screen::Browse(_) => Tab::Browse,
            Screen::Extensions(_) => Tab::Extensions,
            Screen::Stats(_) => Tab::Stats,
            Screen::Settings(_) => Tab::Settings,
            Screen::Profiles(_) => return None,
        })
    }

    fn want_cover(&mut self, key: CoverKey) -> Task<Message> {
        let Some(s) = &mut self.session else { return Task::none() };
        if s.covers.contains_key(&key) {
            return Task::none();
        }
        if let CoverKey::Local(id) = key {
            let Ok(Some(item)) = s.store.local_item(id) else { return Task::none() };
            let cache = s.store.covers_dir().join("local").join(format!("{}.jpg", item.fingerprint));
            s.covers.insert(key, CoverState::Loading);
            return Task::perform(covers::load_local(cache, item), move |r| Message::CoverLoaded(key, r));
        }
        let req = match key {
            CoverKey::Local(_) => unreachable!(),
            CoverKey::Manga(id) => {
                let Ok(Some(m)) = s.store.manga(id) else { return Task::none() };
                CoverRequest {
                    cache_file: s.store.covers_dir().join(format!("{id}.jpg")),
                    thumbnail_url: m.thumbnail_url,
                    source: m.source,
                    url: m.url,
                    title: m.title,
                    runner_id: None,
                }
            }
            CoverKey::Runner(rid) => {
                let Screen::Browse(b) = &self.screen else { return Task::none() };
                let Some(m) = b.results.iter().find(|m| m.id == rid) else { return Task::none() };
                CoverRequest {
                    cache_file: s.store.covers_dir().join("browse").join(format!("{}-{rid}.jpg", m.source_id)),
                    thumbnail_url: m.thumbnail_url.clone(),
                    source: m.source_id,
                    url: m.url.clone(),
                    title: m.title.clone(),
                    runner_id: Some(rid),
                }
            }
        };
        s.covers.insert(key, CoverState::Loading);
        let runner = s.runner.clone();
        Task::perform(covers::load(req, runner), move |r| Message::CoverLoaded(key, r))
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
            (Screen::Profiles(state), _) => profiles::view(state, &self.profiles),
            (_, None) => text("No Profile open").into(),
            (Screen::Library(state), Some(s)) => library::view(state, s),
            (Screen::Manga(state), Some(s)) => manga::view(state, s),
            (Screen::Reader(state), Some(s)) => return self.with_toast(reader::view(state, s, self.window)),
            (Screen::Browse(state), Some(s)) => browse::view(state, s),
            (Screen::Extensions(state), Some(s)) => extensions::view(state, s),
            (Screen::Stats(state), Some(s)) => stats::view(state, s),
            (Screen::Settings(state), Some(s)) => settings::view(state, s),
            (Screen::Local(state), Some(s)) => local::view(state, s),
        };
        let content: Element<'_, Message> = match (&self.session, self.current_tab()) {
            (Some(s), Some(tab)) => column![self.nav_bar(s, tab), self.app_update_banner(), repo_prompt(s), body].into(),
            _ => body,
        };
        self.with_toast(content)
    }

    fn with_toast<'a>(&'a self, content: Element<'a, Message>) -> Element<'a, Message> {
        let Some(t) = &self.toast else { return content };
        let error = t.error;
        let toast = container(
            row![text(&t.text).size(14), ui::link_button("Dismiss", Message::DismissToast)]
                .spacing(12)
                .align_y(Alignment::Center),
        )
        .padding([8, 14])
        .style(move |theme: &Theme| {
            let p = theme.extended_palette();
            let bg = if error { p.danger.weak.color } else { p.background.strong.color };
            container::Style {
                background: Some(bg.into()),
                text_color: Some(if error { p.danger.weak.text } else { p.background.strong.text }),
                border: iced::Border { radius: 8.0.into(), ..Default::default() },
                ..Default::default()
            }
        });
        iced::widget::stack![
            content,
            container(toast).width(Length::Fill).height(Length::Fill).align_x(Alignment::Center).align_y(
                Alignment::End
            ).padding(20)
        ]
        .into()
    }

    fn nav_bar<'a>(&'a self, s: &'a Session, active: Tab) -> Element<'a, Message> {
        let tab = |label: String, t: Tab| {
            let b = button(text(label).size(15)).on_press(Message::Nav(t)).padding([6, 14]);
            if t == active { b.style(button::primary) } else { b.style(button::text) }
        };
        let ext_label = if s.extension_updates > 0 {
            format!("Extensions ({})", s.extension_updates)
        } else {
            "Extensions".into()
        };
        let runner = match &s.runner_state {
            RunnerState::Ready => ui::muted("Sources ready"),
            RunnerState::Starting => {
                let (done, total) = (
                    s.runner.download.0.load(std::sync::atomic::Ordering::Relaxed),
                    s.runner.download.1.load(std::sync::atomic::Ordering::Relaxed),
                );
                if total > 0 && done < total {
                    ui::muted(format!("Downloading sources engine {}%", done * 100 / total))
                } else {
                    ui::muted("Starting sources…")
                }
            }
            RunnerState::Stopped => ui::muted("Sources asleep"),
            RunnerState::Failed(_) => ui::muted("Sources unavailable"),
        };
        let update = match &s.update.progress {
            Some((done, total)) => ui::muted(format!("Checking for new chapters {done}/{total}")),
            None => ui::muted(""),
        };
        let downloads = match &s.downloads.active {
            Some(a) => {
                let more = s.downloads.waiting.len();
                let pct = if a.total > 0 { a.done * 100 / a.total } else { 0 };
                let tail = if more > 0 { format!(" · {more} queued") } else { String::new() };
                ui::muted(format!("Downloading {pct}%{tail}"))
            }
            None => ui::muted(""),
        };
        container(
            row![
                text("Inkreel").size(18),
                space().width(16),
                tab("Library".into(), Tab::Library),
                tab("Local".into(), Tab::Local),
                tab("Browse".into(), Tab::Browse),
                tab(ext_label, Tab::Extensions),
                tab("Stats".into(), Tab::Stats),
                tab("Settings".into(), Tab::Settings),
                space().width(Length::Fill),
                downloads,
                update,
                runner,
                button(row![ui::avatar(&s.profile.name, s.profile.color, 26.0), text(&s.profile.name).size(14)].spacing(8).align_y(Alignment::Center))
                    .on_press(Message::SwitchProfile)
                    .style(button::text),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding([8, 16])
        .width(Length::Fill)
        .style(|theme: &Theme| container::Style {
            background: Some(theme.extended_palette().background.weak.color.into()),
            ..Default::default()
        })
        .into()
    }
}

impl App {
    fn app_update_banner(&self) -> Element<'_, Message> {
        let Some(u) = &self.app_update else { return space().height(0).into() };
        container(
            row![
                text(format!("Inkreel {} is available (you have {}).", u.version, env!("CARGO_PKG_VERSION"))).size(15),
                space().width(Length::Fill),
                button("Download page").on_press(Message::OpenUrl(u.url.clone())).style(button::primary),
                button("Later").on_press(Message::DismissAppUpdate).style(button::secondary),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .padding([8, 20])
        .style(|t: &Theme| container::Style { background: Some(t.extended_palette().primary.weak.color.into()), ..Default::default() })
        .into()
    }
}

fn repo_prompt(s: &Session) -> Element<'_, Message> {
    let Some(repo) = s.pending_repos.first() else { return space().height(0).into() };
    let name = repo.name.clone().unwrap_or_default();
    let url = repo.index_url.clone().unwrap_or_default();
    container(
        row![
            column![
                text(format!("Add the Extension Repo \"{name}\" from your Backup?")).size(15),
                ui::muted(format!("{url} — Extensions are code from the internet; only add Repos you trust.")),
            ]
            .spacing(2)
            .width(Length::Fill),
            button("Add").on_press(Message::AcceptRepo(true)).style(button::primary),
            button("Skip").on_press(Message::AcceptRepo(false)).style(button::secondary),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .padding([10, 16])
    .style(|theme: &Theme| container::Style {
        background: Some(theme.extended_palette().primary.weak.color.scale_alpha(0.25).into()),
        ..Default::default()
    })
    .into()
}

impl Session {
    pub fn reload_library(&mut self) {
        self.library = self.store.library().unwrap_or_default();
        self.categories = self.store.categories().unwrap_or_default();
    }

    pub fn cover(&self, key: CoverKey) -> Option<&CoverState> {
        self.covers.get(&key)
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
