//! The manga reader: Mihon's five Reading Modes with laptop controls.

use std::{path::PathBuf, time::Instant};

use iced::{
    Alignment, Element, Length, Size, Task, Theme, keyboard,
    mouse::ScrollDelta,
    widget::{
        Id, button, column, container, image, mouse_area, operation, pick_list, row, scrollable, space, stack, text,
    },
};
use inkreel_core::{ChapterInfo, ProfileStore};
use inkreel_runner::Client;

use crate::{
    app::{App, Message, Screen, Session},
    books::Book,
    mode::ReadingMode,
    pages::{self, DecodedPage},
    screens::manga,

    ui,
};

pub const DEFAULT_MODE_KEY: &str = "default_reading_mode";
/// Pages kept decoded around the current one; others are dropped (sizes kept) to bound memory.
const KEEP_BEHIND: usize = 3;
const KEEP_AHEAD: usize = 6;
/// Pages fetched ahead of the current one.
const PREFETCH: usize = 4;

pub fn effective_mode(store: &ProfileStore, viewer_flags: Option<i32>) -> ReadingMode {
    viewer_flags
        .and_then(ReadingMode::from_flags)
        .or_else(|| store.setting(DEFAULT_MODE_KEY).ok().flatten().and_then(|k| ReadingMode::from_key(&k)))
        .unwrap_or(ReadingMode::RightToLeft)
}

pub enum Slot {
    Pending,
    Loading,
    Ready(DecodedPage),
    /// Decoded before, dropped to save memory; size kept so the strip doesn't jump.
    Evicted { width: u32, height: u32 },
    Failed(String),
}

/// Reading a Local Library series: its items stand in for chapters (newest = last in order).
pub struct LocalCtx {
    pub series: String,
    pub back: Box<Screen>,
}

pub struct State {
    pub manga: manga::State,
    pub chapter: ChapterInfo,
    pub mode: ReadingMode,
    pub slots: Vec<Slot>,
    pub paths: Vec<String>,
    pub current: usize,
    pub loading: bool,
    pub error: Option<String>,
    pub client: Option<Client>,
    since_save: Instant,
    generation: u64,
    scroll: Id,
    pub zoom: f32,
    decode_width: u32,
    cache_dir: PathBuf,
    finished: bool,
    /// Where pages come from when not streaming: a downloaded CBZ, or a Local Library item.
    archive: Option<Book>,
    /// Set when reading from the Local Library.
    pub local: Option<LocalCtx>,
    strip_offset: f32,
    /// Scrolling modes: pages fill the window width (no dark side bands) or stay comfortable-narrow.
    pub fill_width: bool,
    /// Smooth keyboard scrolling in the scrolling modes.
    glide: Glide,
}

/// Arrow keys held down scroll continuously (easing up to speed); Page Down / Space glide a
/// screenful instead of jumping. Driven by display frames while active.
#[derive(Default)]
struct Glide {
    /// -1 up, 1 down, 0 not held.
    dir: f32,
    held_since: Option<Instant>,
    /// Distance still to travel from Page Down / Space / taps.
    pending: f32,
    last_frame: Option<Instant>,
}

/// Profile setting: "1" (default) = scrolling modes fill the width.
pub const FILL_WIDTH_KEY: &str = "reader_fill_width";

#[derive(Clone, Debug)]
pub enum Msg {
    Listed(u64, Result<(Vec<String>, Option<Client>), String>),
    PageLoaded(u64, usize, Result<DecodedPage, String>),
    Next,
    Prev,
    Key(keyboard::Key, keyboard::Modifiers),
    Wheel(ScrollDelta),
    Scrolled(scrollable::Viewport),
    Mode(ReadingMode),
    Back,
    NextChapter,
    PrevChapter,
    Retry,
    KeyUp(keyboard::Key),
    ToggleFillWidth,
    /// The window lost focus: stop any held-key scrolling.
    Unfocused,
}

impl State {
    pub fn open(
        manga: manga::State,
        chapter_id: i64,
        mode: ReadingMode,
        s: &Session,
        window: Size,
    ) -> (Self, Task<Message>) {
        let mut state = Self::shell(manga, chapter_id, mode, s, window);
        let task = state.list_pages(s);
        (state, task)
    }

    fn shell(manga: manga::State, chapter_id: i64, mode: ReadingMode, s: &Session, window: Size) -> Self {
        let chapter = manga
            .chapters
            .iter()
            .find(|c| c.id == chapter_id)
            .cloned()
            .expect("chapter belongs to this manga");
        let cache_dir = s.store.covers_dir().parent().expect("profile dir").join("pages");
        let fill_width = s.store.setting(FILL_WIDTH_KEY).ok().flatten().as_deref() != Some("0");
        let state = Self {
            fill_width,
            glide: Glide::default(),
            manga,
            chapter,
            mode,
            slots: Vec::new(),
            paths: Vec::new(),
            current: 0,
            loading: true,
            error: None,
            client: None,
            since_save: Instant::now(),
            generation: rand_generation(),
            scroll: Id::unique(),
            zoom: 1.0,
            decode_width: decode_width(mode, window, fill_width),
            cache_dir,
            archive: None,
            local: None,
            finished: false,
            strip_offset: 0.0,
        };
        state
    }

    /// Open a Local Library item; the other items of its series act as previous/next chapters.
    pub fn open_local(series: &str, item_id: i64, back: Box<Screen>, s: &Session, window: Size) -> (Self, Task<Message>) {
        let mut items: Vec<_> = s.store.local_items().unwrap_or_default().into_iter().filter(|i| i.series == series).collect();
        items.sort_by(|a, b| crate::downloads::natural_cmp(&a.title, &b.title));
        let n = items.len() as i64;
        // Chapters are newest first, like a Source's list: the last item in reading order first.
        let chapters: Vec<ChapterInfo> = items
            .iter()
            .enumerate()
            .rev()
            .map(|(i, it)| ChapterInfo {
                id: it.id,
                manga_id: -1,
                url: it.path.to_string_lossy().into_owned(),
                name: it.title.clone(),
                scanlator: None,
                read: it.finished,
                bookmark: false,
                last_page_read: it.last_page,
                date_upload: 0,
                chapter_number: (i + 1) as f64,
                source_order: n - 1 - i as i64,
            })
            .collect();
        let mode = s
            .store
            .setting(&local_mode_key(series))
            .ok()
            .flatten()
            .and_then(|k| ReadingMode::from_key(&k))
            .unwrap_or_else(|| effective_mode(&s.store, None));
        let entry = inkreel_core::LibraryEntry {
            id: -1,
            source: 0,
            source_name: Some("Local".into()),
            url: String::new(),
            title: series.to_owned(),
            author: None,
            description: None,
            genre: Vec::new(),
            status: 0,
            thumbnail_url: None,
            favorite: false,
            viewer_flags: Some(mode.apply(None)),
            total_chapters: n,
            unread_chapters: 0,
            categories: Vec::new(),
            last_read: 0,
            date_added: 0,
        };
        let manga = manga::State {
            entry,
            chapters,
            back: Box::new(Screen::Library(Default::default())),
            loading: false,
            error: None,
            show_categories: false,
            newest_first: true,
            downloaded: Default::default(),
        };
        let mut state = Self::shell(manga, item_id, mode, s, window);
        state.local = Some(LocalCtx { series: series.to_owned(), back });
        let task = state.list_pages(s);
        (state, task)
    }

    fn list_file(&self) -> PathBuf {
        pages::cache_file(&self.cache_dir, &format!("list|{}|{}|{}", self.manga.entry.source, self.manga.entry.url, self.chapter.url))
    }

    fn page_cache(&self, index: usize) -> PathBuf {
        pages::cache_file(&self.cache_dir, &pages::page_key(self.manga.entry.source, &self.manga.entry.url, &self.chapter.url, index))
    }

    fn list_pages(&mut self, s: &Session) -> Task<Message> {
        self.loading = true;
        self.error = None;
        self.archive = if self.local.is_some() {
            match s.store.local_item(self.chapter.id).ok().flatten().map(|item| Book::from_local(&item)) {
                Some(Ok(book)) => Some(book),
                Some(Err(e)) => {
                    self.loading = false;
                    self.error = Some(e);
                    return Task::none();
                }
                None => {
                    self.loading = false;
                    self.error = Some("This item was removed from the Local Library".into());
                    return Task::none();
                }
            }
        } else {
            s.store.download_path(self.chapter.id).ok().flatten().map(Book::Cbz)
        };
        if let Some(book) = self.archive.clone() {
            let generation = self.generation;
            return Task::perform(
                async move {
                    book.prepare().await?;
                    tokio::task::spawn_blocking(move || book.pages())
                        .await
                        .map_err(|e| e.to_string())?
                        .map(|names| (names, None))
                },
                move |r| Message::Reader(Msg::Listed(generation, r)),
            );
        }
        let runner = s.runner.clone();
        let (source, url, title) = (self.manga.entry.source, self.manga.entry.url.clone(), self.manga.entry.title.clone());
        let chapter_url = self.chapter.url.clone();
        let list_file = self.list_file();
        let generation = self.generation;
        Task::perform(
            async move {
                let online = async {
                    let c = runner.client().await?;
                    let m = c.resolve_manga(source, &url, &title).await.map_err(|e| e.to_string())?;
                    let (_, mut chapters) = c.fetch_manga(m.id, false, false).await.map_err(|e| e.to_string())?;
                    if !chapters.iter().any(|ch| ch.url == chapter_url) {
                        chapters = c.fetch_manga(m.id, false, true).await.map_err(|e| e.to_string())?.1;
                    }
                    let ch = chapters
                        .iter()
                        .find(|ch| ch.url == chapter_url)
                        .ok_or("this chapter is no longer on the Source")?;
                    let pages = c.chapter_pages(ch.id).await.map_err(|e| e.to_string())?;
                    Ok::<_, String>((pages, c))
                }
                .await;
                match online {
                    Ok((pages, c)) => {
                        if let Some(dir) = list_file.parent() {
                            let _ = tokio::fs::create_dir_all(dir).await;
                        }
                        let _ = tokio::fs::write(&list_file, pages.len().to_string()).await;
                        Ok((pages, Some(c)))
                    }
                    // Offline (or Source down): recently read chapters are still in the page cache.
                    Err(e) => match tokio::fs::read_to_string(&list_file).await.ok().and_then(|n| n.trim().parse::<usize>().ok()) {
                        Some(n) => Ok((vec![String::new(); n], None)),
                        None => Err(e),
                    },
                }
            },
            move |r| Message::Reader(Msg::Listed(generation, r)),
        )
    }

    fn load(&mut self, index: usize) -> Task<Message> {
        let Some(slot) = self.slots.get_mut(index) else { return Task::none() };
        if !matches!(slot, Slot::Pending | Slot::Evicted { .. }) {
            return Task::none();
        }
        *slot = Slot::Loading;
        let client = self.client.clone();
        let path = self.paths[index].clone();
        let cache = self.page_cache(index);
        let width = (self.decode_width as f32 * self.zoom.max(1.0)) as u32;
        let generation = self.generation;
        let archive = self.archive.clone();
        Task::perform(
            async move {
                match archive {
                    Some(book) => tokio::task::spawn_blocking(move || book.page(&path, width)).await.map_err(|e| e.to_string())?,
                    None => {
                        let bytes = pages::fetch(client, path, cache).await?;
                        tokio::task::spawn_blocking(move || pages::decode(&bytes, width)).await.map_err(|e| e.to_string())?
                    }
                }
            },
            move |r| Message::Reader(Msg::PageLoaded(generation, index, r)),
        )
    }

    /// Fetch pages around the current one and drop decoded pages far away.
    fn window_around(&mut self) -> Task<Message> {
        let lo = self.current.saturating_sub(KEEP_BEHIND);
        let hi = (self.current + KEEP_AHEAD).min(self.slots.len());
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if i < lo || i >= hi {
                if let Slot::Ready(p) = slot {
                    *slot = Slot::Evicted { width: p.width, height: p.height };
                }
            }
        }
        let first = self.current.saturating_sub(1);
        let last = (self.current + PREFETCH + 1).min(self.slots.len());
        // Current page first, then ahead, then the one behind.
        let order = std::iter::once(self.current).chain(self.current + 1..last).chain(first..self.current);
        Task::batch(order.collect::<Vec<_>>().into_iter().map(|i| self.load(i)))
    }

    /// Save progress when leaving this chapter, and drop its download if the Profile asked for that.
    pub fn leave(&mut self, store: &ProfileStore) {
        self.save_progress(store);
        // Never for Local items: the person's own files are never deleted.
        if self.local.is_none() && !self.slots.is_empty() && (self.finished || self.current + 1 >= self.slots.len()) {
            crate::downloads::maybe_delete_after_read(store, self.chapter.id);
        }
    }

    pub fn save_progress(&mut self, store: &ProfileStore) {
        if self.slots.is_empty() {
            return;
        }
        // Count at most 10 minutes per save, so leaving the reader open doesn't inflate Reading Time.
        let spent = self.since_save.elapsed().as_millis().min(10 * 60 * 1000) as i64;
        self.since_save = Instant::now();
        let finished = self.finished || self.current + 1 >= self.slots.len();
        let _ = if self.local.is_some() {
            store.record_local_progress(self.chapter.id, self.current as i64, finished, spent)
        } else {
            store.record_progress(self.chapter.id, self.current as i64, finished, spent)
        };
    }

    fn newer_chapter(&self) -> Option<i64> {
        let i = self.manga.chapters.iter().position(|c| c.id == self.chapter.id)?;
        i.checked_sub(1).and_then(|j| self.manga.chapters.get(j)).map(|c| c.id)
    }

    fn older_chapter(&self) -> Option<i64> {
        let i = self.manga.chapters.iter().position(|c| c.id == self.chapter.id)?;
        self.manga.chapters.get(i + 1).map(|c| c.id)
    }

    fn page_height(&self, slot: &Slot, width: f32) -> f32 {
        match slot {
            Slot::Ready(p) => p.height as f32 * width / p.width.max(1) as f32,
            Slot::Evicted { width: w, height: h } => *h as f32 * width / (*w).max(1) as f32,
            _ => width * 1.45,
        }
    }

    fn strip_width(&self, window: Size) -> f32 {
        let base = if self.fill_width { window.width } else { 900.0 };
        (base * self.zoom).min(window.width).max(200.0)
    }

    pub fn gliding(&self) -> bool {
        self.glide.dir != 0.0 || self.glide.pending.abs() > 0.5
    }

    /// One display frame of smooth scrolling.
    pub fn glide_frame(&mut self, window: Size) -> Task<Message> {
        let now = Instant::now();
        let g = &mut self.glide;
        let dt = g.last_frame.map_or(1.0 / 60.0, |t| now.duration_since(t).as_secs_f32()).min(0.05);
        g.last_frame = Some(now);
        let mut dy = 0.0;
        if g.dir != 0.0 {
            // Starts gently, reaches full speed (about 1.6 screens a second) in a third of a second.
            let held = g.held_since.map_or(0.0, |t| now.duration_since(t).as_secs_f32());
            let speed = window.height * (0.7 + 0.9 * (held / 0.33).min(1.0));
            dy += g.dir * speed * dt;
        }
        if g.pending != 0.0 {
            let take = g.pending * (1.0 - (-dt * 11.0).exp());
            g.pending -= take;
            dy += take;
            if g.pending.abs() < 0.5 {
                dy += g.pending;
                g.pending = 0.0;
            }
        }
        if !self.gliding() {
            self.glide.last_frame = None;
        }
        if dy == 0.0 {
            return Task::none();
        }
        operation::scroll_by(self.scroll.clone(), scrollable::AbsoluteOffset { x: 0.0, y: dy })
    }

    fn hold(&mut self, dir: f32, window: Size) {
        if self.glide.dir != dir {
            self.glide.dir = dir;
            self.glide.held_since = Some(Instant::now());
            // A quick tap still moves a little.
            self.glide.pending += dir * window.height * 0.08;
        }
    }
}

fn decode_width(mode: ReadingMode, window: Size, fill_width: bool) -> u32 {
    // Decode near display size: big enough to stay sharp, small enough to keep memory low.
    let w = if mode.is_paged() {
        window.width.max(window.height)
    } else if fill_width {
        window.width
    } else {
        900.0_f32.min(window.width)
    };
    (w * 1.25).clamp(600.0, 3000.0) as u32
}

fn rand_generation() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1)
}

impl App {
    pub fn update_reader(&mut self, msg: Msg) -> Task<Message> {
        let window = self.window;
        let ctrl = self.modifiers.control();
        let (Screen::Reader(state), Some(s)) = (&mut self.screen, &mut self.session) else { return Task::none() };
        match msg {
            Msg::Listed(generation, result) => {
                if generation != state.generation {
                    return Task::none();
                }
                state.loading = false;
                match result {
                    Ok((paths, client)) => {
                        state.slots = paths.iter().map(|_| Slot::Pending).collect();
                        if state.local.is_some() {
                            let _ = s.store.set_local_pages(state.chapter.id, paths.len() as i64);
                        }
                        state.paths = paths;
                        state.client = client;
                        if state.slots.is_empty() {
                            state.error = Some("This chapter has no pages".into());
                            return Task::none();
                        }
                        state.current = if state.chapter.read {
                            0
                        } else {
                            (state.chapter.last_page_read.max(0) as usize).min(state.slots.len() - 1)
                        };
                        let load = state.window_around();
                        if !state.mode.is_paged() && state.current > 0 {
                            // Jump the strip to where the person left off once heights are estimated.
                            let width = state.strip_width(window);
                            let y: f32 = state.slots[..state.current].iter().map(|sl| state.page_height(sl, width)).sum();
                            return Task::batch([load, operation::scroll_to(state.scroll.clone(), scrollable::AbsoluteOffset { x: 0.0, y })]);
                        }
                        return load;
                    }
                    Err(e) => state.error = Some(e),
                }
            }
            Msg::PageLoaded(generation, i, result) => {
                if generation != state.generation {
                    return Task::none();
                }
                if let Some(slot) = state.slots.get_mut(i) {
                    *slot = match result {
                        Ok(p) => Slot::Ready(p),
                        Err(e) => Slot::Failed(e),
                    };
                }
            }
            Msg::Next => return self.turn(1),
            Msg::Prev => return self.turn(-1),
            Msg::Key(key, mods) => return self.reader_key(key, mods),
            Msg::Wheel(delta) => {
                let dy = match delta {
                    ScrollDelta::Lines { y, .. } => y,
                    ScrollDelta::Pixels { y, .. } => y / 60.0,
                };
                if ctrl {
                    // Ctrl + wheel / pinch: zoom.
                    state.zoom = (state.zoom + dy.signum() * 0.1).clamp(0.5, 3.0);
                    return Task::none();
                }
                if state.mode.is_paged() && state.zoom <= 1.0 {
                    if dy < -0.3 {
                        return self.turn(1);
                    } else if dy > 0.3 {
                        return self.turn(-1);
                    }
                }
            }
            Msg::Scrolled(viewport) => {
                let width = state.strip_width(window);
                let top = viewport.absolute_offset().y + viewport.bounds().height * 0.3;
                state.strip_offset = viewport.absolute_offset().y;
                let mut y = 0.0;
                let mut page = 0;
                for (i, slot) in state.slots.iter().enumerate() {
                    y += state.page_height(slot, width);
                    page = i;
                    if y > top {
                        break;
                    }
                }
                let at_end = viewport.relative_offset().y >= 0.999;
                if at_end {
                    state.finished = true;
                }
                if page != state.current {
                    state.current = page;
                    state.save_progress(&s.store);
                    return state.window_around();
                }
            }
            Msg::Mode(mode) => {
                state.mode = mode;
                let flags = Some(mode.apply(state.manga.entry.viewer_flags));
                match &state.local {
                    Some(l) => {
                        let _ = s.store.set_setting(&local_mode_key(&l.series), mode.key());
                    }
                    None => {
                        let _ = s.store.set_viewer_flags(state.manga.entry.id, flags);
                    }
                }
                state.manga.entry.viewer_flags = flags;
                state.decode_width = decode_width(mode, window, state.fill_width);
                for slot in &mut state.slots {
                    if let Slot::Ready(p) = slot {
                        *slot = Slot::Evicted { width: p.width, height: p.height };
                    }
                }
                return state.window_around();
            }
            Msg::ToggleFillWidth => {
                state.fill_width = !state.fill_width;
                let _ = s.store.set_setting(FILL_WIDTH_KEY, if state.fill_width { "1" } else { "0" });
                state.decode_width = decode_width(state.mode, window, state.fill_width);
                for slot in &mut state.slots {
                    if let Slot::Ready(p) = slot {
                        *slot = Slot::Evicted { width: p.width, height: p.height };
                    }
                }
                return state.window_around();
            }
            Msg::KeyUp(key) => {
                use keyboard::key::Named;
                let dir = match key.as_ref() {
                    keyboard::Key::Named(Named::ArrowDown) => 1.0,
                    keyboard::Key::Named(Named::ArrowUp) => -1.0,
                    _ => return Task::none(),
                };
                if state.glide.dir == dir {
                    state.glide.dir = 0.0;
                }
            }
            Msg::Unfocused => state.glide.dir = 0.0,
            Msg::Back => {
                state.leave(&s.store);
                let fullscreen = if self.fullscreen { self.set_fullscreen(false) } else { Task::none() };
                let Screen::Reader(r) = std::mem::replace(&mut self.screen, Screen::Library(Default::default())) else {
                    unreachable!()
                };
                if let Some(l) = r.local {
                    self.screen = *l.back;
                    if let (Screen::Local(st), Some(s)) = (&mut self.screen, &self.session) {
                        st.reload(&s.store);
                    }
                    return fullscreen;
                }
                let mut m = r.manga;
                if let Some(s) = &self.session {
                    m.chapters = s.store.chapters(m.entry.id).unwrap_or_default();
                    if let Ok(Some(e)) = s.store.manga(m.entry.id) {
                        m.entry = e;
                    }
                }
                self.screen = Screen::Manga(m);
                return fullscreen;
            }
            Msg::NextChapter => return self.switch_chapter(true),
            Msg::PrevChapter => return self.switch_chapter(false),
            Msg::Retry => {
                for slot in &mut state.slots {
                    if let Slot::Failed(_) = slot {
                        *slot = Slot::Pending;
                    }
                }
                if state.slots.is_empty() {
                    return state.list_pages(s);
                }
                return state.window_around();
            }
        }
        Task::none()
    }

    fn turn(&mut self, delta: i32) -> Task<Message> {
        let (Screen::Reader(state), Some(s)) = (&mut self.screen, &self.session) else { return Task::none() };
        if state.slots.is_empty() {
            return Task::none();
        }
        let next = state.current as i64 + delta as i64;
        if next >= state.slots.len() as i64 {
            state.finished = true;
            return self.switch_chapter(true);
        }
        if next < 0 {
            return self.switch_chapter(false);
        }
        state.current = next as usize;
        state.save_progress(&s.store);
        state.window_around()
    }

    fn switch_chapter(&mut self, newer: bool) -> Task<Message> {
        let window = self.window;
        let (Screen::Reader(state), Some(s)) = (&mut self.screen, &self.session) else { return Task::none() };
        state.leave(&s.store);
        let target = if newer { state.newer_chapter() } else { state.older_chapter() };
        let Some(target) = target else {
            if newer {
                self.toast("That was the latest chapter");
            }
            return Task::none();
        };
        let Screen::Reader(old) = std::mem::replace(&mut self.screen, Screen::Library(Default::default())) else {
            unreachable!()
        };
        let (mut new, task) = match old.local {
            Some(l) => State::open_local(&l.series, target, l.back, s, window),
            None => {
                let mut manga = old.manga;
                manga.chapters = s.store.chapters(manga.entry.id).unwrap_or_default();
                State::open(manga, target, old.mode, s, window)
            }
        };
        new.zoom = old.zoom;
        self.screen = Screen::Reader(new);
        task
    }

    fn reader_key(&mut self, key: keyboard::Key, mods: keyboard::Modifiers) -> Task<Message> {
        use keyboard::key::Named;
        let window = self.window;
        let Screen::Reader(state) = &mut self.screen else { return Task::none() };
        let rtl = state.mode == ReadingMode::RightToLeft;
        let paged = state.mode.is_paged();
        let scroll = state.scroll.clone();
        let step = window.height * 0.85;
        match key.as_ref() {
            keyboard::Key::Named(Named::Escape) => {
                if self.fullscreen {
                    return self.set_fullscreen(false);
                }
                return self.update_reader(Msg::Back);
            }
            keyboard::Key::Character("f") => {
                let on = !self.fullscreen;
                return self.set_fullscreen(on);
            }
            keyboard::Key::Character("=") | keyboard::Key::Character("+") if mods.control() => {
                state.zoom = (state.zoom + 0.1).min(3.0);
            }
            keyboard::Key::Character("-") if mods.control() => {
                state.zoom = (state.zoom - 0.1).max(0.5);
            }
            keyboard::Key::Character("0") if mods.control() => state.zoom = 1.0,
            keyboard::Key::Named(Named::ArrowRight) if paged => return self.turn(if rtl { -1 } else { 1 }),
            keyboard::Key::Named(Named::ArrowLeft) if paged => return self.turn(if rtl { 1 } else { -1 }),
            keyboard::Key::Named(Named::ArrowDown | Named::PageDown | Named::Space) if paged => return self.turn(1),
            keyboard::Key::Named(Named::ArrowUp | Named::PageUp | Named::Backspace) if paged => return self.turn(-1),
            keyboard::Key::Named(Named::ArrowDown) => state.hold(1.0, window),
            keyboard::Key::Named(Named::ArrowUp) => state.hold(-1.0, window),
            keyboard::Key::Named(Named::PageDown | Named::Space) => state.glide.pending += if mods.shift() { -step } else { step },
            keyboard::Key::Named(Named::PageUp) => state.glide.pending -= step,
            keyboard::Key::Named(Named::ArrowRight) => return self.update_reader(Msg::NextChapter),
            keyboard::Key::Named(Named::ArrowLeft) => return self.update_reader(Msg::PrevChapter),
            keyboard::Key::Named(Named::Home) if !paged => {
                return operation::snap_to(scroll, scrollable::RelativeOffset { x: 0.0, y: 0.0 });
            }
            keyboard::Key::Named(Named::End) if !paged => {
                return operation::snap_to(scroll, scrollable::RelativeOffset { x: 0.0, y: 1.0 });
            }
            _ => {}
        }
        Task::none()
    }
}

pub fn view<'a>(state: &'a State, _s: &'a Session, window: Size) -> Element<'a, Message> {
    let body: Element<'a, Message> = if state.loading {
        center(ui::muted("Loading chapter…"))
    } else if let Some(e) = &state.error {
        center(
            column![
                text(format!("Couldn't open this chapter: {e}")).size(16),
                row![
                    button("Try again").on_press(Message::Reader(Msg::Retry)).style(ui::primary),
                    button("Back").on_press(Message::Reader(Msg::Back)).style(ui::secondary),
                ]
                .spacing(10),
            ]
            .spacing(12)
            .align_x(Alignment::Center),
        )
    } else if state.mode.is_paged() {
        paged(state, window)
    } else {
        strip(state, window)
    };

    let top = container(
        row![
            button("← Back").on_press(Message::Reader(Msg::Back)).style(ui::ghost),
            column![text(&state.manga.entry.title).size(14), ui::muted(&state.chapter.name)].spacing(0),
            space().width(Length::Fill),
            ui::muted(if state.slots.is_empty() {
                String::new()
            } else {
                format!("{} / {}", state.current + 1, state.slots.len())
            }),
            fill_toggle(state),
            pick_list(&ReadingMode::ALL[..], Some(state.mode), |m| Message::Reader(Msg::Mode(m))).style(ui::select).text_size(13),
            button(text("Prev chapter").size(13))
                .on_press_maybe(state.older_chapter().map(|_| Message::Reader(Msg::PrevChapter)))
                .style(ui::ghost),
            button(text("Next chapter").size(13))
                .on_press_maybe(state.newer_chapter().map(|_| Message::Reader(Msg::NextChapter)))
                .style(ui::ghost),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .padding([4, 10])
    .style(|t: &Theme| container::Style { background: Some(t.extended_palette().background.weak.color.into()), ..Default::default() });

    container(column![top, body])
        .width(Length::Fill)
        .height(Length::Fill)
        .style(|_| container::Style { background: Some(iced::Color::from_rgb8(14, 14, 18).into()), ..Default::default() })
        .into()
}

/// "Fill width" chip, shown in the scrolling modes.
fn fill_toggle<'a>(state: &'a State) -> Element<'a, Message> {
    if state.mode.is_paged() {
        return space().width(0).into();
    }
    button(text("Fill width").size(13))
        .on_press(Message::Reader(Msg::ToggleFillWidth))
        .padding([5, 12])
        .style(ui::chip(state.fill_width))
        .into()
}

fn center<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content).width(Length::Fill).height(Length::Fill).align_x(Alignment::Center).align_y(Alignment::Center).into()
}

fn page_status<'a>(slot: &'a Slot) -> Element<'a, Message> {
    match slot {
        Slot::Failed(e) => column![
            text(format!("This page didn't load: {e}")).size(14),
            button("Retry").on_press(Message::Reader(Msg::Retry)).style(ui::secondary)
        ]
        .spacing(8)
        .align_x(Alignment::Center)
        .into(),
        _ => ui::muted("Loading…").into(),
    }
}

fn paged<'a>(state: &'a State, window: Size) -> Element<'a, Message> {
    let slot = &state.slots[state.current];
    let page: Element<'a, Message> = match slot {
        Slot::Ready(p) if p.slices.len() == 1 && state.zoom <= 1.0 => image(p.slices[0].handle.clone())
            .content_fit(iced::ContentFit::Contain)
            .width(Length::Fill)
            .height(Length::Fill)
            .into(),
        Slot::Ready(p) => {
            let w = (window.width * state.zoom).min(p.width as f32 * 2.0);
            scrollable(
                container(column(p.slices.iter().map(|sl| image(sl.handle.clone()).width(w).into())))
                    .width(Length::Fill)
                    .align_x(Alignment::Center),
            )
            .direction(scrollable::Direction::Both { vertical: Default::default(), horizontal: Default::default() })
            .height(Length::Fill)
            .into()
        }
        other => center(page_status(other)),
    };
    // Click/tap halves of the screen to turn pages (direction follows the Reading Mode).
    let rtl = state.mode == ReadingMode::RightToLeft;
    let (left, right) = if rtl { (Msg::Next, Msg::Prev) } else { (Msg::Prev, Msg::Next) };
    let zones = row![
        mouse_area(space().width(Length::Fill).height(Length::Fill)).on_press(Message::Reader(left)),
        mouse_area(space().width(Length::Fill).height(Length::Fill)).on_press(Message::Reader(right)),
    ];
    let layers = if state.zoom <= 1.0 { stack![page, zones] } else { stack![page] };
    mouse_area(layers).on_scroll(|d| Message::Reader(Msg::Wheel(d))).into()
}

fn strip<'a>(state: &'a State, window: Size) -> Element<'a, Message> {
    let width = state.strip_width(window);
    let gap = if state.mode == ReadingMode::ContinuousVertical { 12.0 } else { 0.0 };
    let pages = state.slots.iter().map(|slot| -> Element<'a, Message> {
        match slot {
            Slot::Ready(p) => column(p.slices.iter().map(|sl| {
                let h = sl.height as f32 * width / sl.width.max(1) as f32;
                image(sl.handle.clone()).width(width).height(h).content_fit(iced::ContentFit::Fill).into()
            }))
            .into(),
            other => container(page_status(other))
                .width(width)
                .height(state.page_height(other, width))
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .into(),
        }
    });
    let mut col = column(pages).spacing(gap).align_x(Alignment::Center);
    col = col.push(
        container(
            row![
                button("Next chapter").on_press_maybe(state.newer_chapter().map(|_| Message::Reader(Msg::NextChapter))).style(ui::primary),
            ]
            .spacing(10),
        )
        .padding(30),
    );
    scrollable(container(col).width(Length::Fill).align_x(Alignment::Center))
        .id(state.scroll.clone())
        .on_scroll(|v| Message::Reader(Msg::Scrolled(v)))
        .height(Length::Fill)
        .into()
}

fn local_mode_key(series: &str) -> String {
    format!("local_mode:{series}")
}
