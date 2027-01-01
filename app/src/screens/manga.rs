//! A manga's page: details, Library membership, categories, Reading Mode, chapters.

use iced::{
    Alignment, Element, Length, Task, Theme,
    widget::{button, checkbox, column, container, pick_list, row, scrollable, space, text},
};
use inkreel_core::{
    ChapterFilter, ChapterInfo, ChapterSort, ChapterView, LibraryEntry, ProfileStore,
    library::{MangaDetails, SourceChapter},
};

use crate::{
    app::{App, CoverKey, Message, Screen},
    mode::ReadingMode,
    screens::{edit_info, home, library::cover_view, merge, reader},
    ui,
};

pub struct State {
    pub entry: LibraryEntry,
    pub chapters: Vec<ChapterInfo>,
    pub back: Box<Screen>,
    pub loading: bool,
    pub error: Option<String>,
    pub show_categories: bool,
    /// Sort and filters for the chapter list (Mihon's `chapterFlags`, saved per manga).
    pub view: ChapterView,
    pub show_chapter_filters: bool,
    /// Every scanlator with chapters here, and the ones hidden. `chapters` leaves out the hidden.
    pub scanlators: Vec<String>,
    pub hidden_scanlators: Vec<String>,
    pub downloaded: std::collections::HashSet<i64>,
    /// Known page counts per chapter id.
    pub page_counts: std::collections::HashMap<i64, i64>,
    /// Page bookmarks in reading order: (chapter id, chapter name, page).
    pub bookmarks: Vec<(i64, String, i64)>,
    /// The Edit info form, while it's open (it takes the page's place).
    pub edit: Option<edit_info::State>,
    /// The "Similar titles" section.
    pub similar: crate::similar::Section,
    /// A merged manga's Sources (`None`: a plain manga).
    pub merge: Option<merge::Panel>,
    /// Merged manga: its Sources (their manga ids) whose refresh hasn't answered yet.
    pub refreshing: Vec<i64>,
    /// Merged manga: the Sources whose refresh failed this time, "Source: why".
    pub refresh_failures: Vec<String>,
    /// This manga is a Source of a merged manga: `(merged_id, merged_title)` (so it can't be merged again).
    pub in_merged: Option<(i64, String)>,
    /// Merged manga: the copies hidden behind a shown chapter (their ids).
    pub copies: std::collections::HashMap<i64, Vec<i64>>,
}

fn merged_parent(store: &ProfileStore, id: i64) -> Option<(i64, String)> {
    let mid = store.merged_for(id).ok().flatten()?;
    let title = store.manga(mid).ok().flatten().map(|m| m.title).unwrap_or_default();
    Some((mid, title))
}

impl State {
    pub fn new(entry: LibraryEntry, back: Box<Screen>, store: &ProfileStore) -> Self {
        let chapters = store.chapters_shown(entry.id).unwrap_or_default();
        let view = store.chapter_view(entry.id).unwrap_or_default();
        let scanlators = all_scanlators(store, entry.id);
        let hidden_scanlators = store.excluded_scanlators(entry.id).unwrap_or_default();
        let downloaded = store.downloaded_chapters(entry.id).unwrap_or_default();
        let page_counts = store.chapter_page_counts(entry.id).unwrap_or_default();
        let bookmarks = store.manga_page_bookmarks(entry.id).unwrap_or_default();
        let merge = merge::Panel::load(store, entry.id);
        let copies = if merge.is_some() { copies_of(store, entry.id) } else { Default::default() };
        Self {
            in_merged: merged_parent(store, entry.id),
            merge,
            refreshing: Vec::new(),
            refresh_failures: Vec::new(),
            copies,
            entry,
            chapters,
            back,
            loading: false,
            error: None,
            show_categories: false,
            view,
            show_chapter_filters: false,
            scanlators,
            hidden_scanlators,
            downloaded,
            page_counts,
            bookmarks,
            edit: None,
            similar: Default::default(),
        }
    }

    pub fn reload(&mut self, store: &ProfileStore) {
        if let Ok(Some(e)) = store.manga(self.entry.id) {
            self.entry = e;
        }
        self.chapters = store.chapters_shown(self.entry.id).unwrap_or_default();
        self.scanlators = all_scanlators(store, self.entry.id);
        self.hidden_scanlators = store.excluded_scanlators(self.entry.id).unwrap_or_default();
        self.downloaded = store.downloaded_chapters(self.entry.id).unwrap_or_default();
        self.page_counts = store.chapter_page_counts(self.entry.id).unwrap_or_default();
        self.bookmarks = store.manga_page_bookmarks(self.entry.id).unwrap_or_default();
        self.in_merged = merged_parent(store, self.entry.id);
        if let Some(panel) = &mut self.merge {
            panel.reload(store, self.entry.id);
            self.copies = copies_of(store, self.entry.id);
        }
    }

    /// For an empty page (a local series in the reader).
    pub fn bare(entry: LibraryEntry, chapters: Vec<ChapterInfo>) -> Self {
        Self {
            entry,
            chapters,
            back: Box::new(Screen::Library(Default::default())),
            loading: false,
            error: None,
            show_categories: false,
            view: ChapterView::default(),
            show_chapter_filters: false,
            scanlators: Vec::new(),
            hidden_scanlators: Vec::new(),
            downloaded: Default::default(),
            page_counts: Default::default(),
            bookmarks: Vec::new(),
            edit: None,
            similar: Default::default(),
            merge: None,
            in_merged: None,
            refreshing: Vec::new(),
            refresh_failures: Vec::new(),
            copies: Default::default(),
        }
    }

    /// Mark chapters of this page's list read or unread (on a merged manga, their hidden
    /// copies with them).
    fn set_read(&self, store: &ProfileStore, ids: &[i64], read: bool) -> inkreel_core::Result<()> {
        if self.merge.is_some() { store.set_chapters_read_with_copies(self.entry.id, ids, read) } else { store.set_chapters_read(ids, read) }
    }

    /// Whether this chapter, or on a merged manga a copy behind it, is downloaded.
    fn is_downloaded(&self, chapter: i64) -> bool {
        self.downloaded.contains(&chapter) || self.copies.get(&chapter).is_some_and(|l| l.iter().any(|c| self.downloaded.contains(c)))
    }

    /// The chapters the list shows with its filters and sort. On a merged manga a chapter is
    /// downloaded when a hidden copy of it is.
    pub fn shown_chapters(&self) -> Vec<&ChapterInfo> {
        let downloaded: std::collections::HashSet<i64> = self.chapters.iter().filter(|c| self.is_downloaded(c.id)).map(|c| c.id).collect();
        self.view.apply(&self.chapters, &downloaded)
    }

    /// Page bookmarks on a chapter, its hidden copies' included.
    pub fn bookmarks_on(&self, chapter: i64) -> usize {
        let copies = self.copies.get(&chapter);
        self.bookmarks.iter().filter(|b| b.0 == chapter || copies.is_some_and(|l| l.contains(&b.0))).count()
    }

    /// The chapter "Continue" / "Start" should open: the oldest unread one.
    pub fn next_to_read(&self) -> Option<&ChapterInfo> {
        self.chapters.iter().rev().find(|c| !c.read).or(self.chapters.last())
    }
}

#[derive(Clone, Debug)]
pub enum Msg {
    Refresh(bool),
    /// The manga's id, then how its refresh went.
    Refreshed(i64, Result<usize, String>),
    Back,
    ToggleLibrary,
    ShowCategories,
    ToggleCategory(i64, bool),
    Mode(ModeChoice),
    Read(i64),
    /// Open a chapter at a bookmarked page.
    OpenBookmark(i64, i64),
    RemoveBookmark(i64, i64),
    Continue,
    MarkRead(i64, bool),
    /// Mark every chapter before this one read (Mihon's "Mark previous as read").
    MarkPreviousRead(i64),
    /// Mihon's chapter bookmark (kept in Backups both ways).
    Bookmark(i64, bool),
    MarkAllRead,
    FlipOrder,
    SortBy(ChapterSort),
    ShowChapterFilters,
    ChapterFilter(ChapterFilter),
    /// Show (true) or hide a scanlator's chapters.
    Scanlator(String, bool),
    ClearChapterFilters,
    Download(i64),
    CancelDownload(i64),
    DeleteDownload(i64),
    Bulk(Bulk),
    Migrate,
    /// Open the Edit info form.
    EditInfo,
    /// Open the manga's page on the Source's website in the system browser.
    OpenWeb,
    WebOpened(Result<(), String>),
    /// Open the merged manga this Source belongs to.
    OpenMerged(i64),
}

/// The "Download…" menu on a manga's page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bulk {
    NextUnread5,
    AllUnread,
    All,
    Cancel,
    DeleteAll,
}

impl Bulk {
    const ALL: [Bulk; 5] = [Bulk::NextUnread5, Bulk::AllUnread, Bulk::All, Bulk::Cancel, Bulk::DeleteAll];
}

impl std::fmt::Display for Bulk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Bulk::NextUnread5 => "Next 5 unread",
            Bulk::AllUnread => "All unread",
            Bulk::All => "All chapters",
            Bulk::Cancel => "Cancel queued",
            Bulk::DeleteAll => "Delete downloads",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModeChoice {
    Default,
    Mode(ReadingMode),
}

impl std::fmt::Display for ModeChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ModeChoice::Default => f.write_str("Profile default"),
            ModeChoice::Mode(m) => m.fmt(f),
        }
    }
}

impl App {
    pub fn update_manga(&mut self, msg: Msg) -> Task<Message> {
        // A refresh's answer is for the page that asked, which may be under another by now.
        if let Msg::Refreshed(id, result) = msg {
            let Some(s) = &mut self.session else { return Task::none() };
            // A merged manga's page waits for each of its Sources.
            let wanted = |m: &State| m.loading && if m.merge.is_some() { m.refreshing.contains(&id) } else { m.entry.id == id };
            let Some(state) = self.screen.find_manga_mut(&wanted) else { return Task::none() };
            if state.merge.is_some() {
                state.refreshing.retain(|x| *x != id);
                match result {
                    Ok(_) => {
                        let _ = s.store.clear_update_failure(id);
                    }
                    Err(e) => {
                        let source = s.store.manga(id).ok().flatten().map_or(0, |m| m.source);
                        state.refresh_failures.push(format!("{}: {e}", s.source_name(source)));
                    }
                }
                if state.refreshing.is_empty() {
                    state.loading = false;
                    // The Info Source's title and details may have changed.
                    let _ = s.store.copy_merge_info(state.entry.id);
                    state.error = (!state.refresh_failures.is_empty()).then(|| state.refresh_failures.join("; "));
                    s.reload_library();
                }
                // What came is shown at once, without waiting for the slowest Source.
                state.reload(&s.store);
                return Task::none();
            }
            state.loading = false;
            match result {
                Ok(_) => {
                    // Its chapters came through, so it isn't failing to update any more.
                    if s.update_failures.iter().any(|f| f.manga_id == id) {
                        let _ = s.store.clear_update_failure(id);
                        s.reload_library();
                    }
                    state.reload(&s.store);
                }
                Err(e) => state.error = Some(e),
            }
            return Task::none();
        }
        let (Screen::Manga(state), Some(s)) = (&mut self.screen, &mut self.session) else { return Task::none() };
        match msg {
            Msg::Refresh(force) => {
                if state.loading {
                    return Task::none();
                }
                state.error = None;
                if let Some(panel) = &state.merge {
                    // Every Source that's checked for new chapters, each as its own manga.
                    // (Only those still here: one that isn't would never answer.)
                    let sources: Vec<_> =
                        panel.sources.iter().filter(|x| x.updates).filter_map(|x| x.manga_id).filter_map(|id| s.store.manga(id).ok().flatten()).collect();
                    state.refresh_failures.clear();
                    state.refreshing = sources.iter().map(|m| m.id).collect();
                    state.loading = !sources.is_empty();
                    let tasks: Vec<_> = sources
                        .into_iter()
                        .map(|m| {
                            let details = force || s.store.source_details(m.id).ok().flatten().is_none_or(|d| d.description.is_none());
                            let id = m.id;
                            Task::perform(
                                refresh(s.runner.clone(), self.data.clone(), s.profile.id, m.id, m.source, m.url, m.source_title, details),
                                move |r| Message::Manga(Msg::Refreshed(id, r)),
                            )
                        })
                        .collect();
                    return Task::batch(tasks);
                }
                state.loading = true;
                let (id, source, url, title) =
                    (state.entry.id, state.entry.source, state.entry.url.clone(), state.entry.source_title.clone());
                // The Source's own description, not an edited one: without it, its details were never fetched.
                let details = force
                    || s.store.source_details(id).ok().flatten().is_none_or(|d| d.description.is_none());
                return Task::perform(
                    refresh(s.runner.clone(), self.data.clone(), s.profile.id, id, source, url, title, details),
                    move |r| Message::Manga(Msg::Refreshed(id, r)),
                );
            }
            Msg::Refreshed(..) => {}
            Msg::OpenWeb => {
                let runner = s.runner.clone();
                let (source, url, title) = (state.entry.source, state.entry.url.clone(), state.entry.source_title.clone());
                return Task::perform(
                    async move {
                        let c = runner.client().await?;
                        let m = c.resolve_manga(source, &url, &title).await.map_err(|e| e.to_string())?;
                        let web = c.manga_web_url(m.id).await.map_err(|e| e.to_string())?;
                        let web = web.ok_or_else(|| "This Source has no web page for it".to_owned())?;
                        open::that_detached(&web).map_err(|e| format!("Couldn't open the browser: {e}"))
                    },
                    |r| Message::Manga(Msg::WebOpened(r)),
                );
            }
            Msg::WebOpened(r) => {
                if let Err(e) = r {
                    self.toast(e);
                }
            }
            Msg::Migrate => {
                let from = state.entry.clone();
                let here = std::mem::replace(&mut self.screen, Screen::Library(Default::default()));
                return self.open_migrate(from, Box::new(here));
            }
            Msg::EditInfo => self.open_edit_info(),
            Msg::OpenMerged(id) => {
                if matches!(&*state.back, Screen::Manga(m) if m.entry.id == id) {
                    let back = std::mem::replace(&mut state.back, Box::new(Screen::Library(Default::default())));
                    s.reload_library();
                    self.screen = *back;
                    if let Screen::Manga(m) = &mut self.screen {
                        m.reload(&s.store);
                    }
                    return Task::none();
                }
                return self.open_manga_own(id, None);
            }
            // Back out of the form first (it asks if there are changes).
            Msg::Back if state.edit.is_some() => return self.update_edit_info(edit_info::Msg::Cancel),
            Msg::Back => {
                let back = std::mem::replace(&mut state.back, Box::new(Screen::Library(Default::default())));
                s.reload_library();
                self.screen = *back;
                // What was read meanwhile shows up where we came back to.
                match &mut self.screen {
                    Screen::History(h) => h.reload(&s.store),
                    // Another manga's page (this one was opened from its Similar titles).
                    Screen::Manga(m) => m.reload(&s.store),
                    Screen::Home(h) => *h = crate::screens::home::State::load(&s.store, &s.library),
                    _ => {}
                }
            }
            Msg::ToggleLibrary => {
                let fav = !state.entry.favorite;
                // A merged manga goes and comes back with its Sources.
                if let Err(e) = s.store.set_in_library(state.entry.id, fav) {
                    self.error(e.to_string());
                    return Task::none();
                }
                state.reload(&s.store);
                s.reload_library();
                state.show_categories = fav && !s.categories.is_empty();
            }
            Msg::ShowCategories => state.show_categories = !state.show_categories,
            Msg::ToggleCategory(cat, on) => {
                let mut cats = state.entry.categories.clone();
                cats.retain(|c| *c != cat);
                if on {
                    cats.push(cat);
                }
                let _ = s.store.set_manga_categories(state.entry.id, &cats);
                state.reload(&s.store);
                s.reload_library();
            }
            Msg::Mode(choice) => {
                let flags = match choice {
                    ModeChoice::Default => state.entry.viewer_flags.map(|f| f & !crate::mode::MASK).filter(|f| *f != 0),
                    ModeChoice::Mode(m) => Some(m.apply(state.entry.viewer_flags)),
                };
                let _ = s.store.set_viewer_flags(state.entry.id, flags);
                state.reload(&s.store);
            }
            Msg::Read(chapter) => return self.open_reader(chapter),
            Msg::OpenBookmark(chapter, page) => return self.open_reader_at(chapter, Some(page.max(0) as usize)),
            Msg::RemoveBookmark(chapter, page) => {
                let _ = s.store.set_page_bookmark("chapter", chapter, page, false);
                state.bookmarks.retain(|b| (b.0, b.2) != (chapter, page));
            }
            Msg::Continue => {
                if let Some(c) = state.next_to_read() {
                    let id = c.id;
                    return self.open_reader(id);
                }
            }
            Msg::MarkRead(id, read) => {
                let _ = state.set_read(&s.store, &[id], read);
                state.reload(&s.store);
            }
            Msg::MarkPreviousRead(id) => {
                // Chapters are newest first, so the ones before this are the ones after it.
                let ids: Vec<i64> = state.chapters.iter().skip_while(|c| c.id != id).skip(1).map(|c| c.id).collect();
                let _ = state.set_read(&s.store, &ids, true);
                state.reload(&s.store);
            }
            Msg::Bookmark(id, on) => {
                let _ = if on || state.merge.is_none() {
                    s.store.set_bookmark(id, on)
                } else {
                    s.store.clear_bookmark_with_copies(state.entry.id, id)
                };
                state.reload(&s.store);
            }
            Msg::MarkAllRead => {
                let ids: Vec<i64> = state.chapters.iter().map(|c| c.id).collect();
                let _ = state.set_read(&s.store, &ids, true);
                state.reload(&s.store);
            }
            Msg::FlipOrder | Msg::SortBy(_) | Msg::ChapterFilter(_) | Msg::ClearChapterFilters => {
                state.view = match msg {
                    Msg::FlipOrder => state.view.flip(),
                    Msg::SortBy(sort) => state.view.with_sort(sort),
                    Msg::ChapterFilter(f) => state.view.cycle(f),
                    _ => state.view.clear_filters(),
                };
                let _ = s.store.set_chapter_view(state.entry.id, state.view);
                if matches!(msg, Msg::ClearChapterFilters) && !state.hidden_scanlators.is_empty() {
                    let _ = s.store.set_excluded_scanlators(state.entry.id, &[]);
                    state.reload(&s.store);
                }
            }
            Msg::ShowChapterFilters => state.show_chapter_filters = !state.show_chapter_filters,
            Msg::Scanlator(name, show) => {
                let mut hidden = state.hidden_scanlators.clone();
                hidden.retain(|h| *h != name);
                if !show {
                    hidden.push(name);
                }
                let _ = s.store.set_excluded_scanlators(state.entry.id, &hidden);
                state.reload(&s.store);
            }
            Msg::Download(id) => return self.enqueue_downloads(&[id]),
            Msg::CancelDownload(id) => return self.cancel_download(id),
            Msg::DeleteDownload(id) => {
                // On a merged manga the Download may be of a copy behind this chapter.
                for copy in state.copies.get(&id).into_iter().flatten() {
                    let _ = s.store.delete_download(*copy);
                }
                let _ = s.store.delete_download(id);
                state.reload(&s.store);
            }
            Msg::Bulk(b) => {
                // Oldest first, so reading order matches download order.
                let oldest_first = state.chapters.iter().rev();
                let ids: Vec<i64> = match b {
                    Bulk::NextUnread5 => oldest_first.filter(|c| !c.read).take(5).map(|c| c.id).collect(),
                    Bulk::AllUnread => oldest_first.filter(|c| !c.read).map(|c| c.id).collect(),
                    Bulk::All => oldest_first.map(|c| c.id).collect(),
                    Bulk::Cancel => {
                        let mine: Vec<i64> = state.chapters.iter().map(|c| c.id).collect();
                        let tasks: Vec<_> = mine.into_iter().map(|id| self.cancel_download(id)).collect();
                        return Task::batch(tasks);
                    }
                    Bulk::DeleteAll => {
                        for id in state.downloaded.clone() {
                            let _ = s.store.delete_download(id);
                        }
                        state.reload(&s.store);
                        return Task::none();
                    }
                };
                return self.enqueue_downloads(&ids);
            }
        }
        Task::none()
    }

    pub fn open_reader(&mut self, chapter_id: i64) -> Task<Message> {
        self.open_reader_at(chapter_id, None)
    }

    pub fn open_reader_at(&mut self, chapter_id: i64, page: Option<usize>) -> Task<Message> {
        let Some(s) = &self.session else { return Task::none() };
        let Screen::Manga(_) = &self.screen else { return Task::none() };
        let manga_screen = std::mem::replace(&mut self.screen, Screen::Library(Default::default()));
        let Screen::Manga(m) = manga_screen else { unreachable!() };
        // On a merged manga, a chapter hidden behind another's copy (History has it, say)
        // opens as the one in front of it, so next and previous follow the list. Not a page
        // bookmark on it: that page is of that copy.
        let chapter_id = match m.copies.iter().find(|(_, hidden)| hidden.contains(&chapter_id)) {
            Some((shown, _)) if page.is_none() && !m.chapters.iter().any(|c| c.id == chapter_id) => *shown,
            _ => chapter_id,
        };
        let mode = reader::effective_mode(&s.store, m.entry.viewer_flags);
        let (mut state, task) = reader::State::open(m, chapter_id, mode, s, self.window);
        state.start_page = page;
        self.screen = Screen::Reader(state);
        task
    }
}

/// Fetch a manga's chapters (and its details, when asked) from its Source and save them.
/// Answers how many chapters are new.
#[allow(clippy::too_many_arguments)]
async fn refresh(
    runner: crate::runner_handle::RunnerHandle,
    data: inkreel_core::DataDir,
    profile: i64,
    id: i64,
    source: i64,
    url: String,
    title: String,
    details: bool,
) -> Result<usize, String> {
                        let c = runner.client().await?;
                        let m = c.resolve_manga(source, &url, &title).await.map_err(|e| e.to_string())?;
                        let (m, chapters) = c.fetch_manga(m.id, details, true).await.map_err(|e| e.to_string())?;
                        tokio::task::spawn_blocking(move || {
                            let store = ProfileStore::open(&data, profile)?;
                            if details {
                                store.upsert_manga(&MangaDetails {
                                    source: m.source_id,
                                    url: m.url,
                                    title: m.title,
                                    artist: m.artist,
                                    author: m.author,
                                    description: m.description,
                                    genre: m.genre,
                                    status: m.status,
                                    thumbnail_url: m.thumbnail_url,
                                })?;
                            }
                            let chapters: Vec<SourceChapter> = chapters
                                .into_iter()
                                .map(|c| SourceChapter {
                                    url: c.url,
                                    name: c.name,
                                    scanlator: c.scanlator,
                                    date_upload: c.upload_date,
                                    chapter_number: c.chapter_number,
                                    source_order: c.source_order,
                                })
                                .collect();
                            store.sync_chapters(id, &chapters)
                        })
                        .await
                        .map_err(|e| e.to_string())?
                        .map_err(|e| e.to_string())
}

/// A merged manga's hidden copies, by the chapter shown in front of them.
fn copies_of(store: &ProfileStore, merged: i64) -> std::collections::HashMap<i64, Vec<i64>> {
    let copies = store.gathered(merged).map(|g| g.copies).unwrap_or_default();
    copies.into_iter().map(|(shown, hidden)| (shown, hidden.into_iter().map(|c| c.id).collect())).collect()
}

/// Why Library Update keeps failing for this manga, with Retry (a refresh from the Source,
/// which clears the failure when it works).
fn failure_block<'a>(f: &'a inkreel_core::UpdateFailure, loading: bool) -> Element<'a, Message> {
    container(
        row![
            column![
                ui::text("Failing to update").size(15).font(ui::look().semibold).color(ui::look().danger),
                ui::text(&f.reason).size(13),
                ui::muted(crate::screens::update_failures::since_line(f)).size(12),
            ]
            .spacing(3)
            .width(Length::Fill),
            button(ui::text(if loading { "Retrying…" } else { "Retry" }).size(14))
                .on_press_maybe((!loading).then_some(Message::Manga(Msg::Refresh(true))))
                .style(ui::secondary),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .padding([10, 14])
    .style(|_: &Theme| container::Style {
        background: Some(ui::look().danger.scale_alpha(0.08).into()),
        border: iced::Border { radius: ui::look().radius.into(), width: 1.0, color: ui::look().danger.scale_alpha(0.45) },
        ..Default::default()
    })
    .into()
}

/// Shown on a Source's own manga page when it belongs to a merged manga.
fn merged_note<'a>(id: i64, title: &'a str) -> Element<'a, Message> {
    let label = if title.is_empty() {
        "Part of a merged manga.".to_owned()
    } else {
        format!("Part of merged manga \"{title}\".")
    };
    container(
        row![
            ui::muted(label).width(Length::Fill),
            button(ui::text("Open merged manga").size(13))
                .on_press(Message::Manga(Msg::OpenMerged(id)))
                .style(ui::secondary),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .padding([8, 12])
    .style(ui::surface)
    .into()
}

/// Author, artist, Source and status under the title. A name searches every Source for it
/// (as in Komikku), except on Local Library items.
fn people_line<'a>(e: &'a LibraryEntry, merged: Option<&merge::Panel>, s: &'a crate::app::Session) -> Element<'a, Message> {
    let names: Vec<&String> = [e.author.as_ref(), e.artist.as_ref().filter(|a| e.author.as_ref() != Some(*a))]
        .into_iter()
        .flatten()
        .filter(|x| !x.trim().is_empty())
        .collect();
    let from = merged.map_or_else(|| s.source_name(e.source), |panel| merge::line(panel, s));
    let rest = [from, ui::status_label(e.status).to_owned()]
        .into_iter()
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join("  ·  ");
    if e.source == 0 {
        let all = names.iter().map(|n| n.as_str()).chain(std::iter::once(rest.as_str())).collect::<Vec<_>>().join("  ·  ");
        return ui::muted(all).into();
    }
    let mut line = row![].spacing(6).align_y(Alignment::Center);
    for name in names {
        line = line.push(
            iced::widget::tooltip(
                button(ui::text(name.as_str()).size(14))
                    .on_press(Message::Similar(crate::similar::Msg::Find(name.trim().to_owned())))
                    .padding([1, 6])
                    .style(ui::chip(false)),
                container(ui::text("Search all sources for this name").size(13)).padding([4, 8]).style(ui::surface),
                iced::widget::tooltip::Position::Bottom,
            ),
        );
    }
    line.push(ui::muted(rest)).wrap().into()
}

pub fn view<'a>(state: &'a State, s: &'a crate::app::Session) -> Element<'a, Message> {
    let e = &state.entry;
    if let Some(edit) = &state.edit {
        return edit_info::view(edit, s, e.id);
    }
    let cover = container(cover_view(s.cover(CoverKey::Manga(e.id)), &e.title)).width(210).height(310);
    let lib_btn = if e.favorite {
        button(ui::text("In Library ✓")).on_press(Message::Manga(Msg::ToggleLibrary)).style(ui::secondary)
    } else {
        button(ui::text("Add to Library")).on_press(Message::Manga(Msg::ToggleLibrary)).style(ui::primary)
    };
    let continue_label = match state.next_to_read() {
        Some(c) if state.chapters.iter().any(|c| c.read) || c.last_page_read > 0 => format!("Continue: {}", c.name),
        Some(_) => "Start reading".to_owned(),
        None => "No chapters yet".to_owned(),
    };
    let mode_choices: Vec<ModeChoice> =
        std::iter::once(ModeChoice::Default).chain(ReadingMode::ALL.into_iter().map(ModeChoice::Mode)).collect();
    let current_mode = e
        .viewer_flags
        .and_then(ReadingMode::from_flags)
        .map(ModeChoice::Mode)
        .unwrap_or(ModeChoice::Default);

    let mut actions = row![
        button(ui::text(continue_label).size(15))
            .on_press_maybe(state.next_to_read().map(|_| Message::Manga(Msg::Continue)))
            .style(ui::primary),
        lib_btn,
        button(ui::text("Categories")).on_press(Message::Manga(Msg::ShowCategories)).style(ui::secondary),
        button(ui::text("Edit info")).on_press_maybe((e.source != 0).then_some(Message::Manga(Msg::EditInfo))).style(ui::secondary),
    ]
    .spacing(8);
    match &state.merge {
        // Migrate and the web page belong to one Source: they're on each Source's own page.
        Some(panel) => {
            actions = actions.push(
                button(ui::text(if panel.open { "Sources ▴" } else { "Sources ▾" }))
                    .on_press(Message::Merge(merge::Msg::Toggle))
                    .style(ui::secondary),
            );
        }
        None => {
            actions = actions
                .push(button(ui::text("Migrate")).on_press_maybe((e.source != 0).then_some(Message::Manga(Msg::Migrate))).style(ui::secondary))
                // One of a merged manga's Sources is merged already; more are added on that one's page.
                .push(
                    button(ui::text("Merge"))
                        .on_press_maybe((e.source != 0 && state.in_merged.is_none()).then_some(Message::Merge(merge::Msg::Add)))
                        .style(ui::secondary),
                )
                .push(
                    button(ui::text("Open in browser")).on_press_maybe((e.source != 0).then_some(Message::Manga(Msg::OpenWeb))).style(ui::secondary),
                );
        }
    }
    let actions = actions
        .push(
            button(ui::text(if state.loading { "Refreshing…" } else { "Refresh" }))
                .on_press_maybe((!state.loading).then_some(Message::Manga(Msg::Refresh(true))))
                .style(ui::secondary),
        )
        .wrap();

    let mut meta = column![
        ui::text(&e.title).size(26),
        people_line(e, state.merge.as_ref(), s),
        actions,
        row![
            ui::muted("Reading Mode"),
            pick_list(mode_choices, Some(current_mode), |m| Message::Manga(Msg::Mode(m))).style(ui::select).font(ui::look().font).text_size(14),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    ]
    .spacing(12);
    if let Some(panel) = state.merge.as_ref().filter(|p| p.open) {
        meta = meta.push(merge::view(panel, &e.title, s));
    }
    if let Some((mid, title)) = &state.in_merged {
        meta = meta.push(merged_note(*mid, title));
    }
    if let Some(f) = s.failure(e.id) {
        meta = meta.push(failure_block(f, state.loading));
    }
    if !state.chapters.is_empty() {
        meta = meta.push(progress_block(state));
    }
    if !state.bookmarks.is_empty() {
        meta = meta.push(bookmarks_block(state));
    }
    if state.show_categories {
        let mut cats = column![].spacing(4);
        if s.categories.is_empty() {
            cats = cats.push(ui::muted("No categories yet. Create them in Settings."));
        }
        for c in &s.categories {
            let id = c.id;
            cats = cats.push(
                checkbox(e.categories.contains(&id))
                    .font(ui::look().font).label(if c.hidden { format!("{} (hidden)", c.name.trim()) } else { c.name.trim().to_owned() })
                    .on_toggle(move |on| Message::Manga(Msg::ToggleCategory(id, on))),
            );
        }
        meta = meta.push(ui::card(cats));
    }
    // Above the tags and the description, which can be long. Not for Local Library items:
    // there's no Source to search and no title AniList would know.
    if e.source != 0 {
        meta = meta.push(crate::similar::view(&state.similar, e, s));
    }
    if !e.genre.is_empty() {
        meta = meta.push(ui::muted(e.genre.join(" · ")));
    }
    if let Some(d) = &e.description {
        meta = meta.push(ui::text(d).size(14));
    }
    // The failure card above already says it when a refresh fails the same way.
    if let Some(err) = state.error.as_ref().filter(|err| s.failure(e.id).is_none_or(|f| &f.reason != *err)) {
        let what = if state.merge.is_some() { format!("Couldn't refresh from {err}") } else { format!("Couldn't refresh from the Source: {err}") };
        meta = meta.push(ui::text(what).size(14).style(|t: &Theme| text::Style {
            color: Some(t.extended_palette().danger.base.color),
        }));
    }

    let header = row![cover, meta.width(Length::Fill)].spacing(24);

    let unread = state.chapters.iter().filter(|c| !c.read).count();
    let shown = state.shown_chapters();
    let mut counts = row![ui::text(format!("{} chapters", state.chapters.len())).size(18), ui::muted(format!("{unread} unread"))]
        .spacing(12)
        .align_y(Alignment::Center);
    if shown.len() < state.chapters.len() {
        counts = counts.push(ui::muted(format!("{} shown", shown.len())));
    }
    if !state.hidden_scanlators.is_empty() {
        let n = state.hidden_scanlators.len();
        counts = counts.push(ui::muted(if n == 1 { "1 scanlator hidden".to_owned() } else { format!("{n} scanlators hidden") }));
    }
    let filters_on = state.view.filtered() || !state.hidden_scanlators.is_empty();
    let chapters_header = row![
        counts,
        space().width(Length::Fill),
        button(ui::text(if filters_on { "Filter ●" } else { "Filter" }).size(14))
            .on_press(Message::Manga(Msg::ShowChapterFilters))
            .style(if state.show_chapter_filters || filters_on { ui::secondary } else { ui::ghost }),
        pick_list(sort_choices(state.merge.is_some()), Some(SortChoice(state.view.sort(), state.merge.is_some())), |v| Message::Manga(Msg::SortBy(v.0)))
            .style(ui::select).font(ui::look().font)
            .text_size(14),
        ui::link_button(order_label(state.view), Message::Manga(Msg::FlipOrder)),
        ui::link_button("Mark all read", Message::Manga(Msg::MarkAllRead)),
        pick_list(&Bulk::ALL[..], None::<Bulk>, |b| Message::Manga(Msg::Bulk(b))).style(ui::select).font(ui::look().font)
            .placeholder(if state.downloaded.is_empty() {
                "Download…".to_owned()
            } else {
                format!("Downloaded {}", state.chapters.iter().filter(|c| state.is_downloaded(c.id)).count())
            })
            .text_size(14),
    ]
    .spacing(12)
    .align_y(Alignment::Center);

    let mut list = column![].spacing(2);
    for c in shown.iter().copied() {
        let dl = if state.is_downloaded(c.id) {
            Dl::Done
        } else {
            match s.downloads.status(c.id) {
                Some(crate::downloads::ChapterStatus::Queued) => Dl::Queued,
                Some(crate::downloads::ChapterStatus::Downloading(d, t)) => Dl::Running(d, t),
                Some(crate::downloads::ChapterStatus::Failed(_)) => Dl::Failed,
                None => Dl::None,
            }
        };
        // On a merged manga, which Source the chapter is from.
        let from = state.merge.as_ref().and_then(|p| p.source_of(c.manga_id)).map(|source| s.source_name(source));
        list = list.push(chapter_row(c, dl, state.page_counts.get(&c.id).copied(), state.bookmarks_on(c.id), from));
    }
    if state.chapters.is_empty() {
        list = list.push(ui::muted(if state.loading {
            "Loading chapters…"
        } else if state.merge.is_some() {
            "No chapters found on its Sources."
        } else {
            "No chapters found on this Source."
        }));
    } else if shown.is_empty() {
        list = list.push(ui::muted("No chapters match these filters."));
    }
    let mut chapters_block = column![chapters_header].spacing(12);
    if state.show_chapter_filters {
        chapters_block = chapters_block.push(chapter_filters(state));
    }

    column![
        container(row![button(ui::text("← Back")).on_press(Message::Manga(Msg::Back)).style(ui::ghost)]).padding([8, 12]),
        scrollable(column![header, chapters_block, list].spacing(18).padding([8, 28])).height(Length::Fill),
    ]
    .into()
}

fn all_scanlators(store: &ProfileStore, manga_id: i64) -> Vec<String> {
    // A merged manga's chapters are its Sources'.
    let mut names: Vec<String> = store
        .chapter_owners(manga_id)
        .unwrap_or_default()
        .into_iter()
        .flat_map(|id| store.chapters(id).unwrap_or_default())
        .filter_map(|c| c.scanlator.filter(|s| !s.trim().is_empty()))
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    names
}

fn order_label(view: ChapterView) -> &'static str {
    match (view.sort(), view.descending()) {
        (ChapterSort::Source | ChapterSort::UploadDate, true) => "Newest first",
        (ChapterSort::Source | ChapterSort::UploadDate, false) => "Oldest first",
        (ChapterSort::Number, true) => "Highest first",
        (ChapterSort::Number, false) => "Lowest first",
        (ChapterSort::Name, true) => "Z–A",
        (ChapterSort::Name, false) => "A–Z",
    }
}

/// Unread / Downloaded / Bookmarked chips (plain → ✓ only → ✕ not) and, when chapters come
/// from more than one scanlator, a checkbox per scanlator.
fn chapter_filters<'a>(state: &'a State) -> Element<'a, Message> {
    let mut chips = row![ui::muted("Show")].spacing(6).align_y(Alignment::Center);
    for f in ChapterFilter::ALL {
        let b = match state.view.filter(f) {
            1 => button(ui::text(format!("✓ {}", f.label())).size(13)).style(ui::chip(true)),
            -1 => button(ui::text(format!("✕ {}", f.label())).size(13)).style(ui::chip_excluded),
            _ => button(ui::text(f.label()).size(13)).style(ui::chip(false)),
        };
        chips = chips.push(b.on_press(Message::Manga(Msg::ChapterFilter(f))).padding([4, 10]));
    }
    if state.view.filtered() || !state.hidden_scanlators.is_empty() {
        chips = chips.push(
            button(ui::text("Clear").size(13)).on_press(Message::Manga(Msg::ClearChapterFilters)).padding([4, 10]).style(ui::ghost),
        );
    }
    let mut body = column![chips].spacing(12);
    if state.scanlators.len() > 1 || !state.hidden_scanlators.is_empty() {
        let boxes = state.scanlators.iter().map(|name| -> Element<'a, Message> {
            let shown = !state.hidden_scanlators.contains(name);
            let n = name.clone();
            checkbox(shown).font(ui::look().font).label(name.as_str()).on_toggle(move |on| Message::Manga(Msg::Scanlator(n.clone(), on))).into()
        });
        body = body.push(column![ui::muted("Scanlators"), row(boxes).spacing(16).wrap()].spacing(8));
    }
    ui::card(body).into()
}

#[derive(Clone, Copy)]
enum Dl {
    None,
    Queued,
    Running(usize, usize),
    Failed,
    Done,
}

/// "30 of 178 chapters read", where you are in the current chapter, and the bar.
fn progress_block<'a>(state: &'a State) -> Element<'a, Message> {
    let total = state.chapters.len();
    let read = state.chapters.iter().filter(|c| c.read).count();
    let next = state.chapters.iter().rev().find(|c| !c.read);
    let pages = next.and_then(|c| state.page_counts.get(&c.id).copied());
    let in_chapter = next.map_or(0.0, |c| home::chapter_fraction(c.last_page_read, pages));
    let fraction = if total > 0 { (read as f32 + in_chapter) / total as f32 } else { 0.0 };
    let mut line = row![ui::text(format!("{read} of {total} chapters read")).size(13), space().width(Length::Fill)];
    if let Some(c) = next.filter(|c| c.last_page_read > 0) {
        let at = match pages {
            Some(n) => format!("{}  ·  page {} of {n}", c.name, c.last_page_read + 1),
            None => format!("{}  ·  page {}", c.name, c.last_page_read + 1),
        };
        line = line.push(ui::muted(at).size(13));
    } else if read == total {
        line = line.push(ui::muted("All caught up").size(13));
    }
    column![line, home::progress(fraction)].spacing(6).max_width(640).into()
}

/// Page bookmarks across the manga, oldest chapter first; click to jump there.
fn bookmarks_block<'a>(state: &'a State) -> Element<'a, Message> {
    let chips = state.bookmarks.iter().map(|(ch, name, page)| -> Element<'a, Message> {
        let open = button(ui::text(format!("{name}  ·  p. {}", page + 1)).size(13))
            .on_press(Message::Manga(Msg::OpenBookmark(*ch, *page)))
            .padding([5, 10])
            .style(ui::chip(false));
        let remove = button(ui::text("×").size(13)).on_press(Message::Manga(Msg::RemoveBookmark(*ch, *page))).padding([5, 8]).style(ui::ghost);
        row![open, remove].spacing(0).align_y(Alignment::Center).into()
    });
    column![
        ui::text(format!("Bookmarks ({})", state.bookmarks.len())).size(14).font(ui::look().semibold),
        row(chips).spacing(6).wrap(),
    ]
    .spacing(8)
    .into()
}

fn chapter_row<'a>(c: &'a ChapterInfo, dl: Dl, pages: Option<i64>, bookmarks: usize, from: Option<String>) -> Element<'a, Message> {
    let read = c.read;
    let dim = move |t: &Theme| text::Style {
        color: Some(t.extended_palette().background.base.text.scale_alpha(if read { 0.45 } else { 1.0 })),
    };
    let title: Element<'a, Message> = if c.bookmark {
        row![ui::text("★").size(14).color(ui::look().warning), ui::text(&c.name).size(15).style(dim)].spacing(6).align_y(Alignment::Center).into()
    } else {
        ui::text(&c.name).size(15).style(dim).into()
    };
    let mut info = column![title].spacing(2);
    let mut sub = Vec::new();
    if c.date_upload > 0 {
        sub.push(format_date(c.date_upload));
    }
    if let Some(s) = c.scanlator.as_ref().filter(|s| !s.is_empty()) {
        sub.push(s.clone());
    }
    sub.extend(from);
    if bookmarks > 0 {
        sub.push(if bookmarks == 1 { "1 bookmark".to_owned() } else { format!("{bookmarks} bookmarks") });
    }
    if !sub.is_empty() {
        info = info.push(ui::muted(sub.join("  ·  ")));
    }
    // Where you are in this chapter.
    let state_col: Element<'a, Message> = if c.read {
        ui::muted("Read").size(12).into()
    } else if c.last_page_read > 0 {
        let label = match pages {
            Some(n) => format!("Page {} of {n}", c.last_page_read + 1),
            None => format!("Page {}", c.last_page_read + 1),
        };
        let bar: Element<'a, Message> = match pages {
            Some(n) => home::chapter_progress(home::chapter_fraction(c.last_page_read, Some(n))),
            None => space().height(3).into(),
        };
        column![ui::muted(label).size(12), bar].spacing(4).width(130).into()
    } else {
        space().width(0).into()
    };
    let id = c.id;
    let small = |label: String, msg: Msg| button(ui::text(label).size(12)).on_press(Message::Manga(msg)).style(ui::ghost);
    let download = match dl {
        Dl::None => small("Download".into(), Msg::Download(id)),
        Dl::Queued => small("Queued · cancel".into(), Msg::CancelDownload(id)),
        Dl::Running(d, t) => small(format!("Downloading {d}/{t} · cancel"), Msg::CancelDownload(id)),
        Dl::Failed => small("Download failed · retry".into(), Msg::Download(id)),
        Dl::Done => small("Downloaded ✓ · delete".into(), Msg::DeleteDownload(id)),
    };
    row![
        button(info).on_press(Message::Manga(Msg::Read(c.id))).style(ui::ghost).width(Length::Fill),
        state_col,
        download,
        small(if c.bookmark { "Unbookmark".into() } else { "Bookmark".into() }, Msg::Bookmark(id, !c.bookmark)),
        button(ui::text(if c.read { "Mark unread" } else { "Mark read" }).size(12))
            .on_press(Message::Manga(Msg::MarkRead(c.id, !c.read)))
            .style(ui::ghost),
        small("Mark previous read".into(), Msg::MarkPreviousRead(id)),
    ]
    .align_y(Alignment::Center)
    .into()
}

pub fn format_date(ms: i64) -> String {
    // Days since epoch → civil date (no timezone dependency needed for a date label).
    let days = ms.div_euclid(86_400_000);
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// A chapter sort as the menu names it. A merged manga's "Source order" is the order the merge
/// puts its Sources' chapters in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SortChoice(pub ChapterSort, pub bool);

impl std::fmt::Display for SortChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SortChoice(ChapterSort::Source, true) => f.write_str("Merged order"),
            SortChoice(sort, _) => sort.fmt(f),
        }
    }
}

pub fn sort_choices(merged: bool) -> Vec<SortChoice> {
    ChapterSort::ALL.iter().map(|&s| SortChoice(s, merged)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;

    fn page(app: &App) -> &State {
        match &app.screen {
            Screen::Manga(m) => m,
            _ => panic!("not on a manga's page"),
        }
    }

    /// Open `id`'s page over whatever is showing.
    fn open_over(app: &mut App, id: i64) {
        let here = std::mem::replace(&mut app.screen, Screen::Library(Default::default()));
        let _ = app.open_manga(id, Some(Box::new(here)));
    }

    #[test]
    fn a_refresh_answer_goes_to_its_own_page_even_under_another() {
        let (_dir, mut app) = App::for_test();
        let (a, b) = (app.test_manga("A"), app.test_manga("B"));
        open_over(&mut app, a);
        assert!(page(&app).loading);
        // B's page opens over A's (from a Similar titles cover) while A still refreshes.
        open_over(&mut app, b);
        let _ = app.update_manga(Msg::Refreshed(a, Err("A failed".into())));
        assert!(page(&app).loading && page(&app).error.is_none(), "B is still waiting for its own answer");
        let _ = app.update_manga(Msg::Refreshed(b, Ok(0)));
        assert!(!page(&app).loading);
        let _ = app.update_manga(Msg::Back);
        assert_eq!(page(&app).entry.id, a);
        assert!(!page(&app).loading, "A isn't left refreshing forever");
        assert_eq!(page(&app).error.as_deref(), Some("A failed"));
    }

    #[test]
    fn a_page_come_back_to_shows_what_changed_meanwhile() {
        let (_dir, mut app) = App::for_test();
        let (a, b) = (app.test_manga("A"), app.test_manga("B"));
        open_over(&mut app, a);
        open_over(&mut app, b);
        app.session.as_ref().unwrap().store.set_favorite(a, true).unwrap();
        let _ = app.update_manga(Msg::Back);
        assert!(page(&app).entry.favorite);
    }
}
