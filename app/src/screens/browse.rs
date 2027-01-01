//! Browse: the Profile's installed Sources, their Popular/Latest lists, and search.

use iced::{
    Alignment, Element, Length, Task,
    widget::{
        button, checkbox, column, container, grid, image, mouse_area, pick_list, row, scrollable, sensor, space,
    },
};
use inkreel_core::{library::MangaDetails, saved_search::SavedSearch};
use inkreel_runner::{Filter, FilterList, Listing, MangaPage, RunnerManga, SortState, TriState};

use crate::{
    app::{App, CoverKey, CoverState, Message, RunnerState, Screen, Session, Tab, icon_key},
    screens::library::cover_view,
    ui,
};

pub struct State {
    pub source: Option<i64>,
    pub listing: Listing,
    pub query: String,
    pub results: Vec<RunnerManga>,
    pub page: u32,
    pub has_next: bool,
    pub loading: bool,
    pub error: Option<String>,
    pub filter: String,
    /// "Search all sources": the box, and the results once searched.
    pub global_query: String,
    pub global: Option<crate::screens::search::Global>,
    /// The open Source's filters (None until loaded, or if it has none).
    pub filters: Option<FilterList>,
    pub filters_open: bool,
    /// Filter groups shown open, by position.
    pub expanded: std::collections::HashSet<usize>,
    pub filter_error: Option<String>,
    /// This Source's saved searches.
    pub saved: Vec<SavedSearch>,
    /// The name box: `None` saves a new search, `Some(id)` renames one; and the name typed.
    pub naming: Option<(Option<i64>, String)>,
    pub confirm: Option<SavedConfirm>,
    /// The saved search whose Rename / Delete menu is open (right-click).
    pub saved_menu: Option<i64>,
    /// The saved search last run: its name is on the results tab until something changes.
    pub active_saved: Option<String>,
    /// What running a saved search couldn't do ("2 saved filters no longer exist…").
    pub saved_note: Option<String>,
    /// A saved search to run once this Source's filters have loaded (opened from a Feed's title).
    pub pending_saved: Option<i64>,
    /// The Source list shows the Feed page instead (its rows are on the `Session`).
    pub show_feed: bool,
    /// This is a Search all run from a manga's page: where its Back goes.
    pub global_back: Option<GlobalBack>,
}

/// A Search all opened from a manga's page (a suggested title, or an author's name).
pub struct GlobalBack {
    /// The manga's title, for "← Back to …".
    pub title: String,
    pub page: Box<Screen>,
    /// Browse as the person left it in its tab, put back when the search is closed. `None`:
    /// it wasn't set aside (it's under the page, or was never opened).
    pub browse: Option<Box<State>>,
    /// The search is for picking a manga to merge with this one (a plain or a merged manga).
    pub merging: Option<Merging>,
}

/// Picking the same manga on another Source, from a manga's Merge button.
pub struct Merging {
    pub into: i64,
    /// The manga itself and the Sources it already has: (Source, address).
    pub taken: std::collections::HashSet<(i64, String)>,
    /// The result clicked, while "Merge … into …?" is asked.
    pub pick: Option<RunnerManga>,
    /// What else the question has to say: an earlier merged manga is reused, or replaced, or
    /// the one merged into comes back to the Library; or why it can't be merged.
    pub note: Option<String>,
    /// The result picked is a Source of another merged manga: no Merge to press.
    pub refused: bool,
}

/// A question shown under the saved searches.
#[derive(Clone, Debug, PartialEq)]
pub enum SavedConfirm {
    /// Saving under a name this Source already has.
    Replace(String),
    Delete(i64),
}

impl Default for State {
    fn default() -> Self {
        Self {
            source: None,
            listing: Listing::Popular,
            query: String::new(),
            results: Vec::new(),
            page: 1,
            has_next: false,
            loading: false,
            error: None,
            filter: String::new(),
            global_query: String::new(),
            global: None,
            filters: None,
            filters_open: false,
            expanded: Default::default(),
            filter_error: None,
            saved: Vec::new(),
            naming: None,
            confirm: None,
            saved_menu: None,
            active_saved: None,
            saved_note: None,
            pending_saved: None,
            show_feed: false,
            global_back: None,
        }
    }
}

impl State {
    fn loaded(&mut self, page: u32, result: Result<MangaPage, String>) {
        if page != self.page {
            return;
        }
        self.loading = false;
        match result {
            Ok(p) => {
                self.has_next = p.has_next_page;
                self.results.extend(p.mangas);
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// Close the name box, a question and a saved search's menu.
    pub fn close_saved_prompts(&mut self) {
        self.naming = None;
        self.confirm = None;
        self.saved_menu = None;
    }

    /// Something changed after a saved search ran: the results tab goes back to normal.
    fn saved_changed(&mut self) {
        self.active_saved = None;
        self.saved_note = None;
        // And one from a Feed's title that was still waiting for the filters isn't run on top.
        self.pending_saved = None;
    }

    /// This Source's saved searches, read again (a Restore in Settings can add some).
    pub fn reload_saved(&mut self, s: &Session) {
        self.saved = self.source.and_then(|id| s.store.saved_searches(id).ok()).unwrap_or_default();
    }

    /// Save the search text and filters as they are now under `name` (replacing one with that name).
    fn save_current(&mut self, s: &Session, name: &str) -> inkreel_core::Result<()> {
        let Some(source) = self.source else { return Ok(()) };
        let filters = self.filters.as_ref().map_or_else(|| "[]".to_owned(), FilterList::saved_json);
        s.store.save_search(source, name, self.query.trim(), &filters)?;
        self.close_saved_prompts();
        self.reload_saved(s);
        Ok(())
    }

    fn filters_loaded(&mut self, source: i64, result: Result<FilterList, String>) {
        if self.source != Some(source) {
            return;
        }
        match result {
            // Don't throw away filters the person is setting.
            Ok(list) if self.filters.as_ref().is_none_or(|f| f.active() == 0) => {
                self.filter_error = None;
                self.filters = (!list.is_empty()).then_some(list);
            }
            Ok(_) => {}
            // A saved search waiting for these filters (from a Feed's title) isn't run without
            // them: its name over unfiltered results would be wrong.
            Err(e) if self.pending_saved.take().is_some() => {
                self.loading = false;
                self.error = Some(e);
            }
            Err(e) => self.filter_error = Some(e),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Msg {
    PickSource(i64),
    Sources,
    Listing(Listing),
    Query(String),
    Search,
    Loaded(u32, Result<MangaPage, String>),
    More,
    Open(i64),
    Filter(String),
    Lang(LangChoice),
    GlobalQuery(String),
    GlobalSearch,
    CloseGlobal,
    OpenFound(i64),
    /// Load the open Source's list again (its settings changed).
    Reload,
    /// Open a Source's settings.
    Settings(i64),
    FiltersLoaded(i64, Result<FilterList, String>),
    ToggleFilters,
    SetFilter((usize, Option<usize>), FilterInput),
    Expand(usize),
    ResetFilters,
    ApplyFilters,
    /// Save: open the name box.
    SaveSearch,
    SavedName(String),
    SubmitSavedName,
    /// Close the name box, a question, or a saved search's menu.
    CancelSaved,
    /// Yes to the question (replace / delete).
    ConfirmSaved,
    RunSaved(i64),
    /// Right-click on a saved search: its Rename / Delete menu.
    SavedMenu(i64),
    RenameSaved(i64),
    AskDeleteSaved(i64),
}

/// What a saved search's filters couldn't apply on this Source, from `apply_saved_json`.
pub fn saved_note(skipped: Result<usize, ()>) -> Option<String> {
    match skipped {
        Ok(0) => None,
        Ok(1) => Some("1 saved filter no longer exists on this Source".to_owned()),
        Ok(n) => Some(format!("{n} saved filters no longer exist on this Source")),
        Err(()) => Some("This saved search's filters couldn't be read".to_owned()),
    }
}

/// Fill in a saved search's text and filters and run it. A Source without filters runs the text.
fn run_saved(state: &mut State, s: &Session, saved: SavedSearch) -> Task<Message> {
    state.saved_note = match state.filters.as_mut() {
        Some(list) => saved_note(list.apply_saved_json(&saved.filters_json).map_err(|_| ())),
        None => None,
    };
    state.close_saved_prompts();
    state.query = saved.query;
    state.listing = Listing::Search;
    state.active_saved = Some(saved.name);
    fetch(state, s, 1)
}

/// A change to one filter in the panel.
#[derive(Clone, Debug)]
pub enum FilterInput {
    Check(bool),
    /// Ignore → include → exclude.
    CycleTri,
    Text(String),
    Select(usize),
    /// Pick a sort; picking the current one flips its direction.
    Sort(usize),
}

/// A Select filter's choice.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Indexed(usize, String);

impl std::fmt::Display for Indexed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

/// The name box for saving or renaming a saved search.
fn saved_name_box() -> iced::widget::Id {
    iced::widget::Id::new("browse-saved-name")
}

/// Save needs something to save: search text or a filter set.
fn can_save(state: &State) -> bool {
    state.source.is_some()
        && (!state.query.trim().is_empty() || state.filters.as_ref().is_some_and(|f| f.active() > 0))
}

/// Search boxes Ctrl+F focuses: the open Source's, or "Search all sources" on the Source list.
pub const SOURCE_SEARCH_ID: &str = "browse-source-search";
pub const GLOBAL_SEARCH_ID: &str = "browse-global-search";

/// Profile setting: the language Browse and Extensions show ("" = all).
pub const LANG_KEY: &str = "source_lang";
/// Profile setting: "0" hides 18+ Sources and Extensions (like Mihon's "Show NSFW" switch).
pub const NSFW_KEY: &str = "show_nsfw";

/// A language in the Browse / Extensions dropdown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LangChoice(pub String);

impl std::fmt::Display for LangChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.0.is_empty() { f.write_str("All languages") } else { f.write_str(&lang_name(&self.0)) }
    }
}

/// The dropdown's choices: all languages, then the given codes by name (English first).
pub fn lang_choices<'a>(codes: impl Iterator<Item = &'a str>) -> Vec<LangChoice> {
    let mut v: Vec<String> = codes.filter(|c| !is_multi(c)).map(str::to_owned).collect::<std::collections::HashSet<_>>().into_iter().collect();
    v.sort_by_key(|c| (c != "en", lang_name(c)));
    std::iter::once(LangChoice(String::new())).chain(v.into_iter().map(LangChoice)).collect()
}

/// Sources/Extensions that cover many languages ("all", "multi").
pub fn is_multi(code: &str) -> bool {
    matches!(code, "all" | "multi" | "localsourcelang")
}

/// Whether something in language `code` shows when `chosen` is selected ("" = everything).
pub fn lang_matches(code: &str, chosen: &str) -> bool {
    chosen.is_empty() || code == chosen || is_multi(code)
}

/// A readable language name for a Mihon language code.
pub fn lang_name(code: &str) -> String {
    let name = match code {
        "all" | "multi" => "Multiple languages",
        "localsourcelang" => "Local",
        "en" => "English",
        "es" => "Spanish",
        "es-419" => "Spanish (Latin America)",
        "pt" => "Portuguese",
        "pt-BR" => "Portuguese (Brazil)",
        "fr" => "French",
        "de" => "German",
        "it" => "Italian",
        "ja" => "Japanese",
        "ko" => "Korean",
        "zh" => "Chinese",
        "zh-Hans" => "Chinese (Simplified)",
        "zh-Hant" => "Chinese (Traditional)",
        "ru" => "Russian",
        "uk" => "Ukrainian",
        "pl" => "Polish",
        "cs" => "Czech",
        "tr" => "Turkish",
        "ar" => "Arabic",
        "fa" => "Persian",
        "he" => "Hebrew",
        "hi" => "Hindi",
        "bn" => "Bengali",
        "id" => "Indonesian",
        "ms" => "Malay",
        "vi" => "Vietnamese",
        "th" => "Thai",
        "fil" | "tl" => "Filipino",
        "nl" => "Dutch",
        "sv" => "Swedish",
        "da" => "Danish",
        "no" | "nb" => "Norwegian",
        "fi" => "Finnish",
        "hu" => "Hungarian",
        "ro" => "Romanian",
        "el" => "Greek",
        "bg" => "Bulgarian",
        "ca" => "Catalan",
        "my" => "Burmese",
        "mn" => "Mongolian",
        other => return other.to_uppercase(),
    };
    name.to_owned()
}

/// A Source / Extension icon, or its first letter while it loads.
pub fn source_icon<'a>(s: &'a Session, url: &str, name: &str, size: f32) -> Element<'a, Message> {
    let key = icon_key(url);
    let inner: Element<'a, Message> = match s.cover(key) {
        Some(CoverState::Ready(h, _)) => image(h.clone()).width(size).height(size).border_radius(size * 0.22).into(),
        _ => container(ui::text(name.chars().next().unwrap_or('?').to_uppercase().to_string()).size(size * 0.45).font(ui::look().semibold))
            .width(size)
            .height(size)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(move |_| container::Style {
                background: Some(ui::look().surface_hi.into()),
                text_color: Some(ui::look().text_dim),
                border: iced::Border { radius: (size * 0.22).into(), ..Default::default() },
                ..Default::default()
            })
            .into(),
    };
    if url.is_empty() {
        return inner;
    }
    sensor(inner).key(key).on_show(move |_| Message::WantCover(key)).anticipate(300).into()
}

impl App {
    /// Search every Source for `query` from a manga's page, with a way back to it. Browse as
    /// the person left it is kept aside and put back when the search is closed.
    pub fn search_all_from(&mut self, query: String) -> Task<Message> {
        self.search_all_for(query, None)
    }

    /// The same, to pick a manga to merge with the page's.
    pub fn search_all_for(&mut self, query: String, merging: Option<Merging>) -> Task<Message> {
        let query = query.trim().to_owned();
        let (Screen::Manga(m), Some(s)) = (&self.screen, &mut self.session) else { return Task::none() };
        if query.is_empty() {
            return Task::none();
        }
        // Nothing to search yet (or at all): stay on the page and say so, rather than show a
        // search that can't run.
        if !s.sources.iter().any(|x| x.id != 0) {
            let why = match &s.runner_state {
                RunnerState::Failed(_) => "Sources couldn't start, so there's nothing to search.",
                _ if !s.sources_loaded => "Sources are still starting. Try again in a moment.",
                _ => "No Sources installed yet, so there's nothing to search.",
            };
            self.toast(why);
            return Task::none();
        }
        let title = m.entry.title.clone();
        let kept = s.browse_view.take().map(Box::new);
        let page = Box::new(std::mem::replace(&mut self.screen, Screen::Library(Default::default())));
        let mut state = State { global_query: query.clone(), global_back: Some(GlobalBack { title, page, browse: kept, merging }), ..State::default() };
        let task = state.global.get_or_insert_with(Default::default).start(s, &query, None);
        self.screen = Screen::Browse(state);
        task
    }

    /// Close a Search all that came from a manga's page: back to that page, Browse as it was.
    fn close_search_all_from(&mut self) -> Task<Message> {
        let Screen::Browse(state) = &mut self.screen else { return Task::none() };
        let Some(back) = state.global_back.take() else { return Task::none() };
        if let Some(s) = &mut self.session {
            if let Some(kept) = back.browse {
                s.browse_view = Some(*kept);
            }
            s.reload_library();
        }
        self.screen = *back.page;
        if let (Screen::Manga(m), Some(s)) = (&mut self.screen, &self.session) {
            m.reload(&s.store);
        }
        Task::none()
    }

    pub fn update_browse(&mut self, msg: Msg) -> Task<Message> {
        // In a Search all run from a manga's page, closing it or searching for nothing goes
        // back to that page.
        if let Screen::Browse(b) = &self.screen
            && b.global_back.is_some()
            && (matches!(msg, Msg::CloseGlobal) || (matches!(msg, Msg::GlobalSearch) && b.global_query.trim().is_empty()))
        {
            return self.close_search_all_from();
        }
        if let (Msg::Settings(id), Some(s)) = (&msg, &self.session) {
            // Every language of this Source, so the settings screen can switch between them.
            let name = s.sources.iter().find(|x| x.id == *id).map(|x| x.name.to_lowercase()).unwrap_or_default();
            let ids = s.sources.iter().filter(|x| x.name.to_lowercase() == name).map(|x| x.id);
            let mut list = crate::screens::source_settings::configurable(s, ids);
            if !list.contains(id) {
                list.insert(0, *id);
            }
            return self.open_source_settings(list, *id);
        }
        // Results for a Browse left for another tab: kept for when it is opened again.
        if !matches!(self.screen, Screen::Browse(_)) {
            if let Some(state) = self.session.as_mut().and_then(|s| s.browse_view.as_mut()) {
                match msg {
                    Msg::Loaded(page, result) => state.loaded(page, result),
                    Msg::FiltersLoaded(source, result) => state.filters_loaded(source, result),
                    _ => {}
                }
            }
            return Task::none();
        }
        let (Screen::Browse(state), Some(s)) = (&mut self.screen, &mut self.session) else { return Task::none() };
        match msg {
            Msg::Settings(_) => {}
            // Still waiting to run a saved search: only its filters are asked for again.
            Msg::Reload if state.pending_saved.is_some() => {
                state.loading = true;
                return load_filters(state, s);
            }
            Msg::Reload => {
                let mut tasks = vec![fetch(state, s, 1)];
                if state.filters.as_ref().is_none_or(|f| f.active() == 0) {
                    tasks.push(load_filters(state, s));
                }
                return Task::batch(tasks);
            }
            Msg::FiltersLoaded(source, result) => {
                state.filters_loaded(source, result);
                if state.source == Some(source)
                    && let Some(id) = state.pending_saved.take()
                {
                    return match state.saved.iter().find(|x| x.id == id).cloned() {
                        Some(saved) => run_saved(state, s, saved),
                        // Deleted meanwhile: the Source's first list instead.
                        None => {
                            state.listing = Listing::Popular;
                            fetch(state, s, 1)
                        }
                    };
                }
            }
            Msg::ToggleFilters => {
                state.filters_open = !state.filters_open;
                if !state.filters_open {
                    state.close_saved_prompts();
                }
            }
            Msg::Expand(i) => {
                if !state.expanded.remove(&i) {
                    state.expanded.insert(i);
                }
            }
            Msg::SetFilter(pos, input) => {
                state.saved_changed();
                if let Some(f) = state.filters.as_mut().and_then(|l| l.get_mut(pos)) {
                    set_filter(f, input);
                }
            }
            Msg::ResetFilters => {
                state.saved_changed();
                if let Some(f) = &mut state.filters {
                    f.reset();
                }
                // Ask again too: some Sources only fill in their lists (genres…) later.
                return load_filters(state, s);
            }
            Msg::ApplyFilters => {
                state.pending_saved = None;
                state.listing = Listing::Search;
                return fetch(state, s, 1);
            }
            Msg::Sources => {
                // Back from a Source to the list, keeping any search-all results.
                let (gq, g) = (std::mem::take(&mut state.global_query), state.global.take());
                *state = State { global_query: gq, global: g, show_feed: state.show_feed, ..State::default() };
                // Back on the Feed page: a saved search deleted or changed on the Source's
                // page shows there at once.
                if state.show_feed {
                    return Task::done(Message::Feed(crate::screens::feed::Msg::Open));
                }
            }
            Msg::GlobalQuery(q) => state.global_query = q,
            Msg::GlobalSearch => {
                if state.global_query.trim().is_empty() {
                    state.global = None;
                    return Task::none();
                }
                let g = state.global.get_or_insert_with(Default::default);
                return g.start(s, &state.global_query, None);
            }
            Msg::CloseGlobal => {
                state.global = None;
                state.global_query.clear();
            }
            Msg::OpenFound(runner_id) => {
                let Some(m) = state.global.as_ref().and_then(|g| g.manga(runner_id)).cloned() else { return Task::none() };
                // Picking a manga to merge: ask, don't open it.
                if state.global_back.as_ref().is_some_and(|b| b.merging.is_some()) {
                    return self.update_merge(crate::screens::merge::Msg::Picked(m));
                }
                return self.open_found(m);
            }
            Msg::Filter(f) => state.filter = f,
            Msg::Lang(LangChoice(l)) => {
                let _ = s.store.set_setting(LANG_KEY, &l);
                s.source_lang = l;
            }
            Msg::PickSource(id) => {
                state.source = Some(id);
                state.listing = Listing::Popular;
                state.filters = None;
                state.filters_open = false;
                state.expanded.clear();
                state.filter_error = None;
                state.close_saved_prompts();
                state.saved_changed();
                state.reload_saved(s);
                return Task::batch([fetch(state, s, 1), load_filters(state, s)]);
            }
            Msg::Listing(l) => {
                state.saved_changed();
                state.listing = l;
                if l != Listing::Search {
                    return fetch(state, s, 1);
                }
                state.results.clear();
            }
            Msg::Query(q) => {
                state.saved_changed();
                state.query = q;
            }
            Msg::Search => {
                state.saved_changed();
                if !state.query.trim().is_empty() || state.filters.as_ref().is_some_and(|f| f.active() > 0) {
                    state.listing = Listing::Search;
                    return fetch(state, s, 1);
                }
            }
            Msg::More => {
                if state.has_next && !state.loading {
                    let next = state.page + 1;
                    return fetch(state, s, next);
                }
            }
            Msg::Loaded(page, result) => state.loaded(page, result),
            Msg::Open(runner_id) => {
                let Some(m) = state.results.iter().find(|m| m.id == runner_id).cloned() else { return Task::none() };
                return self.open_found(m);
            }
            Msg::SaveSearch => {
                if can_save(state) {
                    state.close_saved_prompts();
                    state.naming = Some((None, state.query.trim().to_owned()));
                    return iced::widget::operation::focus(saved_name_box());
                }
            }
            Msg::SavedName(v) => {
                if let Some((_, name)) = &mut state.naming {
                    *name = v;
                }
            }
            Msg::SubmitSavedName => {
                let (Some((target, name)), Some(source)) = (state.naming.clone(), state.source) else { return Task::none() };
                let name = name.trim().to_owned();
                if name.is_empty() {
                    return Task::none();
                }
                match target {
                    Some(id) => match s.store.rename_saved_search(id, &name) {
                        Ok(true) => {
                            let old = state.saved.iter().find(|x| x.id == id).map(|x| x.name.clone());
                            if state.active_saved.is_some() && state.active_saved == old {
                                state.active_saved = Some(name.clone());
                            }
                            state.naming = None;
                            state.reload_saved(s);
                        }
                        Ok(false) => self.toast(format!("There's already a saved search called \"{name}\"")),
                        Err(e) => self.error(format!("Couldn't rename the saved search: {e}")),
                    },
                    // The search text and filters may have been cleared since Save was pressed.
                    None if !can_save(state) => {}
                    None => match s.store.saved_search_exists(source, &name) {
                        Ok(true) => {
                            // Ask with the name as it's saved ("Korean", not "korean").
                            let stored = state.saved.iter().find(|x| x.name.eq_ignore_ascii_case(&name)).map(|x| x.name.clone());
                            state.naming = None;
                            state.confirm = Some(SavedConfirm::Replace(stored.unwrap_or(name)));
                        }
                        Ok(false) => {
                            if let Err(e) = state.save_current(s, &name) {
                                self.error(format!("Couldn't save the search: {e}"));
                            }
                        }
                        Err(e) => self.error(format!("Couldn't save the search: {e}")),
                    },
                }
            }
            Msg::CancelSaved => state.close_saved_prompts(),
            Msg::ConfirmSaved => {
                let result = match state.confirm.take() {
                    Some(SavedConfirm::Replace(name)) => {
                        state.save_current(s, &name).map_err(|e| format!("Couldn't save the search: {e}"))
                    }
                    Some(SavedConfirm::Delete(id)) => {
                        // The one on the results tab: its name and note go with it.
                        if state.saved.iter().any(|x| x.id == id && state.active_saved.as_deref() == Some(x.name.as_str())) {
                            state.saved_changed();
                        }
                        s.store
                            .delete_saved_search(id)
                            .map(|()| state.reload_saved(s))
                            .map_err(|e| format!("Couldn't delete the saved search: {e}"))
                    }
                    None => Ok(()),
                };
                if let Err(e) = result {
                    self.error(e);
                }
            }
            Msg::RunSaved(id) => {
                let Some(saved) = state.saved.iter().find(|x| x.id == id).cloned() else { return Task::none() };
                if state.filters.is_none() {
                    return Task::none();
                }
                state.pending_saved = None;
                return run_saved(state, s, saved);
            }
            Msg::SavedMenu(id) => {
                let open = state.saved_menu != Some(id);
                state.close_saved_prompts();
                state.saved_menu = open.then_some(id);
            }
            Msg::RenameSaved(id) => {
                let Some(name) = state.saved.iter().find(|x| x.id == id).map(|x| x.name.clone()) else { return Task::none() };
                state.close_saved_prompts();
                state.naming = Some((Some(id), name));
                return iced::widget::operation::focus(saved_name_box());
            }
            Msg::AskDeleteSaved(id) => {
                state.close_saved_prompts();
                state.confirm = Some(SavedConfirm::Delete(id));
            }
        }
        Task::none()
    }

    /// From a Feed's title: this Source in Browse, on its Latest (or Popular) list, or with
    /// that saved search run once the Source's filters are here.
    pub(crate) fn open_feed_listing(&mut self, source: i64, listing: Listing, saved: Option<i64>) -> Task<Message> {
        let (Screen::Browse(state), Some(s)) = (&mut self.screen, &mut self.session) else { return Task::none() };
        let (gq, g) = (std::mem::take(&mut state.global_query), state.global.take());
        *state = State { global_query: gq, global: g, show_feed: true, source: Some(source), listing, ..State::default() };
        state.reload_saved(s);
        match saved {
            None => Task::batch([fetch(state, s, 1), load_filters(state, s)]),
            Some(id) => {
                state.pending_saved = Some(id);
                state.listing = Listing::Search;
                state.loading = true;
                load_filters(state, s)
            }
        }
    }

    /// Open a manga from Browse results on its page (stored, not yet in the Library).
    pub(crate) fn open_found(&mut self, m: RunnerManga) -> Task<Message> {
        let Some(s) = &mut self.session else { return Task::none() };
        let details = MangaDetails {
            source: m.source_id,
            url: m.url.clone(),
            title: m.title.clone(),
            artist: m.artist.clone(),
            author: m.author.clone(),
            description: m.description.clone(),
            genre: m.genre.clone(),
            status: m.status,
            thumbnail_url: m.thumbnail_url.clone(),
        };
        let id = match s.store.upsert_manga(&details) {
            Ok(id) => id,
            Err(e) => {
                self.error(e.to_string());
                return Task::none();
            }
        };
        // Reuse the Browse cover for the manga page.
        s.reuse_cover(m.id, id);
        let back = std::mem::replace(&mut self.screen, Screen::Browse(State::default()));
        self.open_manga(id, Some(Box::new(back)))
    }
}

fn fetch(state: &mut State, s: &Session, page: u32) -> Task<Message> {
    let Some(source) = state.source else { return Task::none() };
    if page == 1 {
        state.results.clear();
    }
    state.page = page;
    state.loading = true;
    state.error = None;
    let runner = s.runner.clone();
    let listing = state.listing;
    let query = state.query.trim().to_owned();
    // Like Mihon, Popular and Latest are the Source's own lists; filters apply to search.
    let filters = state.filters.clone().unwrap_or_default();
    Task::perform(
        async move {
            let c = runner.client().await?;
            match listing {
                Listing::Search => c.search_filtered(source, page, &query, &filters).await,
                _ => c.browse(source, listing, page, None).await,
            }
            .map_err(|e| e.to_string())
        },
        move |r| Message::Browse(Msg::Loaded(page, r)),
    )
}

fn load_filters(state: &State, s: &Session) -> Task<Message> {
    let Some(source) = state.source else { return Task::none() };
    let runner = s.runner.clone();
    Task::perform(
        async move {
            let c = runner.client().await?;
            c.source_filters(source).await.map_err(|e| e.to_string())
        },
        move |r| Message::Browse(Msg::FiltersLoaded(source, r)),
    )
}

fn set_filter(f: &mut Filter, input: FilterInput) {
    match (f, input) {
        (Filter::CheckBox { state, .. }, FilterInput::Check(v)) => *state = v,
        (Filter::TriState { state, .. }, FilterInput::CycleTri) => *state = state.next(),
        (Filter::Text { state, .. }, FilterInput::Text(v)) => *state = v,
        (Filter::Select { state, .. }, FilterInput::Select(i)) => *state = i,
        (Filter::Sort { state, .. }, FilterInput::Sort(index)) => {
            *state = Some(match *state {
                Some(cur) if cur.index == index => SortState { index, ascending: !cur.ascending },
                _ => SortState { index, ascending: false },
            })
        }
        _ => {}
    }
}

pub fn view<'a>(state: &'a State, s: &'a Session) -> Element<'a, Message> {
    match state.source {
        None => sources(state, s),
        Some(id) => listing(state, s, id),
    }
}

fn sources<'a>(state: &'a State, s: &'a Session) -> Element<'a, Message> {
    // The runner's own "Local source" (id 0) is left out: Inkreel has its Local tab.
    if !s.sources.iter().any(|x| x.id != 0) {
        let msg = match &s.runner_state {
            RunnerState::Starting => "Starting Sources…",
            RunnerState::Failed(_) => "Sources couldn't start. Check that Java 21+ is installed.",
            _ => "No Sources installed yet. Add an Extension Repo and install Extensions first.",
        };
        return column![
            ui::empty_state("No Sources", msg),
            container(button(ui::text("Go to Extensions")).on_press(Message::Nav(Tab::Extensions)).style(ui::primary))
                .width(Length::Fill)
                .align_x(Alignment::Center)
                .padding(20),
        ]
        .into();
    }
    let f = state.filter.to_lowercase();
    let chosen = s.source_lang.as_str();
    // One row per Source name (MangaDex has dozens of languages), in the chosen language.
    let mut groups: std::collections::BTreeMap<String, Vec<&inkreel_runner::SourceInfo>> = Default::default();
    for src in s.sources.iter().filter(|x| x.id != 0 && lang_matches(&x.lang, chosen) && (s.show_nsfw || !x.is_nsfw())) {
        if f.is_empty() || src.name.to_lowercase().contains(&f) {
            groups.entry(src.name.to_lowercase()).or_default().push(src);
        }
    }
    let rows = groups.into_values().map(|mut variants| -> Element<'a, Message> {
        // The chosen language first, then multi-language, then the rest by name.
        variants.sort_by_key(|v| (v.lang != chosen, !is_multi(&v.lang), lang_name(&v.lang)));
        let main = variants[0];
        let mut chips = row![].spacing(4).align_y(Alignment::Center);
        if variants.len() > 1 {
            for v in variants.iter().take(8) {
                chips = chips.push(
                    button(ui::text(if is_multi(&v.lang) { "All".to_owned() } else { v.lang.to_uppercase() }).size(11))
                        .on_press(Message::Browse(Msg::PickSource(v.id)))
                        .padding([2, 8])
                        .style(ui::chip(false)),
                );
            }
            if variants.len() > 8 {
                chips = chips.push(ui::muted(format!("+{} more", variants.len() - 8)).size(12));
            }
        } else if chosen.is_empty() || is_multi(&main.lang) {
            chips = chips.push(ui::muted(lang_name(&main.lang)).size(12));
        }
        let mut name_row = row![ui::text(&main.name).size(16)].spacing(8).align_y(Alignment::Center);
        if variants.iter().any(|v| v.is_nsfw()) {
            name_row = name_row.push(ui::badge("18+".into()));
        }
        let open = button(
            row![
                source_icon(s, &main.icon_url, &main.name, 40.0),
                column![name_row, chips].spacing(4),
                space().width(Length::Fill),
                ui::muted("Open →"),
            ]
            .spacing(14)
            .align_y(Alignment::Center),
        )
        .on_press(Message::Browse(Msg::PickSource(main.id)))
        .padding([8, 10])
        .style(ui::ghost)
        .width(Length::Fill);
        // Settings for the first configurable language (the chosen one when it has them).
        match variants.iter().find(|v| v.is_configurable) {
            Some(v) => row![open, settings_button(v.id)].spacing(4).align_y(Alignment::Center).into(),
            None => row![open, space().width(40)].spacing(4).into(),
        }
    });
    let mut list = column(rows).spacing(2);
    if !chosen.is_empty() && !s.sources.iter().any(|x| x.id != 0 && lang_matches(&x.lang, chosen)) {
        list = list.push(ui::muted("No installed Sources in this language. Pick another language, or install one in Extensions."));
    }
    let choices = lang_choices(s.sources.iter().map(|x| x.lang.as_str()));
    let search_all = row![
        ui::text_input("Search all sources for a title…", &state.global_query)
            .id(GLOBAL_SEARCH_ID)
            .on_input(|v| Message::Browse(Msg::GlobalQuery(v)))
            .on_submit(Message::Browse(Msg::GlobalSearch))
            .size(16)
            .padding([9, 14]),
        button(ui::text("Search all")).on_press(Message::Browse(Msg::GlobalSearch)).style(ui::primary),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    let merging = state.global_back.as_ref().and_then(|b| b.merging.as_ref());
    let below: Element<'a, Message> = match &state.global {
        Some(g) => {
            let waiting = g.waiting();
            let found = g.rows.iter().filter(|r| matches!(&r.status, crate::screens::search::Status::Done(m) if !m.is_empty())).count();
            column![
                row![
                    ui::text(format!("Results for “{}”", g.query)).size(18),
                    ui::muted(if waiting > 0 { format!("{found} Sources with matches · {waiting} still searching") } else { format!("{found} of {} Sources have matches", g.rows.len()) }),
                    space().width(Length::Fill),
                    button(ui::text(match &state.global_back {
                        Some(b) => format!("← Back to {}", short_title(&b.title)),
                        None => "× Back to Sources".to_owned(),
                    }))
                    .on_press(Message::Browse(Msg::CloseGlobal))
                    .style(ui::ghost),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
                crate::screens::merge::picking(state.global_back.as_ref(), s),
                crate::screens::search::view(
                    g,
                    s,
                    |id| Message::Browse(Msg::OpenFound(id)),
                    merging.and_then(|m| m.pick.as_ref()).map(|p| p.id),
                    merging.map(|m| (&m.taken, "Already merged")),
                ),
            ]
            .spacing(10)
            .into()
        }
        None => list.into(),
    };
    // Search-all results take the page over; otherwise it's the Source list or the Feed.
    let feed = state.show_feed && state.global.is_none();
    let page = |label: &'static str, on: bool, msg: Message| {
        button(ui::text(label).size(15).font(ui::look().semibold)).on_press(msg).padding([6, 16]).style(ui::chip(on))
    };
    let mut head = row![].spacing(10).align_y(Alignment::Center);
    head = if state.global.is_some() {
        head.push(ui::section_title("Search"))
    } else {
        head.push(page("Sources", !feed, Message::Feed(crate::screens::feed::Msg::Sources)))
            .push(page("Feed", feed, Message::Feed(crate::screens::feed::Msg::Open)))
    };
    head = head.push(space().width(Length::Fill));
    head = if feed {
        head.push(crate::screens::feed::actions(s))
    } else {
        head.push(
            pick_list(choices, Some(LangChoice(s.source_lang.clone())), |l| Message::Browse(Msg::Lang(l)))
                .style(ui::select)
                .font(ui::look().font)
                .text_size(14),
        )
        .push(ui::text_input("Filter Sources", &state.filter).on_input(|v| Message::Browse(Msg::Filter(v))).width(240))
    };
    let below = if feed { crate::screens::feed::view(s) } else { below };
    column![
        container(search_all).padding(iced::Padding { top: 14.0, right: 20.0, bottom: 0.0, left: 20.0 }),
        container(head).padding([12, 20]),
        scrollable(container(below).padding([0, 20])).height(Length::Fill),
    ]
    .into()
}

/// A title short enough for a button.
fn short_title(title: &str) -> String {
    match title.char_indices().nth(40) {
        Some((i, _)) => format!("{}…", title[..i].trim_end()),
        None => title.to_owned(),
    }
}

/// The search results tab: the saved search last run, else what was searched.
pub fn results_label(state: &State) -> &str {
    state.active_saved.as_deref().unwrap_or(if state.query.trim().is_empty() { "Filtered" } else { "Search results" })
}

fn listing<'a>(state: &'a State, s: &'a Session, source: i64) -> Element<'a, Message> {
    let src = s.sources.iter().find(|x| x.id == source);
    let supports_latest = src.is_some_and(|x| x.supports_latest);
    let tab = |label: &'static str, l: Listing| {
        let b = button(ui::text(label).size(14)).on_press(Message::Browse(Msg::Listing(l))).padding([5, 12]);
        if state.listing == l { b.style(ui::primary) } else { b.style(ui::ghost) }
    };
    let mut tabs = row![tab("Popular", Listing::Popular)].spacing(4).align_y(Alignment::Center);
    if supports_latest {
        tabs = tabs.push(tab("Latest", Listing::Latest));
    }
    let active = state.filters.as_ref().map_or(0, FilterList::active);
    if state.listing == Listing::Search && (state.results.len() + usize::from(state.loading)) > 0 {
        let label = results_label(state);
        tabs = tabs.push(button(ui::text(label).size(14)).on_press(Message::Browse(Msg::ApplyFilters)).padding([5, 12]).style(ui::primary));
    }
    let mut toolbar = row![
        button(ui::text("← Sources")).on_press(Message::Browse(Msg::Sources)).style(ui::ghost),
        src.map_or_else(|| Element::from(space().width(0)), |x| source_icon(s, &x.icon_url, &x.name, 30.0)),
        ui::text(src.map(|x| x.name.as_str()).unwrap_or("Source")).size(18),
        ui::muted(src.map(|x| lang_name(&x.lang)).unwrap_or_default()),
        tabs,
        space().width(Length::Fill),
        ui::text_input("Search this Source", &state.query)
            .id(SOURCE_SEARCH_ID)
            .on_input(|v| Message::Browse(Msg::Query(v)))
            .on_submit(Message::Browse(Msg::Search))
            .width(260),
        button(ui::text("Search")).on_press(Message::Browse(Msg::Search)).style(ui::secondary),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    if state.filters.is_some() {
        let label = if active > 0 { format!("Filters · {active}") } else { "Filters".to_owned() };
        toolbar = toolbar.push(
            button(ui::text(label).size(14))
                .on_press(Message::Browse(Msg::ToggleFilters))
                .padding([6, 14])
                .style(ui::chip(state.filters_open || active > 0)),
        );
    }
    if src.is_some_and(|x| x.is_configurable) {
        toolbar = toolbar.push(settings_button(source));
    }

    let body: Element<'a, Message> = if let Some(e) = &state.error {
        ui::empty_state("Couldn't load this Source", e)
    } else if state.results.is_empty() && state.loading {
        ui::empty_state("Loading…", "")
    } else if state.results.is_empty() {
        ui::empty_state("Nothing found", if state.listing == Listing::Search { "Try another search, or change the filters." } else { "" })
    } else {
        let in_library: std::collections::HashSet<(i64, &str)> =
            s.library_all.iter().map(|m| (m.source, m.url.as_str())).collect();
        let cards = state.results.iter().map(|m| {
            let key = CoverKey::Runner(m.id);
            let owned = in_library.contains(&(m.source_id, m.url.as_str()));
            let mut c = column![
                container(cover_view(s.cover(key), &m.title)).height(Length::Fill).width(Length::Fill),
                ui::card_title(&m.title),
            ]
            .spacing(6);
            if owned {
                c = c.push(ui::muted("In Library"));
            }
            sensor(button(c).on_press(Message::Browse(Msg::Open(m.id))).padding(0).style(ui::ghost))
                .key(key).on_show(move |_| Message::WantCover(key))
                .anticipate(400)
                .into()
        });
        let more = if state.has_next {
            sensor(container(ui::muted(if state.loading { "Loading more…" } else { "" })).padding(20))
                .on_show(|_| Message::Browse(Msg::More))
                .into()
        } else {
            Element::from(space().height(20))
        };
        scrollable(
            column![grid(cards).fluid(170).spacing(14).height(grid::aspect_ratio(2, 3.6)), more]
                .padding(16)
                .align_x(Alignment::Center),
        )
        .height(Length::Fill)
        .into()
    };
    let body: Element<'a, Message> = match (&state.filters, state.filters_open) {
        (Some(list), true) => row![container(body).width(Length::Fill), filter_panel(state, list)].into(),
        _ => body,
    };
    column![container(toolbar).padding([10, 16]), body].into()
}

/// The ⚙ button that opens a Source's settings.
fn settings_button<'a>(source: i64) -> Element<'a, Message> {
    iced::widget::tooltip(
        button(ui::text("⚙").size(18)).on_press(Message::Browse(Msg::Settings(source))).padding([4, 10]).style(ui::ghost),
        container(ui::text("Source settings").size(13)).padding([4, 8]).style(ui::surface),
        iced::widget::tooltip::Position::Bottom,
    )
    .into()
}

/// The Source's filters, beside the results, with Reset and Apply at the top.
fn filter_panel<'a>(state: &'a State, list: &'a FilterList) -> Element<'a, Message> {
    let active = list.active();
    let head = row![
        ui::text("Filters").size(17).font(ui::look().semibold),
        ui::muted(if active > 0 { format!("{active} set") } else { String::new() }),
        space().width(Length::Fill),
        button(ui::text("Reset").size(13)).on_press(Message::Browse(Msg::ResetFilters)).style(ui::ghost),
        button(ui::text("Save").size(13))
            .on_press_maybe(can_save(state).then_some(Message::Browse(Msg::SaveSearch)))
            .style(ui::secondary),
        button(ui::text("Apply").size(13)).on_press(Message::Browse(Msg::ApplyFilters)).style(ui::primary),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    let mut items = column![].spacing(10);
    for (i, f) in list.filters.iter().enumerate() {
        items = items.push(filter_view(state, f, (i, None)));
    }
    if let Some(e) = &state.filter_error {
        items = items.push(ui::muted(format!("Couldn't refresh the filters: {e}")));
    }
    container(
        column![
            head,
            saved_section(state),
            ui::muted(if state.query.trim().is_empty() {
                "Apply shows what the Source has for these filters."
            } else {
                "Apply searches for your text with these filters."
            }),
            scrollable(items.padding(iced::Padding { right: 12.0, ..Default::default() })).height(Length::Fill),
        ]
        .spacing(10),
    )
    .padding(16)
    .width(360)
    .height(Length::Fill)
    .style(ui::surface)
    .into()
}

/// Saved searches under the panel's header: a chip each (click runs it, right-click offers
/// Rename / Delete), the name box when saving or renaming, a question, and what the last one
/// couldn't apply.
fn saved_section(state: &State) -> Element<'_, Message> {
    let msg = |m: Msg| Message::Browse(m);
    let name_of = |id: i64| state.saved.iter().find(|x| x.id == id).map_or("", |x| x.name.as_str());
    let mut col = column![].spacing(8);
    if let Some((target, name)) = &state.naming {
        col = col.push(
            row![
                ui::text_input(if target.is_some() { "New name" } else { "Name this search" }, name)
                    .id(saved_name_box())
                    .on_input(move |v| msg(Msg::SavedName(v)))
                    .on_submit(msg(Msg::SubmitSavedName)),
                button(ui::text("Save").size(13))
                    .on_press_maybe((target.is_some() || can_save(state)).then_some(msg(Msg::SubmitSavedName)))
                    .style(ui::primary),
                button(ui::text("Cancel").size(13)).on_press(msg(Msg::CancelSaved)).style(ui::ghost),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        );
    } else if let Some(c) = &state.confirm {
        let (question, action) = match c {
            SavedConfirm::Replace(name) => (format!("Replace \"{name}\"?"), "Replace"),
            SavedConfirm::Delete(id) => (format!("Delete \"{}\"?", name_of(*id)), "Delete"),
        };
        col = col.push(
            row![
                ui::text(question).size(13).width(Length::Fill),
                button(ui::text(action).size(13)).on_press(msg(Msg::ConfirmSaved)).style(ui::primary),
                button(ui::text("Cancel").size(13)).on_press(msg(Msg::CancelSaved)).style(ui::ghost),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        );
    }
    if !state.saved.is_empty() {
        let chips = state.saved.iter().map(|x| {
            let current = state.active_saved.as_deref() == Some(x.name.as_str()) || state.saved_menu == Some(x.id);
            mouse_area(
                button(ui::text(&x.name).size(13))
                    .on_press(msg(Msg::RunSaved(x.id)))
                    .padding([4, 10])
                    .style(ui::chip(current)),
            )
            .on_right_press(msg(Msg::SavedMenu(x.id)))
            .into()
        });
        col = col.push(
            row![ui::muted("Saved"), row(chips).spacing(6).wrap().vertical_spacing(6)]
                .spacing(10)
                .align_y(Alignment::Center),
        );
    }
    if let Some(id) = state.saved_menu {
        col = col.push(
            row![
                ui::muted(name_of(id)).width(Length::Fill),
                button(ui::text("Rename").size(13)).on_press(msg(Msg::RenameSaved(id))).style(ui::ghost),
                button(ui::text("Delete").size(13)).on_press(msg(Msg::AskDeleteSaved(id))).style(ui::ghost),
                button(ui::text("Close").size(13)).on_press(msg(Msg::CancelSaved)).style(ui::ghost),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        );
    }
    if let Some(note) = &state.saved_note {
        col = col.push(ui::muted(note));
    }
    col.into()
}

fn filter_view<'a>(state: &'a State, f: &'a Filter, pos: (usize, Option<usize>)) -> Element<'a, Message> {
    let set = move |input: FilterInput| Message::Browse(Msg::SetFilter(pos, input));
    match f {
        Filter::Header(name) if name.trim().is_empty() => space().height(0).into(),
        Filter::Header(name) => ui::text(name).size(13).color(ui::look().text_dim).font(ui::look().semibold).into(),
        Filter::Separator => iced::widget::rule::horizontal(1).into(),
        Filter::CheckBox { name, state } => {
            checkbox(*state).font(ui::look().font).label(name).on_toggle(move |v| set(FilterInput::Check(v))).text_size(14).into()
        }
        Filter::TriState { name, state } => tri_chip(name, *state, set(FilterInput::CycleTri)),
        Filter::Text { name, state } => column![
            ui::muted(name),
            ui::text_input(name, state)
                .on_input(move |v| set(FilterInput::Text(v)))
                .on_submit(Message::Browse(Msg::ApplyFilters)),
        ]
        .spacing(4)
        .into(),
        Filter::Select { name, values, state } => {
            let choices: Vec<Indexed> = values.iter().enumerate().map(|(i, v)| Indexed(i, v.clone())).collect();
            let chosen = choices.get(*state).cloned();
            row![
                ui::text(name).size(14).width(Length::Fill),
                pick_list(choices, chosen, move |c: Indexed| set(FilterInput::Select(c.0))).style(ui::select).font(ui::look().font).text_size(13),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
        }
        Filter::Sort { name, values, state } => {
            let mut c = column![ui::muted(name)].spacing(2);
            for (i, v) in values.iter().enumerate() {
                let current = state.filter(|s| s.index == i);
                let arrow = match current {
                    Some(s) if s.ascending => "↑",
                    Some(_) => "↓",
                    None => "",
                };
                c = c.push(
                    button(row![ui::text(v).size(14).width(Length::Fill), ui::text(arrow).size(14)])
                        .on_press(set(FilterInput::Sort(i)))
                        .width(Length::Fill)
                        .padding([4, 10])
                        .style(ui::chip(current.is_some())),
                );
            }
            c.into()
        }
        Filter::Group { name, filters } => {
            let i = pos.0;
            let open = state.expanded.contains(&i);
            let set_count = filters
                .iter()
                .filter(|c| match c {
                    Filter::CheckBox { state, .. } => *state,
                    Filter::TriState { state, .. } => *state != TriState::Ignore,
                    _ => false,
                })
                .count();
            let head = button(
                row![
                    ui::text(name).size(14).font(ui::look().semibold).width(Length::Fill),
                    ui::muted(if set_count > 0 { format!("{set_count} selected") } else { String::new() }),
                    ui::text(if open { "▾" } else { "▸" }).size(14),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .on_press(Message::Browse(Msg::Expand(i)))
            .width(Length::Fill)
            .padding([6, 8])
            .style(ui::ghost);
            if !open {
                return head.into();
            }
            // Check boxes and include/exclude choices as a cloud of chips; anything else listed.
            let all_chips = filters.iter().all(|c| matches!(c, Filter::CheckBox { .. } | Filter::TriState { .. }));
            let children: Element<'a, Message> = if all_chips {
                let chips = filters.iter().enumerate().map(|(j, c)| {
                    let set = move |input: FilterInput| Message::Browse(Msg::SetFilter((i, Some(j)), input));
                    match c {
                        Filter::CheckBox { name, state } => {
                            button(ui::text(if *state { format!("✓ {name}") } else { name.clone() }).size(13))
                                .on_press(set(FilterInput::Check(!state)))
                                .padding([4, 10])
                                .style(ui::chip(*state))
                                .into()
                        }
                        Filter::TriState { name, state } => tri_chip(name, *state, set(FilterInput::CycleTri)),
                        _ => space().width(0).into(),
                    }
                });
                row(chips).spacing(6).wrap().vertical_spacing(6).into()
            } else {
                column(filters.iter().enumerate().map(|(j, c)| filter_view(state, c, (i, Some(j))))).spacing(8).into()
            };
            column![head, container(children).padding(iced::Padding { left: 8.0, bottom: 6.0, ..Default::default() })]
                .spacing(6)
                .into()
        }
    }
}

/// An include/exclude chip: plain = ignored, ✓ = include, ✕ = exclude (click to cycle).
fn tri_chip<'a>(name: &'a str, state: TriState, msg: Message) -> Element<'a, Message> {
    let b = match state {
        TriState::Ignore => button(ui::text(name).size(13)).style(ui::chip(false)),
        TriState::Include => button(ui::text(format!("✓ {name}")).size(13)).style(ui::chip(true)),
        TriState::Exclude => button(ui::text(format!("✕ {name}")).size(13)).style(ui::chip_excluded),
    };
    b.on_press(msg).padding([4, 10]).into()
}


#[cfg(test)]
mod tests {
    use super::*;

    /// A Source opened from a Feed's title, waiting for its filters to run saved search 5.
    fn waiting() -> State {
        State { source: Some(1), listing: Listing::Search, loading: true, pending_saved: Some(5), show_feed: true, ..State::default() }
    }

    use crate::app::{App, Tab};

    /// A manga's page open over `under`, in an App whose one Source has started.
    fn on_a_manga_over(under: Screen) -> (tempfile::TempDir, App) {
        let (dir, mut app) = App::for_test();
        let id = app.test_manga("A");
        app.test_sources();
        let _ = app.open_manga(id, Some(Box::new(under)));
        (dir, app)
    }

    #[test]
    fn a_tab_switch_from_a_mangas_search_all_keeps_the_library_under_it() {
        let (_dir, mut app) = on_a_manga_over(Screen::Library(crate::screens::library::State { search: "one".into(), ..Default::default() }));
        let _ = app.search_all_from("An Author".into());
        assert!(matches!(&app.screen, Screen::Browse(b) if b.global_back.is_some()));
        let _ = app.navigate(Tab::Stats);
        let s = app.session.as_ref().unwrap();
        assert_eq!(s.library_view.as_ref().map(|l| l.search.as_str()), Some("one"));
        assert!(s.browse_view.as_ref().is_none_or(|b| b.global_back.is_none() && b.global.is_none()), "the search goes with its page");
    }

    #[test]
    fn a_tab_switch_from_a_mangas_search_all_keeps_the_browse_under_it() {
        let under = State { source: Some(1), query: "naruto".into(), ..State::default() };
        let (_dir, mut app) = on_a_manga_over(Screen::Browse(under));
        let _ = app.search_all_from("An Author".into());
        // A second one, from a manga found by the first, loses nothing either.
        let id = app.test_manga("B");
        let here = std::mem::replace(&mut app.screen, Screen::Library(Default::default()));
        let _ = app.open_manga(id, Some(Box::new(here)));
        let _ = app.search_all_from("Someone".into());
        let _ = app.navigate(Tab::Stats);
        let kept = app.session.as_ref().unwrap().browse_view.as_ref().expect("Browse is kept");
        assert_eq!((kept.source, kept.query.as_str()), (Some(1), "naruto"));
    }

    #[test]
    fn a_name_clicked_before_sources_started_stays_on_the_page() {
        let (_dir, mut app) = App::for_test();
        let id = app.test_manga("A");
        let _ = app.open_manga(id, None);
        let _ = app.search_all_from("An Author".into());
        assert!(matches!(app.screen, Screen::Manga(_)), "no search that can't run, and no page without a way back");
        assert!(app.toast.is_some());
    }

    #[test]
    fn emptying_a_mangas_search_all_goes_back_to_the_manga() {
        let (_dir, mut app) = on_a_manga_over(Screen::Library(Default::default()));
        let _ = app.search_all_from("An Author".into());
        let _ = app.update_browse(Msg::GlobalQuery(String::new()));
        let _ = app.update_browse(Msg::GlobalSearch);
        assert!(matches!(app.screen, Screen::Manga(_)));
    }

    #[test]
    fn picking_something_else_drops_the_saved_search_waiting_to_run() {
        let mut st = waiting();
        st.saved_changed();
        assert_eq!(st.pending_saved, None);
    }

    #[test]
    fn filters_that_fail_to_load_fail_the_waiting_saved_search() {
        let mut st = waiting();
        st.filters_loaded(1, Err("no connection".into()));
        assert_eq!(st.pending_saved, None, "not run without its filters");
        assert!(!st.loading);
        assert_eq!(st.error.as_deref(), Some("no connection"));
        // Another Source's late answer changes nothing.
        let mut st = waiting();
        st.filters_loaded(2, Err("x".into()));
        assert_eq!((st.pending_saved, st.loading, st.error), (Some(5), true, None));
    }
}
