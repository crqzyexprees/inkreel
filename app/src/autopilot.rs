//! Developer autopilot: drive the app from a script and take screenshots, for end-to-end checks
//! without touching the real mouse/keyboard. Enabled only with `INKREEL_AUTOPILOT=<script>`.
//!
//! Script lines (blank lines and `#` comments ignored):
//!   create <name> [backup-path | pin=<digits>]   create a Profile (restoring a Backup, or with a PIN)
//!   waitfor question              until "Use your phone's source settings?" shows (or the Profile opened)
//!   phone-settings yes|no         answer it, and wait until the Profile opens
//!   sync-folder <path> / sync-key <key>|new / sync-now   Settings → Sync
//!   phone off|serve|dav|new-password   Settings → Sync → Phone (Komikku)
//!   restore <backup-path>         Settings → Restore into the open Profile, and wait for it
//!   profile <name>                open a Profile
//!   theme dark|book               Settings → Appearance → Theme, for the open Profile
//!   wait <seconds>
//!   waitfor runner|update|chapter|pages
//!   nav home|library|local|browse|extensions|stats|settings
//!   open <title substring>        open a Library manga
//!   open-now <title substring>    the same from any screen, without waiting for its chapters
//!   read                          Continue reading
//!   key <name>                    tap a key in the reader (right, left, down, space, f, escape…)
//!   keydown|keyup <name>          hold / release a key (smooth scrolling)
//!   bookmark                      toggle a bookmark on the current page
//!   rail <pages> / rail-release   drag the page rail to a position (in pages) / let go
//!   width <percent>               page width in the scrolling modes
//!   chapter-rail <i> / chapter-rail-release   drag the chapter rail / let go (opens it)
//!   mode <ltr|rtl|vertical|webtoon|continuous>   switch the reader's Reading Mode
//!   download next5|unread|all|delete             bulk Downloads on the open manga
//!   set <key>=<value>             write a Profile setting
//!   accept-repo                   accept the first pending Extension Repo prompt
//!   update                        run a Library Update and wait for it
//!   add-repo <url>
//!   install <extension name>
//!   source <name>                 open a Source in Browse
//!   search <query>
//!   waitfor browse|settings        a Browse list / Source settings finished loading
//!   source-settings [name]         open a Source's settings (default: the open Browse Source)
//!   pref <title>=<value>           change a setting: on/off, a list entry, entries joined by ",", text
//!   back                           leave Source settings
//!   settings-scroll end|top|<0–1>  scroll Source settings (or Settings) to the bottom / top / a fraction
//!   filters                        show / hide Browse's filter panel
//!   expand <group>                 open a filter group
//!   filter <name>[/<child>]=<value>  on/off, include/exclude/ignore, a Select entry, a Sort entry[:asc], text
//!   filter-apply / filter-reset
//!   save-search <name>            Filters panel: Save under <name> (answers "Replace?" with yes)
//!   saved-name-open               press Save and leave the name box open
//!   saved-name <text> / saved-cancel   type into the open name box and submit it / press Cancel
//!   saved-search <name>           run a saved search
//!   saved-rename <name>=<new> / saved-delete <name>   through a saved search's right-click menu
//!   similar open|close|refresh|log   a manga's page: the Similar titles section
//!   similar open-source <n> / similar open-anilist <n>   open the n-th manga "On this Source" /
//!                                 search every Source for the n-th title AniList's readers liked
//!   library-toggle                a manga's page: put it in the Library / take it out
//!   merge open                    a manga's page: Merge (or "Add a Source" on a merged manga's)
//!   waitfor merge                 until every Source answered that search
//!   merge pick <source name> / merge yes|cancel   click that Source's first result; answer the question
//!   merge panel                   show / hide a merged manga's Sources
//!   merge up|down|info|remove|open-source <n>   Source <n> (from 1); remove answers its question with yes
//!   merge updates <n>=on|off / merge mode <0-3> / merge unmerge / merge log
//!   author                        a manga's page: click the first name under the title (Search all)
//!   waitfor similar               until the Similar titles rows have their answers
//!   feed open|sources|refresh     Browse: show the Feed page / the Source list / load every row again
//!   feed add <source>[=<saved search>]   add that Source's Latest list, or one of its saved searches
//!   feed add-open / feed add-source <source>   the Add Feed panel, left open
//!   feed up|down|ask-remove|remove|title|manga <n>   row <n> (from 1): move, "Remove?", remove, open its
//!                                 listing, open its first manga
//!   feed log                      write every row's state to the log
//!   log-saved                     write this Source's saved searches, query, filters set, results tab,
//!                                 note and name box to the log
//!   log-results                    write the first Browse results to the log
//!   restart-runner                 stop the runner and start it again
//!   ext-settings <extension name>  open an installed Extension's Source settings
//!   nsfw on|off                    show / hide 18+ Extensions and Sources
//!   chapter-bookmark <i> / mark-previous <i>   on a manga's page (chapters newest first)
//!   edit-info open|save|cancel|discard|reset-all   the Edit info form on a manga's page
//!   edit-info <title|author|artist|status|tags|description|cover>=<value>   fill in a field (status: 1–6;
//!                                 cover: a file path or a web address), or reset it with an empty value
//!   web                           a manga's page → Open in browser
//!   chapters panel|flip|clear|sort <source|number|date|name>|filter <unread|downloaded|bookmarked>|scanlator <name>=on|off
//!   library-filter <unread|started|downloaded|bookmarked|completed|clear>   cycle one (ignored → ✓ → ✕)
//!   library-sort <title|lastread|unread|added> / library-category <name|all>
//!   failures / retry-failed      open "Failing to update" / press its "Retry failed"
//!   waitfor checks               until no Library Update is running (any kind, e.g. after an install)
//!   downloads pause|resume       the Download queue's Pause / Resume
//!   log-state                    write Library Update failures, unchecked manga, the Download queue and
//!                                the Library's category/sort to the log
//!   category add <name> | rename <name>=<new> | rename-start <name> | up|down|delete <name>   (in Settings)
//!   search-all <query>            Browse's "Search all sources"
//!   open-result <n>
//!   shot <path.png>              screenshot, taken from a frame drawn after the last change
//!   waitfor novel                 until the opened EPUB novel is showing (or failed)
//!   novel <action>                a novel reader action: toc, toc-go:<n>, settings, set:<key>=<value>,
//!                                 key:<ArrowLeft|ArrowRight|PageDown|Space|Escape…>, panels-close, info
//!   novel-shot <path.png>         picture of the novel reader's page (its own window isn't ours to capture)
//!   local-add <path> / local-series <name>|- / local-read <title>   Local Library: add, open a folder, read
//!   local-view list|grid / local-cover <title>|-   folder page layout / make a file the folder cover (- = reset)
//!   novel-close                   close the novel and wait until it has saved
//!   quit

use std::{collections::VecDeque, path::PathBuf, time::Instant};

use iced::{Task, keyboard, window};

use crate::{
    app::{App, Message, RunnerState, Screen, Tab},
    screens::{browse, extensions, library, manga, profiles, reader},
};

pub struct Autopilot {
    steps: VecDeque<String>,
    waiting: Option<(Wait, Instant)>,
    /// When something last changed what's on screen (any message but animation frames and
    /// the autopilot's own bookkeeping). A screenshot is only good if drawn after this.
    last_change: Instant,
    /// The last animation frame (these move things too, see `PendingShot`).
    last_anim: Instant,
    shot: Option<PendingShot>,
}

/// A screenshot waiting for a clean frame.
///
/// iced's `window::screenshot` doesn't draw: it re-renders the layers the window last drew,
/// and those only hold *weak* references to their text. Any message rebuilds the UI, and a
/// rebuild that changes a text's content or bounds (a new screen, a toast or status line
/// appearing, an animation moving it) replaces that text, so a capture after it shows the
/// older frame with that text missing. So a shot waits for a frame drawn after the last
/// change and after animations stop (up to `ANIM_PATIENCE`: a held key glides for as long
/// as it's held), and is retaken if anything changed between that frame and the capture.
struct PendingShot {
    path: PathBuf,
    since: Instant,
    /// The frame the requested capture will show.
    requested: Option<Instant>,
    retakes: u32,
}

/// Give up waiting for a frame after the last change after this long (a hidden window may
/// never redraw).
const SHOT_PATIENCE: std::time::Duration = std::time::Duration::from_secs(10);
/// Stop waiting for animations to end after this long (anything that animates longer, like
/// the reader's glide while a key is held, is shot mid-move).
const ANIM_PATIENCE: std::time::Duration = std::time::Duration::from_secs(1);
const SHOT_RETAKES: u32 = 20;

enum Wait {
    Until(Instant),
    Runner,
    Update,
    Chapter,
    Pages,
    Downloads,
    Browse,
    /// Every Feed row has its answer.
    Feed,
    /// A manga's Similar titles rows have their answers.
    Similar,
    /// A Search all (from a manga's page) has every Source's answer.
    Merge,
    Settings,
    Screenshot,
    /// The novel reader has the book on screen (or gave up).
    Novel,
    /// The novel reader finished a developer action.
    NovelDev,
    /// The novel reader has closed.
    NovelClosed,
    /// "Use your phone's source settings?" is showing, or the new Profile opened without it.
    Question,
    /// Settings → Restore finished.
    Restored,
    /// A Profile is open.
    Opened,
    /// No Library Update running.
    Checks,
    Offer,
    Installed,
}

impl Autopilot {
    pub fn from_env() -> Option<Self> {
        let path = std::env::var_os("INKREEL_AUTOPILOT")?;
        let text = std::fs::read_to_string(path).ok()?;
        let steps = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(String::from).collect();
        let now = Instant::now();
        Some(Self { steps, waiting: None, last_change: now, last_anim: now, shot: None })
    }

    /// Note that something on screen may have changed.
    pub fn changed(&mut self) {
        self.last_change = Instant::now();
    }

    /// Note an animation frame.
    pub fn animated(&mut self) {
        self.last_anim = Instant::now();
    }

    /// Whether the frame drawn `at` shows the screen as it is now. Once the shot has waited
    /// `ANIM_PATIENCE`, animation frames no longer count, and if the app is still animating
    /// (`moving`: the screen changes every frame, like a glide) any frame will do.
    fn shows_now(&self, at: Instant, waited: std::time::Duration, moving: bool) -> bool {
        let patient = waited >= ANIM_PATIENCE;
        (patient && moving) || (at > self.last_change && (at > self.last_anim || patient))
    }

    /// The pending shot's frame (if requested) and how long it has waited.
    fn shot_timing(&self) -> Option<(Option<Instant>, std::time::Duration)> {
        self.shot.as_ref().map(|s| (s.requested, s.since.elapsed()))
    }

    /// Frames are only needed while a screenshot waits for one.
    pub fn wants_frames(&self) -> bool {
        self.shot.is_some()
    }
}

/// Whether a message may change what's on screen, other than an animation frame.
pub fn changes_view(message: &Message) -> bool {
    !matches!(message, Message::Frame | Message::Autopilot(_) | Message::Modifiers(_))
        && !matches!(message, Message::Event(iced::Event::Mouse(iced::mouse::Event::CursorMoved { .. }), _))
}

#[derive(Clone, Debug)]
pub enum Msg {
    Step,
    /// A frame was drawn (at this time).
    Drawn(Instant),
    Shot(window::Screenshot),
    Saved(PathBuf, Result<(), String>),
}

impl App {
    pub fn update_autopilot(&mut self, msg: Msg) -> Task<Message> {
        let moving = self.animating(iced::time::Instant::now());
        let Some(ap) = &mut self.autopilot else { return Task::none() };
        match msg {
            Msg::Step => self.autopilot_step(),
            Msg::Drawn(at) => {
                let Some((None, waited)) = ap.shot_timing() else { return Task::none() };
                let fresh = ap.shows_now(at, waited, moving);
                if !fresh && waited < SHOT_PATIENCE {
                    return Task::none();
                }
                if !fresh {
                    tracing::warn!("autopilot: the screen didn't settle within {SHOT_PATIENCE:?}; this shot may be stale or miss text");
                }
                let (Some(id), Some(shot)) = (self.window_id, &mut ap.shot) else { return Task::none() };
                shot.requested = Some(at);
                window::screenshot(id).map(|s| Message::Autopilot(Msg::Shot(s)))
            }
            Msg::Shot(img) => {
                let Some((requested, waited)) = ap.shot_timing() else { return Task::none() };
                // Something changed between the frame and the capture: the capture may show
                // the old frame with its text gone. Take it again from the next frame.
                let changed = requested.is_none_or(|frame| !ap.shows_now(frame, waited, moving));
                let Some(shot) = &mut ap.shot else { return Task::none() };
                shot.requested = None;
                if changed && shot.retakes < SHOT_RETAKES && waited < SHOT_PATIENCE {
                    shot.retakes += 1;
                    tracing::debug!("autopilot: screen changed during the shot, retaking");
                    return Task::none();
                }
                let Some(shot) = ap.shot.take() else { return Task::none() };
                let retakes = if shot.retakes > 0 { format!(", {} retakes", shot.retakes) } else { String::new() };
                tracing::info!("autopilot: captured {} after {} ms{retakes}", shot.path.display(), shot.since.elapsed().as_millis());
                // PNG encoding takes ~100 ms in a debug build: not on the UI thread. The script
                // carries on once it's written (Saved).
                let path = shot.path;
                Task::perform(
                    async move {
                        let p = path.clone();
                        let r = tokio::task::spawn_blocking(move || {
                            image::save_buffer(&p, &img.rgba, img.size.width, img.size.height, image::ColorType::Rgba8).map_err(|e| e.to_string())
                        })
                        .await
                        .map_err(|e| e.to_string())
                        .flatten();
                        (path, r)
                    },
                    |(path, r)| Message::Autopilot(Msg::Saved(path, r)),
                )
            }
            Msg::Saved(path, r) => {
                match r {
                    Ok(()) => tracing::info!("autopilot: saved {}", path.display()),
                    Err(e) => tracing::warn!("autopilot: couldn't save {}: {e}", path.display()),
                }
                ap.waiting = None;
                Task::none()
            }
        }
    }

    fn autopilot_step(&mut self) -> Task<Message> {
        let Some(ap) = &mut self.autopilot else { return Task::none() };
        if let Some((wait, since)) = &ap.waiting {
            let timed_out = since.elapsed().as_secs() > 240;
            let done = match wait {
                Wait::Until(t) => Instant::now() >= *t,
                Wait::Runner => self.session.as_ref().is_some_and(|s| !matches!(s.runner_state, RunnerState::Starting)),
                Wait::Update => self.session.as_ref().is_some_and(|s| s.update.progress.is_none() && s.update.ran_this_launch),
                Wait::Chapter => matches!(&self.screen, Screen::Manga(m) if !m.loading),
                Wait::Pages if self.session.as_ref().is_some_and(|s| s.novel.is_some()) || matches!(self.screen, Screen::Novel(_)) => true,
                Wait::Novel => {
                    self.session.as_ref().is_some_and(|s| s.novel.as_ref().is_some_and(|n| n.shown))
                        || matches!(&self.screen, Screen::Novel(n) if n.error.is_some())
                }
                Wait::NovelDev => !self.session.as_ref().is_some_and(|s| s.novel.as_ref().is_some_and(|n| n.dev_pending)),
                Wait::NovelClosed => !self.session.as_ref().is_some_and(|s| s.novel.is_some()),
                Wait::Pages => matches!(&self.screen, Screen::Reader(r) if !r.loading
                    && (r.error.is_some() || r.slots.get(r.current).is_some_and(|s| !matches!(s, reader::Slot::Pending | reader::Slot::Loading)))),
                Wait::Downloads => self.session.as_ref().is_some_and(|s| !s.downloads.is_busy()),
                Wait::Browse => matches!(&self.screen, Screen::Browse(b) if !b.loading && (b.source.is_none() || b.filters.is_some() || b.filter_error.is_some() || !b.results.is_empty() || b.error.is_some())),
                Wait::Similar => !matches!(&self.screen, Screen::Manga(m) if m.similar.waiting()),
                Wait::Merge => !matches!(&self.screen, Screen::Browse(b) if b.global.as_ref().is_some_and(|g| g.waiting() > 0)),
                Wait::Feed => self.session.as_ref().is_some_and(|s| s.sources_loaded && s.feed.waiting() == 0),
                Wait::Settings => matches!(&self.screen, Screen::SourceSettings(st) if !st.loading && !st.saving),
                Wait::Screenshot => false,
                Wait::Question => {
                    matches!(&self.screen, Screen::Profiles(profiles::State::PhoneSettings { busy: false, .. }))
                        || self.session.is_some()
                }
                Wait::Opened => self.session.is_some(),
                Wait::Offer => self.session.as_ref().is_some_and(|s| s.install_offer.as_ref().is_none_or(|o| o.ready())),
                Wait::Installed => self.session.as_ref().is_some_and(|s| s.installing.is_none()),
                Wait::Checks => self.session.as_ref().is_some_and(|s| s.update.progress.is_none()),
                Wait::Restored =>!matches!(&self.screen, Screen::Settings(st) if st.busy.is_some()),
            };
            if !done && !timed_out {
                let secs = since.elapsed().as_secs();
                if secs > 0 && secs % 5 == 0 && since.elapsed().subsec_millis() < 300 {
                    let screen = match &self.screen {
                        Screen::Reader(r) => format!(
                            "reader loading={} error={:?} current={} slot={:?}",
                            r.loading,
                            r.error,
                            r.current,
                            r.slots.get(r.current).map(|s| match s {
                                reader::Slot::Pending => "pending",
                                reader::Slot::Loading => "loading",
                                reader::Slot::Ready(_) => "ready",
                                reader::Slot::Evicted { .. } => "evicted",
                                reader::Slot::Failed(_) => "failed",
                            })
                        ),
                        _ => "not in the reader".into(),
                    };
                    tracing::info!("autopilot: still waiting ({secs}s): {screen}");
                }
                return Task::none();
            }
            if timed_out {
                tracing::warn!("autopilot: wait timed out");
            }
            ap.waiting = None;
        }
        let Some(line) = ap.steps.pop_front() else { return Task::none() };
        // The Sync key is a secret: not in the log.
        match line.split_once(' ') {
            Some(("sync-key", _)) => tracing::info!("autopilot: sync-key …"),
            _ => tracing::info!("autopilot: {line}"),
        }
        ap.changed();
        let (cmd, arg) = line.split_once(' ').map(|(c, a)| (c, a.trim().to_owned())).unwrap_or((line.as_str(), String::new()));
        let wait = |w: Wait| Some((w, Instant::now()));
        match cmd {
            "wait" => {
                let secs: f32 = arg.parse().unwrap_or(1.0);
                ap.waiting = wait(Wait::Until(Instant::now() + std::time::Duration::from_secs_f32(secs)));
                Task::none()
            }
            "waitfor" => {
                ap.waiting = wait(match arg.as_str() {
                    "runner" => Wait::Runner,
                    "update" => Wait::Update,
                    "chapter" => Wait::Chapter,
                    "downloads" => Wait::Downloads,
                    "browse" => Wait::Browse,
                    "feed" => Wait::Feed,
                    "similar" => Wait::Similar,
                    "merge" => Wait::Merge,
                    "settings" => Wait::Settings,
                    "novel" => Wait::Novel,
                    "question" => Wait::Question,
                    "checks" => Wait::Checks,
                    "offer" => Wait::Offer,
                    "installed" => Wait::Installed,
                    _ => Wait::Pages,
                });
                Task::none()
            }
            // Taken from the next frame drawn after the last change (see `PendingShot`).
            "shot" => {
                ap.waiting = wait(Wait::Screenshot);
                ap.shot = Some(PendingShot { path: PathBuf::from(arg), since: Instant::now(), requested: None, retakes: 0 });
                Task::none()
            }
            "novel" | "novel-shot" => {
                let Some(open) = self.session.as_mut().and_then(|s| s.novel.as_mut()) else {
                    tracing::warn!("autopilot: no novel open");
                    return Task::none();
                };
                open.dev_pending = true;
                open.send(if cmd == "novel" {
                    inkreel_core::novel::ToReader::Dev { action: arg }
                } else {
                    inkreel_core::novel::ToReader::Snapshot { path: arg }
                });
                ap_wait(self, Wait::NovelDev);
                Task::none()
            }
            "novel-close" => {
                ap_wait(self, Wait::NovelClosed);
                Task::done(Message::Novel(crate::novel::Msg::Close))
            }
            "quit" => {
                let Some(id) = self.window_id else { return iced::exit() };
                Task::done(Message::CloseRequested(id))
            }
            // `create <name> [<backup path> | pin=<digits>]`
            "create" => {
                let (name, rest) = match arg.split_once(' ') {
                    Some((n, r)) => (n.to_owned(), Some(r.trim())),
                    None => (arg.clone(), None),
                };
                let pin = rest.and_then(|r| r.strip_prefix("pin=")).unwrap_or_default().to_owned();
                let backup = rest.filter(|r| !r.starts_with("pin=")).map(PathBuf::from);
                self.screen = Screen::Profiles(profiles::State::Create {
                    name,
                    pin,
                    backup,
                    error: None,
                    busy: false,
                });
                self.update_profiles(profiles::Msg::Create)
            }
            "profile" => {
                let found = self.profiles.list().unwrap_or_default().into_iter().find(|p| p.name == arg);
                match found {
                    Some(p) => self.open_profile(p),
                    None => Task::none(),
                }
            }
            "switch" => Task::done(Message::SwitchProfile),
            // `theme dark|book`: what Settings → Appearance → Theme does.
            "theme" => Task::done(Message::SetTheme(crate::ui::ThemeKind::from_key(&arg))),
            // Answer "Use your phone's source settings?" (after `create <name> <backup>`).
            "phone-settings" => {
                if !matches!(&self.screen, Screen::Profiles(profiles::State::PhoneSettings { .. })) {
                    tracing::warn!("autopilot: no phone-settings question showing");
                }
                ap.waiting = wait(Wait::Opened);
                Task::done(Message::Profiles(profiles::Msg::UsePhoneSettings(matches!(arg.as_str(), "yes" | "on" | "true"))))
            }
            // Settings → Sync → Phone (Komikku).
            "phone" => {
                use crate::screens::settings::{Msg, PhoneMode};
                let msg = match arg.as_str() {
                    "serve" => Msg::PhoneMode(PhoneMode::Serve),
                    "dav" => Msg::PhoneMode(PhoneMode::Dav),
                    "new-password" => Msg::PhoneNewPassword,
                    _ => Msg::PhoneMode(PhoneMode::Off),
                };
                let nav = if matches!(self.screen, Screen::Settings(_)) { Task::none() } else { self.navigate(Tab::Settings) };
                let done = self.update_settings(msg);
                Task::batch([nav, done])
            }
            // Settings → Sync: `sync-folder <path>`, `sync-key <key>|new`, `sync-now`, `phone-go`.
            "sync-folder" | "sync-key" | "sync-now" | "phone-go" => {
                use crate::screens::settings::Msg;
                let msg = match (cmd, arg.as_str()) {
                    ("sync-folder", _) => Msg::SyncFolder(arg.clone()),
                    ("sync-key", "new") => Msg::SyncNewKey,
                    ("sync-key", _) => Msg::SyncKey(arg.clone()),
                    ("phone-go", _) => {
                        ap.waiting = wait(Wait::Restored);
                        Msg::PhoneConfirmGo
                    }
                    _ => {
                        ap.waiting = wait(Wait::Restored);
                        Msg::SyncNow
                    }
                };
                let nav = if matches!(self.screen, Screen::Settings(_)) { Task::none() } else { self.navigate(Tab::Settings) };
                let done = self.update_settings(msg);
                Task::batch([nav, done])
            }
            // Settings → Restore a Backup into the open Profile.
            "restore" => {
                ap.waiting = wait(Wait::Restored);
                let nav = self.navigate(Tab::Settings);
                let restore = self.update_settings(crate::screens::settings::Msg::RestorePicked(Some(arg.into())));
                Task::batch([nav, restore])
            }
            // `backup <file>`: Settings → Create Backup, without the file dialog.
            "backup" => {
                let saved = self.session.as_ref().map(|s| {
                    let bytes = crate::screens::settings::backup_bytes(&s.store)?;
                    std::fs::write(&arg, bytes).map_err(|e| e.to_string())
                });
                match saved {
                    Some(Ok(())) => tracing::info!("autopilot: Backup written to {arg}"),
                    Some(Err(e)) => tracing::warn!("autopilot: no Backup: {e}"),
                    None => tracing::warn!("autopilot: no Profile open"),
                }
                Task::none()
            }
            // Profile picker steps: add | new | back | return | select <name> | hidden
            // | unlock <pin>
            "picker" => {
                use crate::screens::profiles::Msg as P;
                let (verb, rest) = arg.split_once(' ').unwrap_or((arg.as_str(), ""));
                let id_of = |n: &str| self.profiles.list().unwrap_or_default().into_iter().find(|p| p.name == n).map(|p| p.id);
                let msgs: Vec<P> = match verb {
                    "add" => vec![P::Add],
                    "new" => vec![P::New],
                    "back" => vec![P::Back],
                    "return" => vec![P::Return],
                    "select" => id_of(rest).map(P::Select).into_iter().collect(),
                    "hidden" => vec![P::ShowUnlock],
                    "unlock" => vec![P::UnlockPin(rest.into()), P::UnlockSubmit],
                    _ => vec![],
                };
                Task::batch(msgs.into_iter().map(|m| Task::done(Message::Profiles(m))))
            }
            // Browse → search all sources for a title
            "gsearch" => Task::batch([
                Task::done(Message::Browse(crate::screens::browse::Msg::GlobalQuery(arg.clone()))),
                Task::done(Message::Browse(crate::screens::browse::Msg::GlobalSearch)),
            ]),
            // On a manga's page: open Migrate
            "migrate" => Task::done(Message::Manga(crate::screens::manga::Msg::Migrate)),
            // Migrate: pick the first result from the Source whose name contains <name>
            "migrate-pick" => {
                use crate::screens::search::Status;
                let q = arg.to_lowercase();
                let pick = match (&self.screen, &self.session) {
                    (Screen::Migrate(m), Some(s)) => m.search.rows.iter().find_map(|r| match &r.status {
                        Status::Done(list) if s.source_name(r.source).to_lowercase().contains(&q) => list.first().map(|x| x.id),
                        _ => None,
                    }),
                    _ => None,
                };
                pick.map_or_else(Task::none, |id| Task::done(Message::Migrate(crate::screens::migrate::Msg::Pick(id))))
            }
            "migrate-go" => Task::done(Message::Migrate(crate::screens::migrate::Msg::Go(arg != "copy"))),
            "nav" => {
                let tab = match arg.as_str() {
                    "home" => Tab::Home,
                    "browse" => Tab::Browse,
                    "extensions" => Tab::Extensions,
                    "stats" => Tab::Stats,
                    "local" => Tab::Local,
                    "settings" => Tab::Settings,
                    "history" => Tab::History,
                    "downloads" => Tab::Downloads,
                    _ => Tab::Library,
                };
                self.leave_for(tab)
            }
            "open" => {
                let q = arg.to_lowercase();
                let id = self.session.as_ref().and_then(|s| s.library.iter().find(|m| m.title.to_lowercase().contains(&q)).map(|m| m.id));
                match id {
                    Some(id) => {
                        ap_wait(self, Wait::Chapter);
                        self.update_library(library::Msg::Open(id))
                    }
                    None => Task::none(),
                }
            }
            // As `open`, from any screen and without waiting for its chapters (to act on the
            // page while Sources are still starting).
            "open-now" => {
                let q = arg.to_lowercase();
                let id = self.session.as_ref().and_then(|s| s.library.iter().find(|m| m.title.to_lowercase().contains(&q)).map(|m| m.id));
                match id {
                    Some(id) => self.open_manga(id, None),
                    None => Task::none(),
                }
            }
            "read" => {
                ap_wait(self, Wait::Pages);
                self.update_manga(manga::Msg::Continue)
            }
            "key" | "keydown" | "keyup" => {
                use keyboard::key::Named;
                let key = match arg.as_str() {
                    "right" => keyboard::Key::Named(Named::ArrowRight),
                    "left" => keyboard::Key::Named(Named::ArrowLeft),
                    "down" => keyboard::Key::Named(Named::ArrowDown),
                    "up" => keyboard::Key::Named(Named::ArrowUp),
                    "space" => keyboard::Key::Named(Named::Space),
                    "pagedown" => keyboard::Key::Named(Named::PageDown),
                    "escape" => keyboard::Key::Named(Named::Escape),
                    "end" => keyboard::Key::Named(Named::End),
                    other => keyboard::Key::Character(other.into()),
                };
                match cmd {
                    "keyup" => self.update_reader(reader::Msg::KeyUp(key)),
                    "keydown" => self.update_reader(reader::Msg::Key(key, keyboard::Modifiers::default())),
                    // A tap: press and release.
                    _ => {
                        let press = self.update_reader(reader::Msg::Key(key.clone(), keyboard::Modifiers::default()));
                        Task::batch([press, self.update_reader(reader::Msg::KeyUp(key))])
                    }
                }
            }
            // Paged zoom, like moving the slider and letting go.
            "zoom" => {
                let pct = arg.parse().unwrap_or(100.0);
                let t = self.update_reader(reader::Msg::Zoom(pct));
                Task::batch([t, self.update_reader(reader::Msg::WidthDone)])
            }
            "bookmark" => {
                ap_wait(self, Wait::Pages);
                self.update_reader(reader::Msg::ToggleBookmark)
            }
            // Drag the page rail to a position in pages, then let go.
            "rail" => {
                ap_wait(self, Wait::Pages);
                let v: f32 = arg.parse().unwrap_or(0.0);
                let hover = self.update_reader(reader::Msg::RailHover(true));
                let drag = self.update_reader(reader::Msg::Rail(v));
                Task::batch([hover, drag])
            }
            "rail-release" => {
                let done = self.update_reader(reader::Msg::RailDone);
                Task::batch([done, self.update_reader(reader::Msg::RailHover(false))])
            }
            // Drag the chapter rail to a chapter (reading-order index) / let go to open it.
            "chapter-rail" => {
                ap_wait(self, Wait::Pages);
                let i: usize = arg.parse().unwrap_or(0);
                let hover = self.update_reader(reader::Msg::ChapterHover(true));
                Task::batch([hover, self.update_reader(reader::Msg::ChapterRail(i))])
            }
            "chapter-rail-release" => {
                let hover = self.update_reader(reader::Msg::ChapterHover(false));
                Task::batch([hover, self.update_reader(reader::Msg::ChapterRailDone)])
            }
            "width" => {
                ap_wait(self, Wait::Pages);
                let pct: f32 = arg.parse().unwrap_or(100.0);
                let w = self.update_reader(reader::Msg::Width(pct));
                Task::batch([w, self.update_reader(reader::Msg::WidthDone)])
            }
            "mode" => match crate::mode::ReadingMode::from_key(&arg) {
                Some(m) => {
                    ap_wait(self, Wait::Pages);
                    self.update_reader(reader::Msg::Mode(m))
                }
                None => Task::none(),
            },
            "download" => {
                let b = match arg.as_str() {
                    "all" => manga::Bulk::All,
                    "unread" => manga::Bulk::AllUnread,
                    "delete" => manga::Bulk::DeleteAll,
                    _ => manga::Bulk::NextUnread5,
                };
                self.update_manga(manga::Msg::Bulk(b))
            }
            // hide: hide the open Profile (it must have a PIN)
            "hide" => {
                if let Some(s) = &mut self.session {
                    if self.profiles.set_hidden(s.profile.id, true).is_ok() {
                        s.profile.hidden = true;
                    }
                }
                Task::none()
            }
            "set" => {
                if let (Some((k, v)), Some(s)) = (arg.split_once('='), &self.session) {
                    let _ = s.store.set_setting(k.trim(), v.trim());
                }
                Task::none()
            }
            "local-add" => {
                if !matches!(self.screen, Screen::Local(_)) {
                    let _ = self.navigate(Tab::Local);
                }
                self.update_local(crate::screens::local::Msg::Picked(vec![PathBuf::from(arg)]))
            }
            "local-series" => self.update_local(crate::screens::local::Msg::Series((arg != "-").then_some(arg))),
            "local-read" => {
                let q = arg.to_lowercase();
                let id = match &self.screen {
                    Screen::Local(st) => st.items.iter().find(|i| i.title.to_lowercase().contains(&q)).map(|i| i.id),
                    _ => None,
                };
                match id {
                    Some(id) => {
                        ap_wait(self, Wait::Pages);
                        self.update_local(crate::screens::local::Msg::Read(id))
                    }
                    None => Task::none(),
                }
            }
            "local-view" => {
                let v = crate::screens::local::View::from_key(&arg).unwrap_or_default();
                self.update_local(crate::screens::local::Msg::View(v))
            }
            "local-cover" => {
                // `local-cover <title substring>` makes that file its folder's cover; `local-cover -`
                // with a folder open resets it.
                let q = arg.to_lowercase();
                let msg = match &self.screen {
                    Screen::Local(st) if arg == "-" => st.series.clone().map(|sr| crate::screens::local::Msg::SetCover(sr, None)),
                    Screen::Local(st) => st
                        .items
                        .iter()
                        .find(|i| i.title.to_lowercase().contains(&q))
                        .map(|i| crate::screens::local::Msg::SetCover(i.series.clone(), Some(i.fingerprint.clone()))),
                    _ => None,
                };
                msg.map(|m| self.update_local(m)).unwrap_or_else(Task::none)
            }
            "accept-repo" => Task::done(Message::AcceptRepo(true)),
            "update" => {
                ap_wait(self, Wait::Update);
                if let Some(s) = &mut self.session {
                    s.update.ran_this_launch = true;
                }
                self.start_library_update()
            }
            // `ask-repo <url>` stops at the question; `add-repo <url>` answers it too.
            "add-repo" | "ask-repo" => {
                if let Screen::Extensions(state) = &mut self.screen {
                    state.repo_input = arg;
                }
                let _ = self.update_extensions(extensions::Msg::AddRepo);
                if cmd == "ask-repo" { Task::none() } else { self.update_extensions(extensions::Msg::ConfirmRepo(true)) }
            }
            // The bar after a Restore: `waitfor offer`, then `install-all yes|no|stop`
            // (`waitfor installed`). `include-settings on|off`: the tick box under Backups.
            "install-all" => self.update_install_all(match arg.as_str() {
                "stop" => crate::install_all::Msg::Stop,
                "no" => crate::install_all::Msg::Later,
                _ => crate::install_all::Msg::Install,
            }),
            "include-settings" => self.update_settings(crate::screens::settings::Msg::SourceSettings(arg == "on")),
            "install" => {
                let pkg = match &self.screen {
                    Screen::Extensions(state) => state.extensions.iter().find(|e| e.name == arg).map(|e| e.pkg_name.clone()),
                    _ => None,
                };
                match pkg {
                    Some(p) => self.update_extensions(extensions::Msg::Install(p)),
                    None => {
                        tracing::warn!("autopilot: extension {arg} not listed");
                        Task::none()
                    }
                }
            }
            "source" => {
                let id = self.session.as_ref().and_then(|s| {
                    s.sources
                        .iter()
                        .find(|x| x.display_name == arg)
                        .or_else(|| s.sources.iter().find(|x| x.name == arg && x.lang == s.source_lang))
                        .or_else(|| s.sources.iter().find(|x| x.name == arg))
                        .map(|x| x.id)
                });
                match id {
                    Some(id) => self.update_browse(browse::Msg::PickSource(id)),
                    None => Task::none(),
                }
            }
            "source-settings" => {
                let id = match (&self.screen, &self.session) {
                    (Screen::Browse(b), _) if arg.is_empty() => b.source,
                    (_, Some(s)) => s
                        .sources
                        .iter()
                        .find(|x| x.display_name == arg)
                        .or_else(|| s.sources.iter().find(|x| x.name == arg && x.lang == s.source_lang))
                        .or_else(|| s.sources.iter().find(|x| x.name == arg))
                        .map(|x| x.id),
                    _ => None,
                };
                ap_wait(self, Wait::Settings);
                id.map_or_else(Task::none, |id| self.update_browse(browse::Msg::Settings(id)))
            }
            "pref" => {
                use inkreel_runner::{PrefChange, PrefKind};
                let (title, value) = arg.split_once('=').map(|(a, b)| (a.trim().to_lowercase(), b.trim().to_owned())).unwrap_or_default();
                let on = matches!(value.as_str(), "on" | "true" | "yes");
                let label_values = |entries: &[String], values: &[String]| -> Vec<String> {
                    let wanted: Vec<String> = value.split(',').map(|v| v.trim().to_lowercase()).filter(|v| !v.is_empty()).collect();
                    entries.iter().zip(values).filter(|(e, _)| wanted.contains(&e.to_lowercase())).map(|(_, v)| v.clone()).collect()
                };
                let change = match &self.screen {
                    Screen::SourceSettings(st) => st.prefs.iter().find(|p| p.title.to_lowercase().contains(&title)).and_then(|p| {
                        Some((p.position, match &p.kind {
                            PrefKind::Switch(_) => PrefChange::Switch(on),
                            PrefKind::CheckBox(_) => PrefChange::CheckBox(on),
                            PrefKind::Text { .. } => PrefChange::Text(value.clone()),
                            PrefKind::List { entries, values, .. } => PrefChange::List(label_values(entries, values).into_iter().next()?),
                            PrefKind::MultiSelect { entries, values, .. } => PrefChange::MultiSelect(label_values(entries, values)),
                        }))
                    }),
                    _ => None,
                };
                match change {
                    Some((pos, c)) => {
                        ap_wait(self, Wait::Settings);
                        self.update_source_settings(crate::screens::source_settings::Msg::Set(pos, c))
                    }
                    None => {
                        tracing::warn!("autopilot: no setting matches {arg}");
                        Task::none()
                    }
                }
            }
            "back" => match &self.screen {
                Screen::SourceSettings(st) => {
                    if matches!(*st.back, Screen::Browse(_)) {
                        ap_wait(self, Wait::Browse);
                    }
                    self.update_source_settings(crate::screens::source_settings::Msg::Back)
                }
                Screen::Manga(_) => self.update_manga(manga::Msg::Back),
                Screen::Reader(_) => self.update_reader(reader::Msg::Back),
                // A Search all run from a manga's page → that page.
                Screen::Browse(b) if b.global_back.is_some() => self.update_browse(browse::Msg::CloseGlobal),
                // A Source's page → the Source list (or the Feed).
                Screen::Browse(_) => self.update_browse(browse::Msg::Sources),
                _ => Task::none(),
            },
            "ext-settings" => {
                let pkg = match &self.screen {
                    Screen::Extensions(state) => state.extensions.iter().find(|e| e.name == arg).map(|e| e.pkg_name.clone()),
                    _ => None,
                };
                ap_wait(self, Wait::Settings);
                pkg.map_or_else(Task::none, |p| self.update_extensions(extensions::Msg::Settings(p)))
            }
            "nsfw" => self.update_extensions(extensions::Msg::ShowNsfw(arg == "on")),
            // In Settings: category add <name> | rename <name>=<new> | up <name> | down <name> | delete <name>
            "category" => {
                use crate::screens::settings::Msg as S;
                let (op, rest) = arg.split_once(' ').unwrap_or((arg.as_str(), ""));
                let find = |name: &str| {
                    self.session.as_ref().and_then(|s| s.categories.iter().find(|c| c.name.trim() == name.trim()).map(|c| c.id))
                };
                match (op, rest.split_once('=')) {
                    ("add", _) => {
                        let _ = self.update_settings(S::NewCategory(rest.to_owned()));
                        self.update_settings(S::AddCategory)
                    }
                    ("rename", Some((old, new))) => match find(old) {
                        Some(id) => {
                            let _ = self.update_settings(S::RenameCategory(id));
                            let _ = self.update_settings(S::CategoryName(new.to_owned()));
                            self.update_settings(S::SaveCategoryName)
                        }
                        None => Task::none(),
                    },
                    ("rename-start", _) => match find(rest) {
                        Some(id) => self.update_settings(S::RenameCategory(id)),
                        None => Task::none(),
                    },
                    ("up" | "down" | "delete" | "hide" | "show", _) => match find(rest) {
                        Some(id) if op == "hide" || op == "show" => self.update_settings(S::HideCategory(id, op == "hide")),
                        Some(id) if op == "delete" => self.update_settings(S::DeleteCategory(id)),
                        Some(id) => self.update_settings(S::MoveCategory(id, if op == "up" { -1 } else { 1 })),
                        None => Task::none(),
                    },
                    _ => Task::none(),
                }
            }
            // On a manga's page: chapter <i> (newest first) — bookmark it / mark the ones before it read.
            "chapter-bookmark" | "mark-previous" => {
                let i: usize = arg.parse().unwrap_or(0);
                let found = match &self.screen {
                    Screen::Manga(m) => m.chapters.get(i).map(|c| (c.id, c.bookmark)),
                    _ => None,
                };
                match (found, cmd) {
                    (Some((id, on)), "chapter-bookmark") => self.update_manga(manga::Msg::Bookmark(id, !on)),
                    (Some((id, _)), _) => self.update_manga(manga::Msg::MarkPreviousRead(id)),
                    _ => Task::none(),
                }
            }
            "web" => self.update_manga(manga::Msg::OpenWeb),
            // On a manga's page: chapters panel | flip | sort <source|number|date|name>
            //   | filter <unread|downloaded|bookmarked> | clear | scanlator <name>=on|off
            "chapters" => {
                use inkreel_core::{ChapterFilter, ChapterSort};
                let (op, rest) = arg.split_once(' ').unwrap_or((arg.as_str(), ""));
                let msg = match op {
                    "panel" => Some(manga::Msg::ShowChapterFilters),
                    "flip" => Some(manga::Msg::FlipOrder),
                    "clear" => Some(manga::Msg::ClearChapterFilters),
                    "sort" => match rest {
                        "number" => Some(ChapterSort::Number),
                        "date" => Some(ChapterSort::UploadDate),
                        "name" => Some(ChapterSort::Name),
                        _ => Some(ChapterSort::Source),
                    }
                    .map(manga::Msg::SortBy),
                    "filter" => ChapterFilter::ALL
                        .into_iter()
                        .find(|f| f.label().eq_ignore_ascii_case(rest))
                        .map(manga::Msg::ChapterFilter),
                    "scanlator" => rest.split_once('=').map(|(n, v)| manga::Msg::Scanlator(n.to_owned(), v == "on")),
                    _ => None,
                };
                match msg {
                    Some(m) => self.update_manga(m),
                    None => Task::none(),
                }
            }
            "edit-info" => {
                use crate::screens::edit_info::{Field, Msg as E, StatusChoice};
                use iced::widget::text_editor::{Action, Edit};
                match arg.split_once('=') {
                    None => match arg.as_str() {
                        "open" => self.update_manga(crate::screens::manga::Msg::EditInfo),
                        "save" => self.update_edit_info(E::Save),
                        "cancel" => self.update_edit_info(E::Cancel),
                        "discard" => self.update_edit_info(E::Discard),
                        _ => self.update_edit_info(E::ResetAll),
                    },
                    Some((field, v)) => {
                        let v = v.to_owned();
                        let reset = Field::ALL.into_iter().find(|f| v.is_empty() && format!("{f:?}").eq_ignore_ascii_case(field));
                        match (reset, field) {
                            (Some(f), _) => self.update_edit_info(E::Reset(f)),
                            (_, "title") => self.update_edit_info(E::Title(v)),
                            (_, "author") => self.update_edit_info(E::Author(v)),
                            (_, "artist") => self.update_edit_info(E::Artist(v)),
                            (_, "status") => self.update_edit_info(E::Status(StatusChoice(v.parse().unwrap_or(1)))),
                            (_, "tags") => {
                                let _ = self.update_edit_info(E::NewTag(v));
                                self.update_edit_info(E::AddTag)
                            }
                            (_, "description") => {
                                let _ = self.update_edit_info(E::Description(Action::SelectAll));
                                self.update_edit_info(E::Description(Action::Edit(Edit::Paste(std::sync::Arc::new(v)))))
                            }
                            (_, "cover") if v.starts_with("http") => {
                                let _ = self.update_edit_info(E::Address(v));
                                self.update_edit_info(E::UseAddress)
                            }
                            (_, "cover") => match crate::screens::edit_info::form_mut(&mut self.screen).map(|f| f.form) {
                                Some(form) => self.update_edit_info(E::FilePicked(form, Some(v.into()))),
                                None => Task::none(),
                            },
                            _ => Task::none(),
                        }
                    }
                }
            }
            "library-filter" => match library::Filter::ALL.into_iter().find(|f| format!("{f:?}").eq_ignore_ascii_case(&arg)) {
                Some(f) => self.update_library(library::Msg::Filter(f)),
                None => self.update_library(library::Msg::ClearFilters),
            },
            "library-sort" => {
                let sort = match arg.as_str() {
                    "lastread" => library::Sort::LastRead,
                    "unread" => library::Sort::Unread,
                    "added" => library::Sort::Added,
                    _ => library::Sort::Title,
                };
                self.update_library(library::Msg::Sort(sort))
            }
            // `library-search <text>` | `library-search ?` (the list of what can be typed);
            // `library-hidden on|off`.
            "library-search" if arg == "?" => self.update_library(library::Msg::SearchHelp),
            "library-search" => self.update_library(library::Msg::Search(arg)),
            "library-hidden" => self.update_library(library::Msg::ShowHidden(arg == "on")),
            "library-category" => {
                let id = self.session.as_ref().and_then(|s| s.categories.iter().find(|c| c.name.eq_ignore_ascii_case(&arg)).map(|c| c.id));
                self.update_library(library::Msg::Category(id))
            }
            "failures" => self.update_failures(crate::screens::update_failures::Msg::Show),
            "retry-failed" => self.update_failures(crate::screens::update_failures::Msg::RetryAll),
            "downloads" => self.update_downloads(if arg == "pause" { crate::downloads::Msg::Pause } else { crate::downloads::Msg::Resume }),
            "log-state" => {
                if let Some(s) = &self.session {
                    let failing: Vec<String> = s.failing().iter().map(|f| format!("{} x{}: {}", f.title, f.count, f.reason)).collect();
                    let q = &s.downloads;
                    tracing::info!(
                        "autopilot: state: failing={} {failing:?} unchecked={} queue active={:?} waiting={} failed={} paused={} saved={}",
                        failing.len(),
                        s.unchecked_missing_extension(),
                        q.active.as_ref().map(|a| a.job.chapter_id),
                        q.waiting.len(),
                        q.failed.len(),
                        q.paused,
                        s.store.download_queue().map(|v| v.len()).unwrap_or(0),
                    );
                    if let Screen::Library(l) = &self.screen {
                        tracing::info!("autopilot: library category={:?} sort={:?} search={:?}", l.category, l.sort, l.search);
                    }
                }
                Task::none()
            }
            "filters" => self.update_browse(browse::Msg::ToggleFilters),
            "expand" => {
                let i = match &self.screen {
                    Screen::Browse(b) => b.filters.as_ref().and_then(|l| {
                        l.filters.iter().position(|f| matches!(f, inkreel_runner::Filter::Group { name, .. } if name.eq_ignore_ascii_case(&arg)))
                    }),
                    _ => None,
                };
                i.map_or_else(Task::none, |i| self.update_browse(browse::Msg::Expand(i)))
            }
            "filter" => {
                use inkreel_runner::{Filter, TriState};
                let (path, value) = arg.split_once('=').map(|(a, b)| (a.trim().to_owned(), b.trim().to_owned())).unwrap_or_default();
                let (top, child) = match path.split_once('/') {
                    Some((a, b)) => (a.to_owned(), Some(b.to_owned())),
                    None => (path.clone(), None),
                };
                let name_of = |f: &Filter| match f {
                    Filter::Header(n)
                    | Filter::CheckBox { name: n, .. }
                    | Filter::TriState { name: n, .. }
                    | Filter::Text { name: n, .. }
                    | Filter::Select { name: n, .. }
                    | Filter::Sort { name: n, .. }
                    | Filter::Group { name: n, .. } => n.clone(),
                    Filter::Separator => String::new(),
                };
                let found = match &self.screen {
                    Screen::Browse(b) => b.filters.as_ref().and_then(|l| {
                        let i = l.filters.iter().position(|f| name_of(f).eq_ignore_ascii_case(&top))?;
                        match (&child, &l.filters[i]) {
                            (Some(c), Filter::Group { filters, .. }) => {
                                let j = filters.iter().position(|f| name_of(f).eq_ignore_ascii_case(c))?;
                                Some(((i, Some(j)), filters[j].clone()))
                            }
                            (None, f) => Some(((i, None), f.clone())),
                            _ => None,
                        }
                    }),
                    _ => None,
                };
                let Some((pos, f)) = found else {
                    tracing::warn!("autopilot: no filter {path}");
                    return Task::none();
                };
                let index_of = |values: &[String], v: &str| values.iter().position(|x| x.eq_ignore_ascii_case(v));
                let inputs: Vec<browse::FilterInput> = match &f {
                    Filter::CheckBox { .. } => vec![browse::FilterInput::Check(matches!(value.as_str(), "on" | "true" | "yes"))],
                    Filter::TriState { state, .. } => {
                        let want = match value.as_str() {
                            "include" => TriState::Include,
                            "exclude" => TriState::Exclude,
                            _ => TriState::Ignore,
                        };
                        let mut s = *state;
                        let mut v = Vec::new();
                        while s != want {
                            s = s.next();
                            v.push(browse::FilterInput::CycleTri);
                        }
                        v
                    }
                    Filter::Text { .. } => vec![browse::FilterInput::Text(value.clone())],
                    Filter::Select { values, .. } => index_of(values, &value).map(browse::FilterInput::Select).into_iter().collect(),
                    Filter::Sort { values, state, .. } => {
                        let (v, asc) = match value.strip_suffix(":asc") {
                            Some(v) => (v, true),
                            None => (value.as_str(), false),
                        };
                        match index_of(values, v) {
                            Some(i) => {
                                let mut out = vec![browse::FilterInput::Sort(i)];
                                // Picking a new sort starts descending; picking it again flips it.
                                let first_asc = matches!(state, Some(s) if s.index == i && !s.ascending);
                                if first_asc != asc {
                                    out.push(browse::FilterInput::Sort(i));
                                }
                                out
                            }
                            None => vec![],
                        }
                    }
                    _ => vec![],
                };
                Task::batch(inputs.into_iter().map(|inp| self.update_browse(browse::Msg::SetFilter(pos, inp))).collect::<Vec<_>>())
            }
            "filter-apply" => {
                ap_wait(self, Wait::Browse);
                self.update_browse(browse::Msg::ApplyFilters)
            }
            "filter-reset" => self.update_browse(browse::Msg::ResetFilters),
            "settings-scroll" => {
                use iced::widget::{operation, scrollable::RelativeOffset};
                let y = match arg.as_str() {
                    "end" => 1.0,
                    "top" => 0.0,
                    f => f.parse().unwrap_or(0.0),
                };
                let id = match self.screen {
                    Screen::Settings(_) => crate::screens::settings::scroll_id(),
                    _ => crate::screens::source_settings::scroll_id(),
                };
                operation::snap_to(id, RelativeOffset { x: 0.0, y })
            }
            "saved-name" => {
                let _ = self.update_browse(browse::Msg::SavedName(arg.clone()));
                self.update_browse(browse::Msg::SubmitSavedName)
            }
            "saved-cancel" => self.update_browse(browse::Msg::CancelSaved),
            // On a manga's page: the first name under the title → Search all sources.
            "author" => match &self.screen {
                Screen::Manga(m) => match m.entry.author.clone().or_else(|| m.entry.artist.clone()) {
                    Some(name) => self.update_similar(crate::similar::Msg::Find(name)),
                    None => Task::none(),
                },
                _ => Task::none(),
            },
            // A manga's page: "Add to Library" / "In Library ✓".
            "library-toggle" => self.update_manga(manga::Msg::ToggleLibrary),
            // Merged manga: merging from a manga's page, and the Sources panel.
            "merge" => {
                use crate::screens::{merge::Msg as M, search::Status};
                let (verb, rest) = arg.split_once(' ').unwrap_or((arg.as_str(), ""));
                let rest = rest.trim();
                match (&self.screen, verb) {
                    (Screen::Browse(b), "pick") => {
                        let Some(s) = &self.session else { return Task::none() };
                        let wanted = rest.to_lowercase();
                        let found = b.global.as_ref().and_then(|g| {
                            g.rows.iter().find_map(|r| match &r.status {
                                Status::Done(list) if s.source_name(r.source).to_lowercase().contains(&wanted) => list.first().cloned(),
                                _ => None,
                            })
                        });
                        match found {
                            Some(m) => self.update_merge(M::Picked(m)),
                            None => {
                                tracing::warn!("autopilot: no result from a Source called {rest:?}");
                                Task::none()
                            }
                        }
                    }
                    (Screen::Browse(_), "yes") => self.update_merge(M::MergeConfirmed),
                    (Screen::Browse(_), "cancel") => self.update_merge(M::Cancel),
                    (Screen::Manga(_), "open") => self.update_merge(M::Add),
                    (Screen::Manga(_), "panel") => self.update_merge(M::Toggle),
                    (Screen::Manga(_), "unmerge") => {
                        let _ = self.update_merge(M::AskUnmerge);
                        self.update_merge(M::Confirmed)
                    }
                    (Screen::Manga(_), "mode") => self.update_merge(M::Mode(inkreel_core::Duplicates::from_i64(rest.parse().unwrap_or(0)))),
                    (Screen::Manga(m), "log") => {
                        let Some(s) = &self.session else { return Task::none() };
                        match &m.merge {
                            Some(p) => {
                                let sources: Vec<String> = p
                                    .sources
                                    .iter()
                                    .map(|x| format!("{}{} ({} ch, updates {})", s.source_name(x.source), if x.info { " [info]" } else { "" }, x.chapters, x.updates))
                                    .collect();
                                let from: Vec<String> =
                                    m.chapters.iter().take(6).map(|c| format!("{} <{}>", c.name, p.source_of(c.manga_id).map_or_else(String::new, |id| s.source_name(id)))).collect();
                                tracing::info!(
                                    "merge: {:?} | mode {:?} | {} chapters, {} unread, {} with copies | first: {from:?} | loading {} | error {:?}",
                                    sources,
                                    p.mode,
                                    m.chapters.len(),
                                    m.chapters.iter().filter(|c| !c.read).count(),
                                    m.copies.len(),
                                    m.loading,
                                    m.error
                                );
                            }
                            None => tracing::info!("merge: not a merged manga ({}, in a merged manga: {})", m.entry.title, m.in_merged.is_some()),
                        }
                        Task::none()
                    }
                    (Screen::Manga(m), _) => {
                        let (n, value) = rest.split_once('=').unwrap_or((rest, ""));
                        let Some(src) = m.merge.as_ref().and_then(|p| p.sources.get(n.trim().parse::<usize>().ok()?.checked_sub(1)?)) else {
                            tracing::warn!("autopilot: no Source {rest:?} here");
                            return Task::none();
                        };
                        let (reference, manga) = (src.ref_id, src.manga_id);
                        match verb {
                            "up" => self.update_merge(M::Up(reference)),
                            "down" => self.update_merge(M::Down(reference)),
                            "info" => self.update_merge(M::Info(reference)),
                            "updates" => self.update_merge(M::Updates(reference, value.trim() != "off")),
                            "open-source" => manga.map_or_else(Task::none, |id| self.update_merge(M::OpenSource(id))),
                            "remove" => {
                                let _ = self.update_merge(M::AskRemove(reference));
                                self.update_merge(M::Confirmed)
                            }
                            _ => Task::none(),
                        }
                    }
                    _ => Task::none(),
                }
            }
            // On a manga's page: the Similar titles section. Cards are counted from 1.
            "similar" => {
                use crate::similar::{Msg as M, Row};
                let (verb, rest) = arg.split_once(' ').unwrap_or((arg.as_str(), ""));
                let n: usize = rest.trim().parse::<usize>().unwrap_or(1).max(1) - 1;
                let Screen::Manga(m) = &self.screen else { return Task::none() };
                match verb {
                    "open" | "close" => self.update_similar(M::Toggle),
                    "refresh" => self.update_similar(M::Refresh),
                    "open-source" => match &m.similar.source {
                        Row::Done(list) => list.get(n).map(|x| x.id).map_or_else(Task::none, |id| self.update_similar(M::Open(id))),
                        _ => Task::none(),
                    },
                    "open-anilist" => match &m.similar.anilist {
                        Some(Row::Done(a)) => a.list.get(n).map(|r| r.title.clone()).map_or_else(Task::none, |t| self.update_similar(M::Find(t))),
                        _ => Task::none(),
                    },
                    "log" => {
                        let source = match &m.similar.source {
                            Row::Idle => "idle".to_owned(),
                            Row::Loading => "loading".to_owned(),
                            Row::Done(l) => format!("{} found: {:?}", l.len(), l.iter().take(5).map(|x| &x.title).collect::<Vec<_>>()),
                            Row::Failed(e, retry) => format!("failed (retry {retry}): {e}"),
                        };
                        let anilist = match &m.similar.anilist {
                            None => "off".to_owned(),
                            Some(Row::Idle) => "idle".to_owned(),
                            Some(Row::Loading) => "loading".to_owned(),
                            Some(Row::Done(a)) => format!("matched {:?}, {}: {:?}", a.matched, a.list.len(), a.list.iter().take(5).map(|x| &x.title).collect::<Vec<_>>()),
                            Some(Row::Failed(e, retry)) => format!("failed (retry {retry}): {e}"),
                        };
                        tracing::info!("similar: open {} | source: {source} | anilist: {anilist}", m.similar.open);
                        Task::none()
                    }
                    _ => Task::none(),
                }
            }
            // Browse's Feed page. Rows are counted from 1.
            "feed" => {
                use crate::screens::feed::{Msg as F, Status};
                let (verb, rest) = arg.split_once(' ').unwrap_or((arg.as_str(), ""));
                let nth = |app: &Self| {
                    let n: usize = rest.trim().parse().ok()?;
                    app.session.as_ref()?.feed.rows.get(n.checked_sub(1)?).map(|r| r.feed.id)
                };
                match verb {
                    "open" => self.update_feed(F::Open),
                    "sources" => self.update_feed(F::Sources),
                    "refresh" => self.update_feed(F::Refresh),
                    "add-open" => self.update_feed(F::Add),
                    // feed add <source name>[=<saved search name>]
                    "add" => {
                        let (name, saved) = rest.split_once('=').map_or((rest, None), |(a, b)| (a, Some(b)));
                        let source = self.session.as_ref().and_then(|s| {
                            let mut found: Vec<_> = s.sources.iter().filter(|x| x.name.eq_ignore_ascii_case(name.trim())).collect();
                            found.sort_by_key(|x| x.lang != "en");
                            found.first().map(|x| x.id)
                        });
                        let Some(source) = source else {
                            tracing::warn!("autopilot: no Source called {name}");
                            return Task::none();
                        };
                        let _ = self.update_feed(F::Add);
                        let _ = self.update_feed(F::AddSource(source));
                        let pick = match saved {
                            None => Some(None),
                            Some(n) => self
                                .session
                                .as_ref()
                                .and_then(|s| s.feed.adding.as_ref())
                                .and_then(|a| a.saved.iter().find(|x| x.name.eq_ignore_ascii_case(n.trim())))
                                .map(|x| Some(x.id)),
                        };
                        match pick {
                            Some(p) => self.update_feed(F::AddPick(p)),
                            None => {
                                tracing::warn!("autopilot: no such saved search");
                                Task::none()
                            }
                        }
                    }
                    "add-source" => {
                        let source = self.session.as_ref().and_then(|s| s.sources.iter().find(|x| x.name.eq_ignore_ascii_case(rest.trim())).map(|x| x.id));
                        source.map_or_else(Task::none, |id| self.update_feed(F::AddSource(id)))
                    }
                    "up" => nth(self).map_or_else(Task::none, |id| self.update_feed(F::Up(id))),
                    "down" => nth(self).map_or_else(Task::none, |id| self.update_feed(F::Down(id))),
                    "ask-remove" => nth(self).map_or_else(Task::none, |id| self.update_feed(F::AskRemove(id))),
                    "remove" => nth(self).map_or_else(Task::none, |id| self.update_feed(F::Remove(id))),
                    "title" => nth(self).map_or_else(Task::none, |id| self.update_feed(F::OpenListing(id))),
                    // The first cover of row <n>.
                    "manga" => {
                        let first = nth(self).and_then(|id| {
                            let s = self.session.as_ref()?;
                            match &s.feed.rows.iter().find(|r| r.feed.id == id)?.status {
                                Status::Done(list, _) => list.first().map(|m| m.id),
                                _ => None,
                            }
                        });
                        first.map_or_else(Task::none, |id| self.update_feed(F::OpenManga(id)))
                    }
                    "log" => {
                        if let Some(s) = &self.session {
                            for (i, r) in s.feed.rows.iter().enumerate() {
                                let status = match &r.status {
                                    Status::Idle => "idle".to_owned(),
                                    Status::Loading => "loading".to_owned(),
                                    Status::Done(l, note) => format!("{} found, first: {:?}, note: {note:?}", l.len(), l.first().map(|m| &m.title)),
                                    Status::Failed(e) => format!("failed: {e}"),
                                    Status::NoExtension => "no extension".to_owned(),
                                };
                                tracing::info!("feed {}: source {} saved {:?}: {status}", i + 1, r.feed.source, r.feed.saved.as_ref().map(|x| &x.name));
                            }
                        }
                        Task::none()
                    }
                    _ => Task::none(),
                }
            }
            "save-search" | "saved-name-open" | "saved-search" | "saved-rename" | "saved-delete" => {
                use browse::{Msg as B, SavedConfirm};
                let find = |app: &Self, name: &str| match &app.screen {
                    Screen::Browse(b) => b.saved.iter().find(|x| x.name.eq_ignore_ascii_case(name.trim())).map(|x| x.id),
                    _ => None,
                };
                match cmd {
                    "saved-name-open" => self.update_browse(B::SaveSearch),
                    "save-search" => {
                        let _ = self.update_browse(B::SaveSearch);
                        let _ = self.update_browse(B::SavedName(arg.clone()));
                        let _ = self.update_browse(B::SubmitSavedName);
                        let replace = matches!(&self.screen, Screen::Browse(b) if matches!(b.confirm, Some(SavedConfirm::Replace(_))));
                        if replace { self.update_browse(B::ConfirmSaved) } else { Task::none() }
                    }
                    "saved-search" => find(self, &arg).map_or_else(Task::none, |id| self.update_browse(B::RunSaved(id))),
                    "saved-rename" => match arg.split_once('=') {
                        Some((old, new)) => match find(self, old) {
                            Some(id) => {
                                let _ = self.update_browse(B::SavedMenu(id));
                                let _ = self.update_browse(B::RenameSaved(id));
                                let _ = self.update_browse(B::SavedName(new.to_owned()));
                                self.update_browse(B::SubmitSavedName)
                            }
                            None => Task::none(),
                        },
                        None => Task::none(),
                    },
                    _ => match find(self, &arg) {
                        Some(id) => {
                            let _ = self.update_browse(B::SavedMenu(id));
                            let _ = self.update_browse(B::AskDeleteSaved(id));
                            self.update_browse(B::ConfirmSaved)
                        }
                        None => Task::none(),
                    },
                }
            }
            "log-saved" => {
                if let Screen::Browse(b) = &self.screen {
                    let names: Vec<&str> = b.saved.iter().map(|x| x.name.as_str()).collect();
                    let active = b.filters.as_ref().map_or(0, inkreel_runner::FilterList::active);
                    tracing::info!(
                        "autopilot: saved={names:?} query={:?} active={active} label={:?} note={:?} naming={:?} confirm={:?} menu={} panel={}",
                        b.query,
                        browse::results_label(b),
                        b.saved_note,
                        b.naming,
                        b.confirm,
                        b.saved_menu.is_some(),
                        b.filters_open
                    );
                }
                Task::none()
            }
            "log-results" => {
                if let Screen::Browse(b) = &self.screen {
                    let titles: Vec<&str> = b.results.iter().take(8).map(|m| m.title.as_str()).collect();
                    tracing::info!("autopilot: {} results, first: {titles:?}", b.results.len());
                    let covers: Vec<&str> = b.results.iter().take(3).filter_map(|m| m.thumbnail_url.as_deref()).collect();
                    tracing::info!("autopilot: first cover URLs: {covers:?}");
                }
                Task::none()
            }
            "restart-runner" => {
                ap_wait(self, Wait::Runner);
                let Some(s) = &mut self.session else { return Task::none() };
                s.runner_state = RunnerState::Starting;
                let runner = s.runner.clone();
                Task::perform(
                    async move {
                        runner.stop().await;
                        let c = runner.client().await?;
                        c.sources().await.map_err(|e| e.to_string())
                    },
                    Message::RunnerStarted,
                )
            }
            "search" => {
                let t = self.update_browse(browse::Msg::Query(arg));
                Task::batch([t, self.update_browse(browse::Msg::Search)])
            }
            "search-all" => {
                let t = self.update_browse(browse::Msg::GlobalQuery(arg));
                Task::batch([t, self.update_browse(browse::Msg::GlobalSearch)])
            }
            "open-result" => {
                let n: usize = arg.parse().unwrap_or(0);
                let id = match &self.screen {
                    Screen::Browse(b) => b.results.get(n).map(|m| m.id),
                    _ => None,
                };
                match id {
                    Some(id) => {
                        ap_wait(self, Wait::Chapter);
                        self.update_browse(browse::Msg::Open(id))
                    }
                    None => Task::none(),
                }
            }
            other => {
                tracing::warn!("autopilot: unknown command {other}");
                Task::none()
            }
        }
    }
}

fn ap_wait(app: &mut App, w: Wait) {
    if let Some(ap) = &mut app.autopilot {
        ap.waiting = Some((w, Instant::now()));
    }
}
