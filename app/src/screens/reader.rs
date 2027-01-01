//! The manga reader: Mihon's five Reading Modes with laptop controls.

use std::{path::PathBuf, time::Instant};

use iced::{
    Alignment, Element, Length, Size, Task, Theme, keyboard,
    mouse::ScrollDelta,
    widget::{
        Id, button, column, container, image, mouse_area, operation, pick_list, row, scrollable, slider, space, stack, text,
        vertical_slider,
    },
};
use inkreel_core::{ChapterInfo, ProfileStore};
use inkreel_runner::AnyEngine as Client;

use crate::{
    app::{App, Message, Screen, Session},
    books::Book,
    mode::ReadingMode,
    pages::{self, DecodedPage},
    screens::manga,

    ui,
};

pub const DEFAULT_MODE_KEY: &str = "default_reading_mode";
/// Profile setting: pages per screen in paged LTR/RTL modes ("auto", "1", "2").
pub const SPREAD_KEY: &str = "reader_spread";
/// Profile setting: automatically switch to Webtoon for long-strip chapters ("0" = off).
pub const AUTO_WEBTOON_KEY: &str = "reader_auto_webtoon";
/// Profile setting: match the reader background to the page's margin color ("0" = off).
pub const BG_MATCH_KEY: &str = "reader_bg_match";
/// Profile setting: show a chapter's Source in the reader bar on a merged manga ("0" = off).
pub const SHOW_SOURCE_KEY: &str = "reader_show_source";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SpreadMode {
    Auto,
    Single,
    Double,
}

impl SpreadMode {
    pub const ALL: [SpreadMode; 3] = [SpreadMode::Auto, SpreadMode::Single, SpreadMode::Double];

    pub fn key(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Single => "1",
            Self::Double => "2",
        }
    }

    pub fn from_key(k: &str) -> Self {
        match k {
            "1" => Self::Single,
            "2" => Self::Double,
            _ => Self::Auto,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Auto => Self::Double,
            Self::Double => Self::Single,
            Self::Single => Self::Auto,
        }
    }

    pub fn chip_label(self) -> &'static str {
        match self {
            Self::Auto => "Spread: Auto",
            Self::Single => "1 page",
            Self::Double => "2 pages",
        }
    }
}

impl std::fmt::Display for SpreadMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Auto => "Auto (2 pages on wide windows)",
            Self::Single => "1 page",
            Self::Double => "2 pages",
        })
    }
}

pub fn spread_mode(store: &ProfileStore) -> SpreadMode {
    store.setting(SPREAD_KEY).ok().flatten().map(|k| SpreadMode::from_key(&k)).unwrap_or(SpreadMode::Auto)
}

pub fn auto_webtoon_enabled(store: &ProfileStore) -> bool {
    store.setting(AUTO_WEBTOON_KEY).ok().flatten().as_deref() != Some("0")
}

pub fn bg_match_enabled(store: &ProfileStore) -> bool {
    store.setting(BG_MATCH_KEY).ok().flatten().as_deref() != Some("0")
}

pub fn show_source_enabled(store: &ProfileStore) -> bool {
    store.setting(SHOW_SOURCE_KEY).ok().flatten().as_deref() != Some("0")
}
/// Pages kept decoded around the current one; others are dropped (sizes kept) to bound memory.
const KEEP_BEHIND: usize = 3;
const KEEP_AHEAD: usize = 6;
/// Pages fetched ahead of the current one.
const PREFETCH: usize = 4;
/// Zoomed paged pages are decoded up to this width (GPU texture limits and memory).
const MAX_ZOOM_DECODE: u32 = 4096;
/// The next chapter starts loading this many pages before the end of the current one.
const PRELOAD_WITHIN: usize = 3;
/// Pages of the next chapter fetched into the page cache ahead of time.
const PRELOAD_PAGES: usize = 3;
/// Zoom range in the paged modes.
const ZOOM_MIN: f32 = 0.5;
const ZOOM_MAX: f32 = 3.0;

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
    /// Decoded before, dropped to save memory; size and margin color kept so layout doesn't jump.
    Evicted { width: u32, height: u32, bg_color: Option<[u8; 3]> },
    Failed(String),
}

impl Slot {
    fn dims(&self) -> Option<(u32, u32)> {
        match self {
            Self::Ready(p) => Some((p.width, p.height)),
            Self::Evicted { width, height, .. } => Some((*width, *height)),
            _ => None,
        }
    }

    fn bg_color(&self) -> Option<[u8; 3]> {
        match self {
            Self::Ready(p) => p.bg_color,
            Self::Evicted { bg_color, .. } => *bg_color,
            _ => None,
        }
    }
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
    /// Scrolling modes: page width as a percentage of the window (100 = fill, no side bands).
    pub width_pct: f32,
    /// Bookmarked pages of this chapter (0-based, sorted).
    pub bookmarks: Vec<usize>,
    /// Open at this page instead of the saved one (from a bookmark).
    pub start_page: Option<usize>,
    /// Position in the chapter in pages (2.5 = halfway through the third page), for the page rail.
    progress: f32,
    /// Set while the page rail is being dragged.
    rail_drag: Option<f32>,
    rail_hover: bool,
    /// Chapter rail: the chapter (reading-order index) it's being dragged to.
    chapter_drag: Option<usize>,
    chapter_hover: bool,
    /// After a window resize: the place to get back to, and tries left.
    restore: Option<(f32, u8)>,
    /// Last seen size of the scrolling view.
    viewport_h: f32,
    /// Smooth keyboard scrolling in the scrolling modes.
    glide: Glide,
    /// The width each slot was last asked to decode at (paged zoom re-decodes sharper pages).
    asked: Vec<u32>,
    /// The zoomed paged view's scroll area, panned by dragging.
    pan: Id,
    /// Last pointer position over the zoomed page, and whether a pan drag is under way.
    pointer: iced::Point,
    panning: bool,
    /// The next chapter's page list, fetched near the end of this one.
    preload: Option<Preload>,
    /// Pages per screen in horizontal paged modes (Auto / 1 / 2).
    pub spread: SpreadMode,
    /// Auto-switch to Webtoon when a chapter has long vertical strips.
    pub auto_webtoon: bool,
    /// Match the reader background to the current page's margin color.
    pub bg_match: bool,
    /// Show the chapter's Source in the reader bar on a merged manga.
    pub show_source: bool,
    /// True when the manga/series has an explicit Reading Mode override or the user picked one.
    mode_overridden: bool,
    /// True after auto-webtoon already switched this chapter.
    auto_switched_webtoon: bool,
}

/// The next chapter, listed ahead of time so opening it is instant.
pub struct Preload {
    pub chapter_id: i64,
    /// `None` while it is being fetched.
    pub listed: Option<(Vec<String>, Option<Client>)>,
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

/// Profile setting (older): "0" = scrolling modes used a narrow column.
pub const FILL_WIDTH_KEY: &str = "reader_fill_width";
/// Profile setting: page width in the scrolling modes, percent of the window.
pub const WIDTH_KEY: &str = "reader_page_width";
/// Page width range in the scrolling modes (percent).
const MIN_WIDTH: f32 = 25.0;
/// Height of the reader's top bar.
const BAR_HEIGHT: f32 = 52.0;
/// Space under the last page (the "Next chapter" button).
const FOOTER: f32 = 104.0;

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
    /// Page width in the scrolling modes (percent), while the slider moves.
    Width(f32),
    /// The width slider was released: decode pages at the new size if needed.
    WidthDone,
    /// Zoom in the paged modes (percent).
    Zoom(f32),
    ToggleBookmark,
    /// The page rail moved to this position (pages from the start).
    Rail(f32),
    RailDone,
    RailHover(bool),
    RailWheel(ScrollDelta),
    /// The chapter rail moved to this chapter (reading-order index, 0 = first chapter).
    ChapterRail(usize),
    /// Let go of the chapter rail: open the chapter it points at.
    ChapterRailDone,
    ChapterHover(bool),
    ToggleFullscreen,
    /// The window lost focus: stop any held-key scrolling.
    Unfocused,
    /// The next chapter's page list arrived (generation, chapter id, result).
    Preloaded(u64, i64, Result<Vec<String>, String>, Option<Client>),
    /// Dragging a zoomed page to pan it.
    PanStart,
    PanMove(iced::Point),
    PanEnd,
    /// Cycle pages per screen in horizontal paged modes (Auto → 2 pages → 1 page).
    CycleSpread,
}

/// The chapter's Download. On a merged manga, failing that, the Download of a copy hidden
/// behind it (the same chapter from another of its Sources), so what the list calls
/// downloaded can be read offline.
pub fn download_of(store: &ProfileStore, manga: &manga::State, chapter: i64) -> Option<PathBuf> {
    std::iter::once(chapter)
        .chain(manga.copies.get(&chapter).into_iter().flatten().copied())
        .find_map(|id| store.download_path(id).ok().flatten())
}

/// Where a chapter's pages come from: its Source, its manga's address there and its title
/// there. On a merged manga that's the chapter's own Source, not the page's manga (which has
/// none): `chapter_manga` is the chapter's `manga_id`.
pub fn origin(manga: &manga::State, chapter_manga: i64) -> (i64, String, String) {
    let e = &manga.entry;
    manga
        .merge
        .as_ref()
        .and_then(|panel| panel.sources.iter().find(|x| x.manga_id == Some(chapter_manga)))
        .map_or_else(|| (e.source, e.url.clone(), e.source_title.clone()), |x| (x.source, x.url.clone(), x.source_title.clone()))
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

    fn shell(mut manga: manga::State, chapter_id: i64, mode: ReadingMode, s: &Session, window: Size) -> Self {
        // A chapter left out of the list (its scanlator is hidden) can still be opened, e.g.
        // from a page bookmark: put it back in its place for this visit. A merged manga's
        // hidden copy isn't put in: the chapter of its number stands for it (`place`).
        let mut copy = None;
        if !manga.chapters.iter().any(|c| c.id == chapter_id)
            && let Ok(Some(c)) = s.store.chapter(chapter_id)
        {
            if manga.copies.values().any(|l| l.contains(&chapter_id)) {
                copy = Some(c);
            } else {
                let at = manga.chapters.partition_point(|x| x.source_order < c.source_order);
                manga.chapters.insert(at, c);
            }
        }
        let chapter = manga
            .chapters
            .iter()
            .find(|c| c.id == chapter_id)
            .cloned()
            .or(copy)
            .expect("chapter belongs to this manga");
        let cache_dir = s.store.covers_dir().parent().expect("profile dir").join("pages");
        let width_pct = match s.store.setting(WIDTH_KEY).ok().flatten().and_then(|v| v.parse::<f32>().ok()) {
            Some(v) => v.clamp(MIN_WIDTH, 100.0),
            // Carried over from the old on/off "Fill width" setting.
            None if s.store.setting(FILL_WIDTH_KEY).ok().flatten().as_deref() == Some("0") => {
                (90_000.0 / window.width.max(900.0)).round().clamp(MIN_WIDTH, 100.0)
            }
            None => 100.0,
        };
        let mode_overridden = manga.entry.viewer_flags.and_then(ReadingMode::from_flags).is_some();
        let spread = spread_mode(&s.store);
        let auto_webtoon = auto_webtoon_enabled(&s.store);
        let bg_match = bg_match_enabled(&s.store);
        let show_source = show_source_enabled(&s.store);
        let state = Self {
            width_pct,
            bookmarks: Vec::new(),
            start_page: None,
            progress: 0.0,
            rail_drag: None,
            rail_hover: false,
            chapter_drag: None,
            chapter_hover: false,
            restore: None,
            viewport_h: (window.height - BAR_HEIGHT).max(100.0),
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
            decode_width: decode_width(mode, window, width_pct),
            cache_dir,
            archive: None,
            local: None,
            finished: false,
            strip_offset: 0.0,
            asked: Vec::new(),
            pan: Id::unique(),
            pointer: iced::Point::ORIGIN,
            panning: false,
            preload: None,
            spread,
            auto_webtoon,
            bg_match,
            show_source,
            mode_overridden,
            auto_switched_webtoon: false,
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
        let local_override = s
            .store
            .setting(&local_mode_key(series))
            .ok()
            .flatten()
            .and_then(|k| ReadingMode::from_key(&k));
        let mode = local_override.unwrap_or_else(|| effective_mode(&s.store, None));
        let entry = inkreel_core::LibraryEntry {
            id: -1,
            source: 0,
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
            downloaded_chapters: 0,
            bookmarked_chapters: 0,
            started: false,
            source_title: series.to_owned(),
            ..Default::default()
        };
        let manga = manga::State::bare(entry, chapters);
        let mut state = Self::shell(manga, item_id, mode, s, window);
        state.mode_overridden = local_override.is_some();
        state.local = Some(LocalCtx { series: series.to_owned(), back });
        let task = state.list_pages(s);
        (state, task)
    }

    fn list_file(&self) -> PathBuf {
        let (source, url, _) = origin(&self.manga, self.chapter.manga_id);
        pages::cache_file(&self.cache_dir, &format!("list|{source}|{url}|{}", self.chapter.url))
    }

    fn page_cache(&self, index: usize) -> PathBuf {
        let (source, url, _) = origin(&self.manga, self.chapter.manga_id);
        pages::cache_file(&self.cache_dir, &pages::page_key(source, &url, &self.chapter.url, index))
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
            download_of(&s.store, &self.manga, self.chapter.id).map(Book::Cbz)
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
        let (source, url, title) = origin(&self.manga, self.chapter.manga_id);
        let chapter_url = self.chapter.url.clone();
        let list_file = self.list_file();
        let generation = self.generation;
        Task::perform(
            async move {
                match list_online(runner, source, url, title, chapter_url, list_file.clone()).await {
                    Ok((pages, c)) => Ok((pages, Some(c))),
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

    /// Near the end of a streamed chapter, list the next one and put its first pages in the
    /// page cache, so "Next chapter" opens without the "Loading chapter…" wait.
    fn preload_next(&mut self, s: &Session) -> Task<Message> {
        if self.local.is_some() || self.slots.is_empty() || self.current + PRELOAD_WITHIN < self.slots.len() {
            return Task::none();
        }
        let Some(next) = self.newer_chapter() else { return Task::none() };
        if self.preload.as_ref().is_some_and(|p| p.chapter_id == next) {
            return Task::none();
        }
        // A downloaded chapter opens from its CBZ, which is quick already.
        if download_of(&s.store, &self.manga, next).is_some() {
            return Task::none();
        }
        let Some((chapter_url, chapter_manga)) = self.manga.chapters.iter().find(|c| c.id == next).map(|c| (c.url.clone(), c.manga_id)) else {
            return Task::none();
        };
        self.preload = Some(Preload { chapter_id: next, listed: None });
        let runner = s.runner.clone();
        let (source, url, title) = origin(&self.manga, chapter_manga);
        let list_file = pages::cache_file(&self.cache_dir, &format!("list|{source}|{url}|{chapter_url}"));
        let cache_dir = self.cache_dir.clone();
        let generation = self.generation;
        Task::perform(
            async move {
                let (paths, c) = list_online(runner, source, url.clone(), title, chapter_url.clone(), list_file).await?;
                for (i, path) in paths.iter().take(PRELOAD_PAGES).enumerate() {
                    let cache = pages::cache_file(&cache_dir, &pages::page_key(source, &url, &chapter_url, i));
                    if let Err(e) = pages::fetch(Some(c.clone()), path.clone(), cache).await {
                        tracing::debug!("preloading page {i} of the next chapter failed: {e}");
                    }
                }
                Ok((paths, c))
            },
            move |r: Result<(Vec<String>, Client), String>| match r {
                Ok((paths, c)) => Message::Reader(Msg::Preloaded(generation, next, Ok(paths), Some(c))),
                Err(e) => Message::Reader(Msg::Preloaded(generation, next, Err(e), None)),
            },
        )
    }

    /// The preloaded page list for `chapter_id`, if it is ready.
    fn take_preloaded(&mut self, chapter_id: i64) -> Option<(Vec<String>, Option<Client>)> {
        match self.preload.take() {
            Some(Preload { chapter_id: id, listed: Some(listed) }) if id == chapter_id => Some(listed),
            other => {
                self.preload = other;
                None
            }
        }
    }

    /// Width to decode pages at: zoomed paged pages are decoded larger so they stay sharp.
    fn want_width(&self) -> u32 {
        if self.mode.is_paged() && self.zoom > 1.0 {
            ((self.decode_width as f32 * self.zoom) as u32).min(MAX_ZOOM_DECODE).max(self.decode_width)
        } else {
            self.decode_width
        }
    }

    /// Start decoding page `index` at `width`, whatever its slot holds now.
    fn decode_task(&mut self, index: usize, width: u32) -> Task<Message> {
        if let Some(a) = self.asked.get_mut(index) {
            *a = width;
        }
        let client = self.client.clone();
        let path = self.paths[index].clone();
        let cache = self.page_cache(index);
        let generation = self.generation;
        let archive = self.archive.clone();
        Task::perform(
            async move {
                match archive {
                    Some(book) => tokio::task::spawn_blocking(move || book.page(&path, width)).await.map_err(|e| e.to_string())?,
                    None => pages::load(client, path, cache, width).await,
                }
            },
            move |r| Message::Reader(Msg::PageLoaded(generation, index, r)),
        )
    }

    /// After a zoom change in the paged modes: re-decode the pages around the current one at
    /// the new size. The old picture stays up until the sharper one is ready.
    fn sharpen(&mut self) -> Task<Message> {
        if !self.mode.is_paged() || self.slots.is_empty() {
            return Task::none();
        }
        let want = self.want_width();
        let lo = self.current.saturating_sub(1);
        let hi = (self.current + 2).min(self.slots.len());
        let order = std::iter::once(self.current).chain(self.current + 1..hi).chain(lo..self.current);
        let mut tasks = Vec::new();
        for i in order.collect::<Vec<_>>() {
            let Slot::Ready(p) = &self.slots[i] else { continue };
            let asked = self.asked.get(i).copied().unwrap_or(0);
            if needs_redecode(asked, p.width, want) {
                tasks.push(self.decode_task(i, want));
            }
        }
        Task::batch(tasks)
    }

    fn set_zoom(&mut self, zoom: f32) -> Task<Message> {
        self.zoom = zoom.clamp(ZOOM_MIN, ZOOM_MAX);
        if self.zoom <= 1.0 {
            self.panning = false;
        }
        self.sharpen()
    }

    fn load(&mut self, index: usize) -> Task<Message> {
        let Some(slot) = self.slots.get_mut(index) else { return Task::none() };
        if !matches!(slot, Slot::Pending | Slot::Evicted { .. }) {
            return Task::none();
        }
        *slot = Slot::Loading;
        let width = self.want_width();
        self.decode_task(index, width)
    }

    /// Fetch pages around the current one and drop decoded pages far away.
    fn window_around(&mut self) -> Task<Message> {
        let lo = self.current.saturating_sub(KEEP_BEHIND);
        let hi = (self.current + KEEP_AHEAD).min(self.slots.len());
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if i < lo || i >= hi {
                if let Slot::Ready(p) = slot {
                    *slot = Slot::Evicted { width: p.width, height: p.height, bg_color: p.bg_color };
                }
            }
        }
        let first = self.current.saturating_sub(1);
        let last = (self.current + PREFETCH + 1).min(self.slots.len());
        // Current page first, then ahead, then the one behind.
        let order = std::iter::once(self.current).chain(self.current + 1..last).chain(first..self.current);
        let loads: Vec<_> = order.collect::<Vec<_>>().into_iter().map(|i| self.load(i)).collect();
        // Zoomed in: pages decoded before the zoom changed get a sharper copy too.
        Task::batch(loads.into_iter().chain([self.sharpen()]))
    }

    /// Save progress when leaving this chapter, and drop its download if the Profile asked for that.
    pub fn leave(&mut self, store: &ProfileStore) {
        self.save_progress(store);
        // Never for Local items: the person's own files are never deleted.
        if self.local.is_none() && !self.slots.is_empty() && (self.finished || self.current + 1 >= self.slots.len()) {
            // On a merged manga the copy read can be a hidden one's download: each goes.
            let copies = self.manga.copies.get(&self.chapter.id).cloned().unwrap_or_default();
            for id in std::iter::once(self.chapter.id).chain(copies) {
                crate::downloads::maybe_delete_after_read(store, id);
            }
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

    /// Where the chapter being read is in the list. On a merged manga it can have left the
    /// list while open (a refresh, and another Source's copy is shown instead): the chapter
    /// of its number stands for it then.
    fn place(&self) -> Option<usize> {
        let list = &self.manga.chapters;
        list.iter().position(|c| c.id == self.chapter.id).or_else(|| {
            let n = self.chapter.chapter_number;
            list.iter().position(|c| n >= 0.0 && c.chapter_number == n)
        })
    }

    pub(crate) fn newer_chapter(&self) -> Option<i64> {
        self.place()?.checked_sub(1).and_then(|j| self.manga.chapters.get(j)).map(|c| c.id)
    }

    pub(crate) fn older_chapter(&self) -> Option<i64> {
        self.manga.chapters.get(self.place()? + 1).map(|c| c.id)
    }

    fn page_height(&self, slot: &Slot, width: f32) -> f32 {
        match slot {
            Slot::Ready(p) => p.height as f32 * width / p.width.max(1) as f32,
            Slot::Evicted { width: w, height: h, .. } => *h as f32 * width / (*w).max(1) as f32,
            _ => width * 1.45,
        }
    }

    fn strip_width(&self, window: Size) -> f32 {
        (window.width * self.width_pct / 100.0).max(200.0)
    }

    fn gap(&self) -> f32 {
        if self.mode == ReadingMode::ContinuousVertical { 12.0 } else { 0.0 }
    }

    /// Top of page `index` in the strip, and the strip's whole height.
    fn page_top(&self, index: usize, width: f32) -> f32 {
        self.slots[..index.min(self.slots.len())].iter().map(|sl| self.page_height(sl, width) + self.gap()).sum()
    }

    /// The page under strip position `y`; counts the gaps between pages like [`Self::page_top`].
    fn page_at(&self, y: f32, width: f32) -> usize {
        page_index_at(self.slots.iter().map(|sl| self.page_height(sl, width)), self.gap(), y)
    }

    fn strip_height(&self, width: f32) -> f32 {
        self.page_top(self.slots.len(), width) + FOOTER
    }

    /// The rail position (pages) shown for a scroll position. The reading line moves from the
    /// top of the view (at the start) to its bottom (at the end), so the rail spans 0..=pages.
    fn progress_at(&self, offset: f32, view_h: f32, width: f32) -> f32 {
        let max = (self.strip_height(width) - view_h).max(1.0);
        let line = offset + view_h * (offset / max).clamp(0.0, 1.0);
        let mut top = 0.0;
        for (i, slot) in self.slots.iter().enumerate() {
            let h = self.page_height(slot, width) + self.gap();
            if line < top + h {
                return i as f32 + ((line - top) / h.max(1.0)).clamp(0.0, 1.0);
            }
            top += h;
        }
        self.slots.len() as f32
    }

    /// The scroll offset that puts the rail at `progress` (inverse of [`Self::progress_at`]).
    fn offset_for(&self, progress: f32, width: f32) -> f32 {
        let n = self.slots.len();
        if n == 0 {
            return 0.0;
        }
        let i = (progress.floor().max(0.0) as usize).min(n - 1);
        let frac = (progress - i as f32).clamp(0.0, 1.0);
        let line = self.page_top(i, width) + frac * (self.page_height(&self.slots[i], width) + self.gap());
        let max = (self.strip_height(width) - self.viewport_h).max(1.0);
        (line / (1.0 + self.viewport_h / max)).clamp(0.0, max)
    }

    /// Where the rail sits: pages read so far.
    fn rail_value(&self) -> f32 {
        if let Some(v) = self.rail_drag {
            return v;
        }
        if self.mode.is_paged() { (self.current + 1) as f32 } else { self.progress }
    }

    /// Reading-order index of the open chapter (0 = first/oldest).
    fn chapter_index(&self) -> usize {
        let n = self.manga.chapters.len();
        let i = self.place().unwrap_or(0);
        n.saturating_sub(1) - i.min(n.saturating_sub(1))
    }

    /// The chapter at a reading-order index.
    fn chapter_at(&self, index: usize) -> Option<&ChapterInfo> {
        let n = self.manga.chapters.len();
        n.checked_sub(1 + index).and_then(|i| self.manga.chapters.get(i))
    }

    fn bookmark_kind(&self) -> &'static str {
        if self.local.is_some() { "local" } else { "chapter" }
    }

    /// Change the page width (scrolling modes), staying at the same place in the chapter.
    fn set_width(&mut self, pct: f32, window: Size, store: &ProfileStore) -> Task<Message> {
        self.width_pct = pct.round().clamp(MIN_WIDTH, 100.0);
        let _ = store.set_setting(WIDTH_KEY, &self.width_pct.to_string());
        if self.mode.is_paged() || self.slots.is_empty() {
            return Task::none();
        }
        let y = self.offset_for(self.progress, self.strip_width(window));
        operation::scroll_to(self.scroll.clone(), scrollable::AbsoluteOffset { x: 0.0, y })
    }

    /// About to change the layout around the pages (full screen moves the page view up, and
    /// iced then forgets its scroll offset): remember the place so scrolling steers back to it.
    pub fn hold_place(&mut self) {
        if !self.mode.is_paged() && !self.slots.is_empty() {
            self.restore = Some((self.restore.map_or(self.progress, |r| r.0), 6));
        }
    }

    /// The window changed size: page heights change with it, so stay at the same place in the
    /// chapter instead of the same pixel offset.
    pub fn resized(&mut self, window: Size) -> Task<Message> {
        let redecode = self.redecode_if_needed(window);
        if self.mode.is_paged() || self.slots.is_empty() {
            return redecode;
        }
        // A layout change just before (entering full screen) may already be steering back.
        let p = self.restore.map_or(self.progress, |r| r.0);
        self.restore = Some((p, 6));
        let y = self.offset_for(p, self.strip_width(window));
        Task::batch([redecode, operation::scroll_to(self.scroll.clone(), scrollable::AbsoluteOffset { x: 0.0, y })])
    }

    /// Re-decode pages if the width changed enough to matter for sharpness or memory.
    fn redecode_if_needed(&mut self, window: Size) -> Task<Message> {
        let want = decode_width(self.mode, window, self.width_pct);
        let ratio = want as f32 / self.decode_width.max(1) as f32;
        if (0.75..=1.1).contains(&ratio) {
            return Task::none();
        }
        self.decode_width = want;
        for slot in &mut self.slots {
            if let Slot::Ready(p) = slot {
                *slot = Slot::Evicted { width: p.width, height: p.height, bg_color: p.bg_color };
            }
        }
        self.window_around()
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

    /// True when two-page spreads are active for the current mode, zoom, and window shape.
    fn spread_active(&self, window: Size) -> bool {
        matches!(self.mode, ReadingMode::RightToLeft | ReadingMode::LeftToRight)
            && self.zoom <= 1.0
            && match self.spread {
                SpreadMode::Single => false,
                SpreadMode::Double => true,
                SpreadMode::Auto => window.width >= window.height * 1.15,
            }
    }

    fn slot_dims(&self) -> Vec<Option<(u32, u32)>> {
        self.slots.iter().map(Slot::dims).collect()
    }

    /// The page (or facing pair) shown right now.
    fn active_pair(&self, window: Size) -> (usize, Option<usize>) {
        if self.slots.is_empty() {
            return (0, None);
        }
        if !self.spread_active(window) {
            return (self.current, None);
        }
        let pairs = spread_pairs(&self.slot_dims(), true);
        pairs
            .into_iter()
            .find(|&(a, b)| a == self.current || b == Some(self.current))
            .unwrap_or((self.current, None))
    }

    /// Canvas background color: matched to the current page's margin when enabled, else the theme's.
    fn page_bg(&self, window: Size) -> iced::Color {
        if self.bg_match && !self.slots.is_empty() {
            let (a, b) = self.active_pair(window);
            let picked = self.slots.get(a).and_then(Slot::bg_color).or_else(|| b.and_then(|i| self.slots.get(i)?.bg_color()));
            if let Some([r, g, b]) = picked {
                return iced::Color::from_rgb8(r, g, b);
            }
        }
        ui::look().reader_bg
    }
}

/// True when the decoded page dimensions look like a vertical long-strip webtoon:
/// either any page has aspect ratio `h / w >= 3.0`, or at least 3 decoded pages have
/// median aspect ratio `h / w >= 2.2`.
fn detect_webtoon(dims: &[Option<(u32, u32)>]) -> bool {
    let mut ratios: Vec<f32> = dims
        .iter()
        .flatten()
        .filter(|&&(w, h)| w > 0 && h > 0)
        .map(|&(w, h)| h as f32 / w as f32)
        .collect();
    if ratios.iter().any(|&r| r >= 3.0) {
        return true;
    }
    if ratios.len() >= 3 {
        ratios.sort_by(|a, b| a.total_cmp(b));
        return ratios[ratios.len() / 2] >= 2.2;
    }
    false
}

/// Partitions pages `0..dims.len()` into single pages `(i, None)` and facing two-page spreads
/// `(i, Some(i + 1))`. Page 0 stands alone when `cover_single` is true; any landscape page
/// (`w > h * 1.05`) always stands alone.
fn spread_pairs(dims: &[Option<(u32, u32)>], cover_single: bool) -> Vec<(usize, Option<usize>)> {
    let is_wide = |i: usize| dims.get(i).and_then(|&d| d).is_some_and(|(w, h)| w as f32 > h as f32 * 1.05);
    let mut pairs = Vec::new();
    let mut i = 0;
    while i < dims.len() {
        if (cover_single && i == 0) || is_wide(i) || i + 1 >= dims.len() || is_wide(i + 1) {
            pairs.push((i, None));
            i += 1;
        } else {
            pairs.push((i, Some(i + 1)));
            i += 2;
        }
    }
    pairs
}

fn decode_width(mode: ReadingMode, window: Size, width_pct: f32) -> u32 {
    // Decode near display size: big enough to stay sharp, small enough to keep memory low.
    let w = if mode.is_paged() { window.width.max(window.height) } else { window.width * width_pct / 100.0 };
    (w * 1.25).clamp(600.0, 3000.0) as u32
}

/// A chapter's page paths from the runner (introducing the manga and refreshing its chapter
/// list if needed). The page count is remembered on disk so the chapter can still be read from
/// the page cache when offline.
async fn list_online(
    runner: crate::runner_handle::RunnerHandle,
    source: i64,
    url: String,
    title: String,
    chapter_url: String,
    list_file: PathBuf,
) -> Result<(Vec<String>, Client), String> {
    let c = runner.client().await?;
    let m = c.resolve_manga(source, &url, &title).await.map_err(|e| e.to_string())?;
    let (_, mut chapters) = c.fetch_manga(m.id, false, false).await.map_err(|e| e.to_string())?;
    if !chapters.iter().any(|ch| ch.url == chapter_url) {
        chapters = c.fetch_manga(m.id, false, true).await.map_err(|e| e.to_string())?.1;
    }
    let ch = chapters.iter().find(|ch| ch.url == chapter_url).ok_or("this chapter is no longer on the Source")?;
    let pages = c.chapter_pages(ch.id).await.map_err(|e| e.to_string())?;
    pages::write_atomic(&list_file, pages.len().to_string().as_bytes()).await;
    Ok((pages, c))
}

/// Whether a ready page decoded for width `asked` (coming out `actual` wide) should be decoded
/// again for width `want`: larger only if the image had more pixels than were kept, smaller
/// once it is well past what's needed (to free memory).
fn needs_redecode(asked: u32, actual: u32, want: u32) -> bool {
    let (asked, want) = (asked.max(1) as f32, want as f32);
    let has_more = actual as f32 >= asked * 0.98;
    (want > asked * 1.2 && has_more) || want * 1.6 < asked
}

/// Index of the page whose span (its height plus the gap after it) contains `y`; the last page
/// for anything past the end.
fn page_index_at(heights: impl IntoIterator<Item = f32>, gap: f32, y: f32) -> usize {
    let mut bottom = 0.0;
    let mut page = 0;
    for (i, h) in heights.into_iter().enumerate() {
        bottom += h + gap;
        page = i;
        if bottom > y {
            break;
        }
    }
    page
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
                        state.asked = vec![0; paths.len()];
                        if state.local.is_some() {
                            let _ = s.store.set_local_pages(state.chapter.id, paths.len() as i64);
                        } else if !paths.is_empty() {
                            let _ = s.store.set_chapter_pages(state.chapter.id, paths.len() as i64);
                        }
                        state.bookmarks = s
                            .store
                            .page_bookmarks(state.bookmark_kind(), state.chapter.id)
                            .unwrap_or_default()
                            .into_iter()
                            .filter_map(|p| usize::try_from(p).ok())
                            .collect();
                        state.paths = paths;
                        state.client = client;
                        if state.slots.is_empty() {
                            state.error = Some("This chapter has no pages".into());
                            return Task::none();
                        }
                        let saved = if state.chapter.read { 0 } else { state.chapter.last_page_read.max(0) as usize };
                        state.current = state.start_page.take().unwrap_or(saved).min(state.slots.len() - 1);
                        state.progress = state.current as f32;
                        let load = Task::batch([state.window_around(), state.preload_next(s)]);
                        if !state.mode.is_paged() && state.current > 0 {
                            // Jump the strip to where the person left off once heights are estimated.
                            let y = state.page_top(state.current, state.strip_width(window));
                            return Task::batch([load, operation::scroll_to(state.scroll.clone(), scrollable::AbsoluteOffset { x: 0.0, y })]);
                        }
                        return load;
                    }
                    // An EPUB novel: hand it to the novel reader and go back to where it was opened.
                    Err(e) if e == crate::books::epub::NOVEL && state.local.is_some() => {
                        let item = state.chapter.id;
                        let Screen::Reader(r) = std::mem::replace(&mut self.screen, Screen::Library(Default::default())) else {
                            unreachable!()
                        };
                        if let Some(l) = r.local {
                            self.screen = *l.back;
                        }
                        return self.open_novel(item);
                    }
                    Err(e) => state.error = Some(e),
                }
            }
            Msg::PageLoaded(generation, i, result) => {
                if generation != state.generation {
                    return Task::none();
                }
                if let Some(slot) = state.slots.get_mut(i) {
                    match result {
                        Ok(p) => *slot = Slot::Ready(p),
                        // A sharper re-decode that failed: keep the page already shown.
                        Err(e) if matches!(slot, Slot::Ready(_)) => tracing::debug!("re-decoding page {i} failed: {e}"),
                        Err(e) => *slot = Slot::Failed(e),
                    }
                }
                if !state.mode_overridden
                    && !state.auto_switched_webtoon
                    && state.auto_webtoon
                    && !matches!(state.mode, ReadingMode::Webtoon | ReadingMode::ContinuousVertical)
                    && detect_webtoon(&state.slot_dims())
                {
                    state.mode = ReadingMode::Webtoon;
                    state.auto_switched_webtoon = true;
                    state.decode_width = decode_width(ReadingMode::Webtoon, window, state.width_pct);
                    let cur = state.current;
                    let y = state.page_top(cur, state.strip_width(window));
                    let load = state.window_around();
                    let scroll = state.scroll.clone();
                    self.toast("Switched to Webtoon mode for this chapter");
                    return if cur > 0 {
                        Task::batch([load, operation::scroll_to(scroll, scrollable::AbsoluteOffset { x: 0.0, y })])
                    } else {
                        load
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
                    // Ctrl + wheel / pinch: zoom (paged) or page width (scrolling).
                    if state.mode.is_paged() {
                        return state.set_zoom(state.zoom + dy.signum() * 0.1);
                    }
                    let pct = state.width_pct + dy.signum() * 5.0;
                    let keep = state.set_width(pct, window, &s.store);
                    return Task::batch([keep, state.redecode_if_needed(window)]);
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
                state.viewport_h = viewport.bounds().height;
                // Settling after a resize: keep steering back to the old place.
                if let Some((p, tries)) = state.restore {
                    let target = state.offset_for(p, width);
                    if (target - state.strip_offset).abs() > 2.0 && tries > 0 {
                        state.restore = Some((p, tries - 1));
                        return operation::scroll_to(state.scroll.clone(), scrollable::AbsoluteOffset { x: 0.0, y: target });
                    }
                    state.restore = None;
                }
                state.progress = state.progress_at(state.strip_offset, state.viewport_h, width);
                let page = state.page_at(top, width);
                let at_end = viewport.relative_offset().y >= 0.999;
                if at_end {
                    state.finished = true;
                }
                if page != state.current {
                    state.current = page;
                    state.save_progress(&s.store);
                    return Task::batch([state.window_around(), state.preload_next(s)]);
                }
            }
            Msg::Mode(mode) => {
                state.mode = mode;
                state.mode_overridden = true;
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
                state.decode_width = decode_width(mode, window, state.width_pct);
                for slot in &mut state.slots {
                    if let Slot::Ready(p) = slot {
                        *slot = Slot::Evicted { width: p.width, height: p.height, bg_color: p.bg_color };
                    }
                }
                return state.window_around();
            }
            Msg::CycleSpread => {
                state.spread = state.spread.next();
                let _ = s.store.set_setting(SPREAD_KEY, state.spread.key());
            }
            Msg::Width(pct) => return state.set_width(pct, window, &s.store),
            // Released the slider: re-decode at the new width (scrolling) or zoom (paged).
            Msg::WidthDone if state.mode.is_paged() => return state.sharpen(),
            Msg::WidthDone => return state.redecode_if_needed(window),
            // While the zoom slider moves, only the display scales; WidthDone sharpens.
            Msg::Zoom(pct) => {
                state.zoom = (pct / 100.0).clamp(ZOOM_MIN, ZOOM_MAX);
                if pct / 100.0 == 1.0 {
                    return state.set_zoom(1.0);
                }
            }
            Msg::Preloaded(generation, chapter, result, client) => {
                if generation != state.generation || !state.preload.as_ref().is_some_and(|p| p.chapter_id == chapter) {
                    return Task::none();
                }
                match result {
                    Ok(paths) => state.preload = Some(Preload { chapter_id: chapter, listed: Some((paths, client)) }),
                    Err(e) => {
                        // Not worth a message: opening the chapter will try again and say why.
                        tracing::debug!("preloading the next chapter failed: {e}");
                        state.preload = None;
                    }
                }
            }
            Msg::PanStart if state.mode.is_paged() && state.zoom > 1.0 => state.panning = true,
            Msg::PanStart => {}
            Msg::PanMove(at) => {
                let from = std::mem::replace(&mut state.pointer, at);
                if state.panning {
                    let (dx, dy) = (from.x - at.x, from.y - at.y);
                    return operation::scroll_by(state.pan.clone(), scrollable::AbsoluteOffset { x: dx, y: dy });
                }
            }
            Msg::PanEnd => state.panning = false,
            Msg::ToggleBookmark => {
                if state.slots.is_empty() {
                    return Task::none();
                }
                let page = state.current;
                let on = !state.bookmarks.contains(&page);
                let _ = s.store.set_page_bookmark(state.bookmark_kind(), state.chapter.id, page as i64, on);
                if on {
                    state.bookmarks.push(page);
                    state.bookmarks.sort_unstable();
                } else {
                    state.bookmarks.retain(|&b| b != page);
                }
                self.toast(if on { format!("Bookmarked page {}", page + 1) } else { format!("Removed the bookmark on page {}", page + 1) });
                return Task::none();
            }
            Msg::Rail(v) => {
                let n = state.slots.len();
                if n == 0 {
                    return Task::none();
                }
                let v = v.clamp(0.0, n as f32);
                state.rail_drag = Some(v);
                if state.mode.is_paged() {
                    let page = ((v.ceil() as usize).max(1) - 1).min(n - 1);
                    if page != state.current {
                        state.current = page;
                        return Task::batch([state.window_around(), state.preload_next(s)]);
                    }
                    return Task::none();
                }
                let y = state.offset_for(v, state.strip_width(window));
                return operation::scroll_to(state.scroll.clone(), scrollable::AbsoluteOffset { x: 0.0, y });
            }
            Msg::RailDone => {
                state.rail_drag = None;
                state.save_progress(&s.store);
            }
            Msg::RailHover(on) => state.rail_hover = on,
            Msg::ChapterRail(i) => state.chapter_drag = Some(i),
            Msg::ChapterHover(on) => state.chapter_hover = on,
            Msg::ChapterRailDone => {
                let Some(i) = state.chapter_drag.take() else { return Task::none() };
                if i == state.chapter_index() {
                    return Task::none();
                }
                let Some(target) = state.chapter_at(i).map(|c| c.id) else { return Task::none() };
                return self.switch_to(target);
            }
            Msg::ToggleFullscreen => {
                let on = !self.fullscreen;
                if on {
                    self.toast("Full screen — move the mouse for controls, Esc or F to leave");
                }
                return self.set_fullscreen(on);
            }
            Msg::RailWheel(delta) => {
                if state.mode.is_paged() {
                    return self.update_reader(Msg::Wheel(delta));
                }
                let dy = match delta {
                    ScrollDelta::Lines { y, .. } => y * 60.0,
                    ScrollDelta::Pixels { y, .. } => y,
                };
                return operation::scroll_by(state.scroll.clone(), scrollable::AbsoluteOffset { x: 0.0, y: -dy });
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
                    m.reload(&s.store);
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
        let window = self.window;
        let (Screen::Reader(state), Some(s)) = (&mut self.screen, &self.session) else { return Task::none() };
        if state.slots.is_empty() {
            return Task::none();
        }
        let next: i64 = if state.spread_active(window) {
            let pairs = spread_pairs(&state.slot_dims(), true);
            let idx = pairs
                .iter()
                .position(|&(a, b)| a == state.current || b == Some(state.current))
                .unwrap_or(0) as i64
                + delta as i64;
            if idx < 0 {
                -1
            } else if idx as usize >= pairs.len() {
                state.slots.len() as i64
            } else {
                pairs[idx as usize].0 as i64
            }
        } else {
            state.current as i64 + delta as i64
        };
        if next >= state.slots.len() as i64 {
            state.finished = true;
            return self.switch_chapter(true);
        }
        if next < 0 {
            return self.switch_chapter(false);
        }
        state.current = next as usize;
        state.save_progress(&s.store);
        let mut tasks = vec![state.window_around(), state.preload_next(s)];
        if state.zoom > 1.0 {
            // A new page starts at its top, on the side reading starts from.
            let x = if state.mode == ReadingMode::RightToLeft { 1.0 } else { 0.0 };
            tasks.push(operation::snap_to(state.pan.clone(), scrollable::RelativeOffset { x, y: 0.0 }));
        }
        Task::batch(tasks)
    }

    fn switch_chapter(&mut self, newer: bool) -> Task<Message> {
        let Screen::Reader(state) = &self.screen else { return Task::none() };
        let target = if newer { state.newer_chapter() } else { state.older_chapter() };
        let Some(target) = target else {
            if newer {
                self.toast("That was the latest chapter");
            }
            return Task::none();
        };
        self.switch_to(target)
    }

    /// Leave this chapter (saving progress) and open another of the same manga / series.
    fn switch_to(&mut self, target: i64) -> Task<Message> {
        let window = self.window;
        let (Screen::Reader(state), Some(s)) = (&mut self.screen, &self.session) else { return Task::none() };
        state.leave(&s.store);
        let Screen::Reader(old) = std::mem::replace(&mut self.screen, Screen::Library(Default::default())) else {
            unreachable!()
        };
        let mut old = old;
        // Listed ahead of time near the end of the last chapter: open it straight away.
        let preloaded = if download_of(&s.store, &old.manga, target).is_none() { old.take_preloaded(target) } else { None };
        let (mut new, task) = match old.local {
            Some(l) => State::open_local(&l.series, target, l.back, s, window),
            None => {
                let mut manga = old.manga;
                manga.chapters = s.store.chapters_shown(manga.entry.id).unwrap_or_default();
                match preloaded {
                    Some(listed) => {
                        let new = State::shell(manga, target, old.mode, s, window);
                        let generation = new.generation;
                        (new, Task::done(Message::Reader(Msg::Listed(generation, Ok(listed)))))
                    }
                    None => State::open(manga, target, old.mode, s, window),
                }
            }
        };
        new.zoom = old.zoom;
        new.width_pct = old.width_pct;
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
            keyboard::Key::Character("f") => return self.update_reader(Msg::ToggleFullscreen),
            keyboard::Key::Character("=") | keyboard::Key::Character("+") if mods.control() && paged => {
                return state.set_zoom(state.zoom + 0.1);
            }
            keyboard::Key::Character("-") if mods.control() && paged => return state.set_zoom(state.zoom - 0.1),
            keyboard::Key::Character("0") if mods.control() && paged => return state.set_zoom(1.0),
            keyboard::Key::Character("=") | keyboard::Key::Character("+") if mods.control() => {
                let pct = state.width_pct + 5.0;
                return Task::batch([self.update_reader(Msg::Width(pct)), self.update_reader(Msg::WidthDone)]);
            }
            keyboard::Key::Character("-") if mods.control() => {
                let pct = state.width_pct - 5.0;
                return Task::batch([self.update_reader(Msg::Width(pct)), self.update_reader(Msg::WidthDone)]);
            }
            keyboard::Key::Character("0") if mods.control() => {
                return Task::batch([self.update_reader(Msg::Width(100.0)), self.update_reader(Msg::WidthDone)]);
            }
            keyboard::Key::Character("b") => return self.update_reader(Msg::ToggleBookmark),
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

/// How the reader's controls are shown.
#[derive(Clone, Copy)]
pub struct Chrome {
    pub fullscreen: bool,
    /// Controls visible (always outside full screen; after mouse movement inside it).
    pub controls: bool,
}

/// Subtitle under the manga title in the reader bar: the chapter name, plus its Source on a
/// merged manga when that setting is on.
pub fn chapter_subtitle(state: &State, s: &Session) -> String {
    if state.show_source && state.manga.merge.is_some() {
        let (source, _, _) = origin(&state.manga, state.chapter.manga_id);
        let name = s.source_name(source);
        if !name.is_empty() {
            return format!("{} · {}", state.chapter.name, name);
        }
    }
    state.chapter.name.clone()
}

pub fn view<'a>(state: &'a State, s: &'a Session, window: Size, chrome: Chrome) -> Element<'a, Message> {
    let body: Element<'a, Message> = if state.loading {
        center(ui::muted("Loading chapter…"))
    } else if let Some(e) = &state.error {
        center(
            column![
                ui::text(format!("Couldn't open this chapter: {e}")).size(16),
                row![
                    button(ui::text("Try again")).on_press(Message::Reader(Msg::Retry)).style(ui::primary),
                    button(ui::text("Back")).on_press(Message::Reader(Msg::Back)).style(ui::secondary),
                ]
                .spacing(10),
            ]
            .spacing(12)
            .align_x(Alignment::Center),
        )
    } else if state.mode.is_paged() {
        with_rail(state, paged(state, window), chrome.controls)
    } else {
        with_rail(state, strip(state, window), chrome.controls)
    };

    let top = container(
        row![
            button(ui::text("← Back")).on_press(Message::Reader(Msg::Back)).style(ui::ghost),
            column![ui::text(&state.manga.entry.title).size(14), ui::muted(chapter_subtitle(state, s))].spacing(0),
            space().width(Length::Fill),
            ui::muted(if state.slots.is_empty() {
                String::new()
            } else {
                match state.active_pair(window) {
                    (a, Some(b)) => format!("Pages {}–{} of {}", a + 1, b + 1, state.slots.len()),
                    (a, None) => format!("Page {} of {}", a + 1, state.slots.len()),
                }
            }),
            bookmark_toggle(state),
            size_control(state),
            spread_toggle(state),
            pick_list(&ReadingMode::ALL[..], Some(state.mode), |m| Message::Reader(Msg::Mode(m))).style(ui::select).font(ui::look().font).text_size(13),
            button(ui::text(if chrome.fullscreen { "Exit full screen" } else { "Full screen" }).size(13))
                .on_press(Message::Reader(Msg::ToggleFullscreen))
                .padding([5, 12])
                .style(ui::chip(chrome.fullscreen)),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .height(BAR_HEIGHT)
    .align_y(Alignment::Center)
    .padding([4, 10])
    .style(|_: &Theme| container::Style { background: Some(ui::look().reader_bar.into()), ..Default::default() });

    // Same tree shape in every state (so scroll positions survive showing/hiding the bar):
    // the bar sits above the pages normally, and floats over them in full screen.
    // The bar always floats over the top as a layer, and a spacer of its height keeps the
    // pages below it outside full screen. Swapping widgets in and out here would rebuild the
    // page view and lose the scroll position.
    let slot = space().height(if chrome.fullscreen { 0.0 } else { BAR_HEIGHT });
    let overlay: Element<'a, Message> = if chrome.controls { top.into() } else { space().into() };
    let bg = state.page_bg(window);
    container(stack![column![slot, body], overlay])
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| container::Style { background: Some(bg.into()), ..Default::default() })
        .into()
}

/// Spread toggle chip (shown in horizontal paged modes).
fn spread_toggle<'a>(state: &'a State) -> Element<'a, Message> {
    if !matches!(state.mode, ReadingMode::RightToLeft | ReadingMode::LeftToRight) {
        return space().width(0).into();
    }
    button(ui::text(state.spread.chip_label()).size(13))
        .on_press(Message::Reader(Msg::CycleSpread))
        .padding([5, 12])
        .style(ui::chip(state.spread != SpreadMode::Single))
        .into()
}

/// Bookmark the current page (B).
fn bookmark_toggle<'a>(state: &'a State) -> Element<'a, Message> {
    let marked = state.bookmarks.contains(&state.current);
    button(ui::text(if marked { "Bookmarked" } else { "Bookmark" }).size(13))
        .on_press_maybe((!state.slots.is_empty()).then_some(Message::Reader(Msg::ToggleBookmark)))
        .padding([5, 12])
        .style(ui::chip(marked))
        .into()
}

/// Page width (scrolling modes) or zoom (paged modes): a slider, its value, and a reset chip.
fn size_control<'a>(state: &'a State) -> Element<'a, Message> {
    let (label, value, range, step, reset, reset_label, on_change): (_, f32, _, f32, f32, _, fn(f32) -> Msg) = if state.mode.is_paged() {
        ("Zoom", (state.zoom * 100.0).round(), 50.0..=300.0, 10.0, 100.0, "Fit", Msg::Zoom)
    } else {
        ("Width", state.width_pct, MIN_WIDTH..=100.0, 5.0, 100.0, "Fill", Msg::Width)
    };
    row![
        ui::muted(label).size(12),
        slider(range, value, move |v| Message::Reader(on_change(v)))
            .step(step)
            .width(110)
            .on_release(Message::Reader(Msg::WidthDone))
            .style(slider_style),
        ui::text(format!("{value:.0}%")).size(12).width(38),
        button(ui::text(reset_label).size(12))
            .on_press(Message::Reader(on_change(reset)))
            .padding([4, 10])
            .style(ui::chip(value == reset)),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

fn slider_style(_: &Theme, status: slider::Status) -> slider::Style {
    slider_look(ui::look(), status)
}

fn slider_look(look: &ui::Look, status: slider::Status) -> slider::Style {
    let hot = !matches!(status, slider::Status::Active);
    slider::Style {
        rail: slider::Rail {
            backgrounds: (look.accent.into(), look.tint.scale_alpha(0.14).into()),
            width: 4.0,
            border: iced::Border { radius: 2.0.into(), ..Default::default() },
        },
        handle: slider::Handle {
            shape: slider::HandleShape::Circle { radius: if hot { 8.0 } else { 7.0 } },
            background: iced::Color::WHITE.into(),
            border_width: 2.0,
            border_color: look.accent,
        },
    }
}

/// Diameter of a rail's handle.
const RAIL_HANDLE: f32 = 18.0;
/// Bookmark marks on the page rail.
const BOOKMARK: iced::Color = iced::Color::from_rgb(1.0, 0.78, 0.30);
/// The chapter rail's colour (the page rail uses the accent).
const CHAPTER_COLOR: iced::Color = iced::Color::from_rgb(0.36, 0.78, 0.96);

/// Place `mark` at `frac` (0 = top, 1 = bottom) along a rail, matching the slider's geometry
/// (positions run between the handle's centre at either end).
fn along<'a>(frac: f32, mark: Element<'a, Message>) -> Element<'a, Message> {
    let a = (frac.clamp(0.0, 1.0) * 1000.0).round() as u16;
    column![
        space().height(RAIL_HANDLE / 2.0),
        column![
            space().height(Length::FillPortion(a.max(1))),
            mark,
            space().height(Length::FillPortion((1000 - a).max(1))),
        ]
        .height(Length::Fill),
        space().height(RAIL_HANDLE / 2.0),
    ]
    .height(Length::Fill)
    .into()
}

/// A dark strip behind a rail, so it stays visible over bright pages.
fn backing<'a>() -> Element<'a, Message> {
    container(container(space()).width(12).height(Length::Fill).style(|_| container::Style {
        background: Some(iced::Color::from_rgba(0.05, 0.05, 0.07, 0.55).into()),
        border: iced::Border { radius: 6.0.into(), ..Default::default() },
        ..Default::default()
    }))
    .width(Length::Fill)
    .height(Length::Fill)
    .align_x(Alignment::Center)
    .padding([RAIL_HANDLE / 2.0 - 6.0, 0.0])
    .into()
}

/// A small pill next to a rail's handle.
fn bubble<'a>(label: String, color: iced::Color, align: Alignment) -> Element<'a, Message> {
    let pill = container(ui::text(label).size(12).color(iced::Color::WHITE).wrapping(text::Wrapping::None))
        .padding([4, 10])
        .style(move |_| container::Style {
            background: Some(iced::Color::from_rgba(0.08, 0.08, 0.11, 0.92).into()),
            border: iced::Border { radius: 999.0.into(), width: 1.0, color: color.scale_alpha(0.7) },
            ..Default::default()
        });
    container(pill).width(Length::Fill).height(24).align_x(align).into()
}

/// The rail's caption ("Chapters" / "Pages"), so it's clear which is which.
fn caption<'a>(label: &'a str, color: iced::Color) -> Element<'a, Message> {
    ui::text(label).size(10).font(ui::look().semibold).color(color.scale_alpha(0.9)).into()
}

/// The rails over the reading area: chapters on the left (blue), pages on the right (accent).
/// Both fill with colour up to where you are; drag or click to move. Hidden in full screen
/// until the mouse moves.
fn with_rail<'a>(state: &'a State, body: Element<'a, Message>, controls: bool) -> Element<'a, Message> {
    let n = state.slots.len();
    if n == 0 {
        return stack![body, space()].into();
    }
    if !controls {
        return stack![body, space()].into();
    }

    // ---- pages (right) ----
    let total = n as f32;
    let value = state.rail_value().clamp(0.0, total);
    // The slider runs bottom-up; flip it so the start of the chapter is at the top.
    let page_slider = vertical_slider(0.0..=total, total - value, move |v| Message::Reader(Msg::Rail(total - v)))
        .step(total / 2000.0)
        .width(26)
        .height(Length::Fill)
        .on_release(Message::Reader(Msg::RailDone))
        .style(|t, st| rail_style(t, st, ui::look().accent));
    let mut page_layers = stack![backing(), page_slider].width(26).height(Length::Fill);
    for &b in &state.bookmarks {
        let mark = container(container(space()).width(14).height(3).style(|_| container::Style {
            background: Some(BOOKMARK.into()),
            border: iced::Border { radius: 2.0.into(), ..Default::default() },
            ..Default::default()
        }))
        .width(Length::Fill)
        .align_x(Alignment::Center);
        page_layers = page_layers.push(along((b as f32 + 0.5) / total, mark.into()));
    }
    let page_rail = column![
        container(caption("PAGES", ui::look().accent)).width(26).align_x(Alignment::Center),
        mouse_area(page_layers)
            .on_enter(Message::Reader(Msg::RailHover(true)))
            .on_exit(Message::Reader(Msg::RailHover(false)))
            .on_scroll(|d| Message::Reader(Msg::RailWheel(d))),
    ]
    .spacing(4)
    .height(Length::Fill);
    let page_bubble: Element<'a, Message> = if state.rail_hover || state.rail_drag.is_some() {
        let page = if state.mode.is_paged() { state.current + 1 } else { (value.floor() as usize + 1).min(n) };
        let mark = if state.bookmarks.contains(&(page - 1)) { "  ·  bookmarked" } else { "" };
        column![space().height(18), along(value / total, bubble(format!("Page {page} / {n}{mark}"), ui::look().accent, Alignment::End))]
            .width(190)
            .into()
    } else {
        space().width(190).into()
    };

    // ---- chapters (left) ----
    let chapters = state.manga.chapters.len();
    let (chapter_rail, chapter_bubble): (Element<'a, Message>, Element<'a, Message>) = if chapters > 1 {
        let last = (chapters - 1) as f32;
        let at = state.chapter_drag.unwrap_or_else(|| state.chapter_index());
        let slider = vertical_slider(0.0..=last, last - at as f32, move |v| {
            Message::Reader(Msg::ChapterRail((last - v).round().clamp(0.0, last) as usize))
        })
        .step(1.0)
        .width(26)
        .height(Length::Fill)
        .on_release(Message::Reader(Msg::ChapterRailDone))
        .style(|t, st| rail_style(t, st, CHAPTER_COLOR));
        let rail = column![
            container(caption("CHAPTERS", CHAPTER_COLOR)).width(26).align_x(Alignment::Center),
            mouse_area(stack![backing(), slider].width(26).height(Length::Fill))
                .on_enter(Message::Reader(Msg::ChapterHover(true)))
                .on_exit(Message::Reader(Msg::ChapterHover(false))),
        ]
        .spacing(4)
        .align_x(Alignment::Center)
        .height(Length::Fill);
        let bubble_el: Element<'a, Message> = if state.chapter_hover || state.chapter_drag.is_some() {
            let name = state.chapter_at(at).map(|c| c.name.as_str()).unwrap_or("");
            let hint = if state.chapter_drag.is_some_and(|i| i != state.chapter_index()) { "  ·  let go to open" } else { "" };
            column![
                space().height(18),
                along(at as f32 / last, bubble(format!("{name}  ({} / {chapters}){hint}", at + 1), CHAPTER_COLOR, Alignment::Start)),
            ]
            .width(320)
            .into()
        } else {
            space().width(320).into()
        };
        (rail.into(), bubble_el)
    } else {
        (space().width(26).into(), space().width(320).into())
    };

    stack![
        body,
        container(
            row![chapter_rail, chapter_bubble, space().width(Length::Fill), page_bubble, page_rail]
                .spacing(4)
                .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .padding([10, 8]),
    ]
    .into()
}

fn rail_style(_: &Theme, status: slider::Status, color: iced::Color) -> slider::Style {
    let hot = !matches!(status, slider::Status::Active);
    // The read part glows brighter toward the handle.
    let read = iced::gradient::Linear::new(iced::Radians(std::f32::consts::PI))
        .add_stop(0.0, color.scale_alpha(0.55))
        .add_stop(1.0, iced::Color { a: 1.0, ..mix(color, iced::Color::WHITE, 0.2) });
    slider::Style {
        rail: slider::Rail {
            // (below the handle = still to read, above = read)
            backgrounds: (iced::Color::WHITE.scale_alpha(if hot { 0.22 } else { 0.14 }).into(), iced::Background::Gradient(read.into())),
            width: if hot { 8.0 } else { 6.0 },
            border: iced::Border { radius: 4.0.into(), ..Default::default() },
        },
        handle: slider::Handle {
            shape: slider::HandleShape::Circle { radius: RAIL_HANDLE / 2.0 - if hot { 0.0 } else { 2.0 } },
            background: iced::Color::WHITE.into(),
            border_width: 3.0,
            border_color: color,
        },
    }
}

fn mix(a: iced::Color, b: iced::Color, t: f32) -> iced::Color {
    iced::Color::from_rgb(a.r + (b.r - a.r) * t, a.g + (b.g - a.g) * t, a.b + (b.b - a.b) * t)
}

fn center<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content).width(Length::Fill).height(Length::Fill).align_x(Alignment::Center).align_y(Alignment::Center).into()
}

fn page_status<'a>(slot: &'a Slot) -> Element<'a, Message> {
    match slot {
        Slot::Failed(e) => column![
            ui::text(format!("This page didn't load: {e}")).size(14),
            button(ui::text("Retry")).on_press(Message::Reader(Msg::Retry)).style(ui::secondary)
        ]
        .spacing(8)
        .align_x(Alignment::Center)
        .into(),
        _ => ui::muted("Loading…").into(),
    }
}

fn spread_slot<'a>(slot: &'a Slot, align_x: iced::alignment::Horizontal, half_w: f32, avail_h: f32) -> Element<'a, Message> {
    let inner: Element<'a, Message> = match slot {
        Slot::Ready(p) if !p.slices.is_empty() && p.width > 0 && p.height > 0 => {
            let scale = (half_w / p.width as f32).min(avail_h / p.height as f32);
            let w = (p.width as f32 * scale).max(1.0);
            let h = (p.height as f32 * scale).max(1.0);
            image(p.slices[0].handle.clone())
                .content_fit(iced::ContentFit::Contain)
                .width(w)
                .height(h)
                .into()
        }
        other => center(page_status(other)),
    };
    container(inner)
        .width(Length::FillPortion(1))
        .height(Length::Fill)
        .align_x(align_x)
        .align_y(Alignment::Center)
        .into()
}

fn paged<'a>(state: &'a State, window: Size) -> Element<'a, Message> {
    let rtl = state.mode == ReadingMode::RightToLeft;
    let (first, second) = state.active_pair(window);
    let page: Element<'a, Message> = if let Some(b) = second {
        // Two-page spread: RTL puts the first page on the right, LTR puts it on the left,
        // hugging the center spine so split double-page art meets cleanly.
        let (left_idx, right_idx) = if rtl { (b, first) } else { (first, b) };
        let half_w = (window.width / 2.0).max(100.0);
        let avail_h = (window.height - BAR_HEIGHT).max(100.0);
        row![
            spread_slot(&state.slots[left_idx], iced::alignment::Horizontal::Right, half_w, avail_h),
            spread_slot(&state.slots[right_idx], iced::alignment::Horizontal::Left, half_w, avail_h),
        ]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    } else {
        match &state.slots[first] {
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
                .id(state.pan.clone())
                .height(Length::Fill)
                .into()
            }
            other => center(page_status(other)),
        }
    };
    // Click/tap halves of the screen to turn pages (direction follows the Reading Mode).
    let (left, right) = if rtl { (Msg::Next, Msg::Prev) } else { (Msg::Prev, Msg::Next) };
    let zones = row![
        mouse_area(space().width(Length::Fill).height(Length::Fill)).on_press(Message::Reader(left)),
        mouse_area(space().width(Length::Fill).height(Length::Fill)).on_press(Message::Reader(right)),
    ];
    let zoomed = state.zoom > 1.0;
    let layers = if zoomed { stack![page] } else { stack![page, zones] };
    let area = mouse_area(layers).on_scroll(|d| Message::Reader(Msg::Wheel(d)));
    if !zoomed {
        return area.into();
    }
    // Zoomed in: drag the page to pan around it.
    area.on_press(Message::Reader(Msg::PanStart))
        .on_release(Message::Reader(Msg::PanEnd))
        .on_exit(Message::Reader(Msg::PanEnd))
        .on_move(|p| Message::Reader(Msg::PanMove(p)))
        .interaction(if state.panning { iced::mouse::Interaction::Grabbing } else { iced::mouse::Interaction::Grab })
        .into()
}

fn strip<'a>(state: &'a State, window: Size) -> Element<'a, Message> {
    let width = state.strip_width(window);
    let gap = state.gap();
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
                button(ui::text("Next chapter")).on_press_maybe(state.newer_chapter().map(|_| Message::Reader(Msg::NextChapter))).style(ui::primary),
            ]
            .spacing(10),
        )
        .padding(30),
    );
    scrollable(container(col).width(Length::Fill).align_x(Alignment::Center))
        .direction(scrollable::Direction::Vertical(scrollable::Scrollbar::hidden()))
        .id(state.scroll.clone())
        .on_scroll(|v| Message::Reader(Msg::Scrolled(v)))
        .height(Length::Fill)
        .into()
}

fn local_mode_key(series: &str) -> String {
    format!("local_mode:{series}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_slider_track_shows_in_every_theme() {
        use crate::ui::tests::{contrast, over};
        for look in [&ui::DARK, &ui::BOOK] {
            let style = slider_look(look, slider::Status::Active);
            let iced::Background::Color(track) = style.rail.backgrounds.1 else { panic!("track is a colour") };
            // The reader's top bar sits on the page colours; the empty part of the track must show on them.
            for bg in [look.bg, look.surface_hi] {
                assert!(contrast(over(track, bg), bg) >= 1.15, "track hidden on {bg:?} in {:?}", look.dark);
            }
        }
    }

    #[test]
    fn page_under_a_scroll_position_counts_gaps() {
        // Three 1000 px pages with 12 px gaps: page 1 spans 1012..2024.
        let h = [1000.0, 1000.0, 1000.0];
        assert_eq!(page_index_at(h, 12.0, 0.0), 0);
        assert_eq!(page_index_at(h, 12.0, 1011.0), 0);
        assert_eq!(page_index_at(h, 12.0, 1012.0), 1);
        assert_eq!(page_index_at(h, 12.0, 2023.0), 1);
        assert_eq!(page_index_at(h, 12.0, 2030.0), 2);
        assert_eq!(page_index_at(h, 12.0, 99_999.0), 2);
        // Ignoring the gaps would move to page 2 too early: 2010 is still inside page 1.
        assert_eq!(page_index_at(h, 0.0, 2010.0), 2);
        assert_eq!(page_index_at(h, 12.0, 2010.0), 1);
    }

    #[test]
    fn redecodes_only_when_it_helps() {
        // Zooming in on a big image: sharper copy.
        assert!(needs_redecode(2000, 2000, 3000));
        // The image is only 1200 px wide: decoding larger gains nothing.
        assert!(!needs_redecode(2000, 1200, 3000));
        // Small steps don't re-decode.
        assert!(!needs_redecode(2000, 2000, 2200));
        // Zoomed back out a lot: smaller copy to save memory.
        assert!(needs_redecode(4096, 4096, 2000));
        assert!(!needs_redecode(2000, 2000, 2000));
    }

    #[test]
    fn detect_webtoon_recognises_long_strips_and_ignores_manga() {
        // Standard manga pages (~1.42 aspect ratio) and a double-page spread (~0.71).
        let manga = [Some((1000, 1420)), Some((1000, 1420)), Some((2000, 1420)), Some((1000, 1420))];
        assert!(!detect_webtoon(&manga));

        // One tall webtoon strip (>= 3.0).
        let single_strip = [Some((800, 3200)), None, None];
        assert!(detect_webtoon(&single_strip));

        // Shorter sliced webtoon pages (median >= 2.2 across 3+ pages).
        let sliced = [Some((800, 1900)), Some((800, 1850)), Some((800, 2000))];
        assert!(detect_webtoon(&sliced));

        // Only 2 moderately tall pages isn't enough without a 3x strip.
        let two_tall = [Some((800, 1900)), Some((800, 1900))];
        assert!(!detect_webtoon(&two_tall));
    }

    #[test]
    fn spread_pairs_handles_cover_and_wide_spreads() {
        let p = Some((1000, 1420)); // portrait
        let w = Some((2000, 1420)); // wide double-page spread
        // Cover alone (0), then (1,2), then 3 alone because 4 is wide, then 4 alone, then (5,6), then 7 alone.
        let dims = [p, p, p, p, w, p, p, p];
        assert_eq!(
            spread_pairs(&dims, true),
            vec![(0, None), (1, Some(2)), (3, None), (4, None), (5, Some(6)), (7, None)]
        );
        // Without cover_single: (0,1), (2,3), (4), (5,6), (7).
        assert_eq!(
            spread_pairs(&dims, false),
            vec![(0, Some(1)), (2, Some(3)), (4, None), (5, Some(6)), (7, None)]
        );
    }

    #[test]
    fn spread_mode_round_trips_and_cycles() {
        for m in SpreadMode::ALL {
            assert_eq!(SpreadMode::from_key(m.key()), m);
        }
        assert_eq!(SpreadMode::Auto.next(), SpreadMode::Double);
        assert_eq!(SpreadMode::Double.next(), SpreadMode::Single);
        assert_eq!(SpreadMode::Single.next(), SpreadMode::Auto);
    }

    /// A (Source 1: 2, 1) merged with B (Source 2: 3, 2); A's 2 is shown, B's behind it.
    fn merged_two(app: &mut crate::app::App) -> (i64, i64, i64) {
        app.test_sources();
        let (a, b) = (app.test_manga_on(1, "A"), app.test_manga_on(2, "B"));
        let s = app.session.as_mut().unwrap();
        for (m, ns) in [(a, [2.0, 1.0]), (b, [3.0, 2.0])] {
            let list: Vec<inkreel_core::library::SourceChapter> = ns
                .iter()
                .enumerate()
                .map(|(i, n)| inkreel_core::library::SourceChapter { url: format!("{m}:{n}"), name: format!("{m}:{n}"), chapter_number: *n, source_order: i as i64, ..Default::default() })
                .collect();
            s.store.sync_chapters(m, &list).unwrap();
        }
        s.store.set_favorite(a, true).unwrap();
        let m = s.store.merge_manga(a, b).unwrap().id();
        s.reload_library();
        (m, a, b)
    }

    fn chapter_of(app: &crate::app::App, manga: i64, n: f64) -> i64 {
        app.session.as_ref().unwrap().store.chapters(manga).unwrap().into_iter().find(|c| c.chapter_number == n).unwrap().id
    }

    #[test]
    fn deleting_after_reading_takes_the_hidden_copys_download_too() {
        let (dir, mut app) = crate::app::App::for_test();
        let (m, a, b) = merged_two(&mut app);
        let (a2, b2) = (chapter_of(&app, a, 2.0), chapter_of(&app, b, 2.0));
        let s = app.session.as_ref().unwrap();
        s.store.set_setting(crate::downloads::DELETE_AFTER_READ_KEY, "1").unwrap();
        let file = dir.path().join("b2.cbz");
        std::fs::write(&file, b"cbz").unwrap();
        s.store.record_download(b2, &file, 3, 10).unwrap();
        let _ = app.open_manga(m, None);
        let _ = app.open_reader(a2);
        let crate::app::Screen::Reader(r) = &mut app.screen else { panic!("the reader") };
        r.slots = vec![Slot::Pending];
        r.finished = true;
        r.leave(&app.session.as_ref().unwrap().store);
        assert!(app.session.as_ref().unwrap().store.downloaded_chapters(b).unwrap().is_empty(), "B's copy was the one read");
    }

    #[test]
    fn the_chapter_rail_holds_when_the_chapter_read_becomes_a_hidden_copy() {
        let (_dir, mut app) = crate::app::App::for_test();
        let (m, _a, b) = merged_two(&mut app);
        let b2 = chapter_of(&app, b, 2.0);
        let s = app.session.as_ref().unwrap();
        let b_ref = s.store.merge_sources(m).unwrap()[1].ref_id;
        s.store.move_merge_source(b_ref, true).unwrap();
        let _ = app.open_manga(m, None);
        let _ = app.open_reader(b2);
        let s = app.session.as_ref().unwrap();
        s.store.move_merge_source(b_ref, false).unwrap();
        let crate::app::Screen::Reader(r) = &mut app.screen else { panic!("the reader") };
        r.manga.chapters = s.store.chapters_shown(m).unwrap();
        // Oldest first: 1, 2, 3; the 2 is read.
        assert_eq!(r.chapter_index(), 1);
    }
}
