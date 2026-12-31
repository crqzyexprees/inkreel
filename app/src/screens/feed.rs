//! Browse's Feed page: a row of covers per Feed (a Source's Latest list or one saved search).
//!
//! The rows live on the `Session`, not in Browse's state, so results keep arriving while a
//! manga page or another tab is open, and nothing is asked for twice. Nothing loads until the
//! Feed page is opened.

use std::sync::Arc;

use iced::{
    Alignment, Element, Length, Task,
    widget::{button, column, container, row, scrollable, sensor, space},
};
use inkreel_core::{
    feed::{Feed, MAX_FEEDS},
    saved_search::SavedSearch,
};
use inkreel_runner::{Listing, RunnerManga};

use crate::{
    app::{App, CoverKey, Message, Screen, Session},
    screens::{
        browse::{self, lang_matches, lang_name, source_icon},
        library::cover_view,
    },
    ui,
};

/// How many Feeds are asked for at the same time.
const AT_ONCE: usize = 5;
const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(40);

pub enum Status {
    /// Not asked for yet.
    Idle,
    Loading,
    /// The first page, and what a saved search couldn't apply.
    Done(Vec<RunnerManga>, Option<String>),
    Failed(String),
    NoExtension,
}

pub struct Row {
    pub feed: Feed,
    pub status: Status,
    /// Matches a result to the request that asked for it (0: none asked).
    pub ticket: u64,
}

/// The "Add Feed" panel: first a Source, then what of it.
#[derive(Default)]
pub struct Adding {
    pub source: Option<i64>,
    pub saved: Vec<SavedSearch>,
}

/// Tickets are never reused, also not by another Profile's Feed page: a Profile left while
/// its rows load still gets answers, and feed ids start at 1 in every Profile.
static TICKET: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub struct State {
    pub rows: Vec<Row>,
    gate: Arc<tokio::sync::Semaphore>,
    pub adding: Option<Adding>,
    /// The Feed whose "Remove this Feed?" is showing.
    pub confirm_remove: Option<i64>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            gate: Arc::new(tokio::sync::Semaphore::new(AT_ONCE)),
            adding: None,
            confirm_remove: None,
        }
    }
}

type Loaded = Result<(Vec<RunnerManga>, Option<String>), String>;

#[derive(Clone, Debug)]
pub enum Msg {
    /// Show the Feed page (and load what hasn't been).
    Open,
    /// Back to the Source list.
    Sources,
    Refresh,
    Loaded(u64, i64, Loaded),
    Retry(i64),
    Add,
    AddSource(i64),
    /// Latest (`None`) or a saved search of the picked Source.
    AddPick(Option<i64>),
    AddBack,
    CancelAdd,
    Up(i64),
    Down(i64),
    AskRemove(i64),
    Remove(i64),
    CancelRemove,
    /// A row's title: that Source in Browse, on that listing.
    OpenListing(i64),
    /// A cover (the runner's manga id).
    OpenManga(i64),
}

/// What a Feed with no saved search shows.
pub fn listing_for(supports_latest: bool) -> Listing {
    if supports_latest { Listing::Latest } else { Listing::Popular }
}

/// The first of each URL, in order (Sources repeat entries on Latest).
pub fn dedup(list: Vec<RunnerManga>) -> Vec<RunnerManga> {
    let mut seen = std::collections::HashSet::new();
    list.into_iter().filter(|m| seen.insert(m.url.clone())).collect()
}

/// The Feeds to show, in order: with 18+ hidden (Browse's switch), not those of 18+ Sources.
pub fn visible(rows: &[Row], adult_sources: &std::collections::HashSet<i64>, show_nsfw: bool) -> Vec<i64> {
    rows.iter().filter(|r| show_nsfw || !adult_sources.contains(&r.feed.source)).map(|r| r.feed.id).collect()
}

/// The Feed shown above (or below) `id`.
pub fn neighbour(visible: &[i64], id: i64, up: bool) -> Option<i64> {
    let i = visible.iter().position(|x| *x == id)?;
    let j = if up { i.checked_sub(1)? } else { i + 1 };
    visible.get(j).copied()
}

/// `order` with `a` and `b` in each other's place.
pub fn swapped(mut order: Vec<i64>, a: i64, b: i64) -> Vec<i64> {
    if let (Some(i), Some(j)) = (order.iter().position(|x| *x == a), order.iter().position(|x| *x == b)) {
        order.swap(i, j);
    }
    order
}

/// The ids of the Feeds on the page now.
fn shown(s: &Session) -> Vec<i64> {
    let adult = s.sources.iter().filter(|x| x.is_nsfw()).map(|x| x.id).collect();
    visible(&s.feed.rows, &adult, s.show_nsfw)
}

impl State {
    /// Line the rows up with the Profile's Feeds. A row keeps what it loaded unless its
    /// saved search changed.
    pub fn sync_rows(&mut self, feeds: Vec<Feed>) {
        let mut old: Vec<Row> = std::mem::take(&mut self.rows);
        self.rows = feeds
            .into_iter()
            .map(|feed| match old.iter().position(|r| r.feed.id == feed.id) {
                Some(i) => {
                    let mut row = old.swap_remove(i);
                    let same = match (&row.feed.saved, &feed.saved) {
                        (None, None) => true,
                        (Some(a), Some(b)) => a.id == b.id && a.query == b.query && a.filters_json == b.filters_json,
                        _ => false,
                    };
                    if !same {
                        row.status = Status::Idle;
                        row.ticket = 0;
                    }
                    row.feed = feed;
                    row
                }
                None => Row { feed, status: Status::Idle, ticket: 0 },
            })
            .collect();
        if self.confirm_remove.is_some_and(|id| !self.rows.iter().any(|r| r.feed.id == id)) {
            self.confirm_remove = None;
        }
    }

    pub fn can_add(&self) -> bool {
        self.rows.len() < MAX_FEEDS
    }

    /// A result arrives: only for the row and the request it was for.
    pub fn loaded(&mut self, ticket: u64, feed: i64, result: Loaded) {
        let Some(row) = self.rows.iter_mut().find(|r| r.feed.id == feed && r.ticket == ticket && ticket != 0) else { return };
        row.status = match result {
            Ok((list, note)) => Status::Done(dedup(list), note),
            Err(e) => Status::Failed(e),
        };
    }

    pub fn manga(&self, runner_id: i64) -> Option<&RunnerManga> {
        self.rows.iter().find_map(|r| match &r.status {
            Status::Done(list, _) => list.iter().find(|m| m.id == runner_id),
            _ => None,
        })
    }

    pub fn waiting(&self) -> usize {
        // Idle rows aren't waited for: a hidden 18+ Source's Feed stays that way.
        self.rows.iter().filter(|r| matches!(r.status, Status::Loading)).count()
    }

    /// Every row asked for again.
    fn forget_results(&mut self) {
        for r in &mut self.rows {
            r.status = Status::Idle;
            r.ticket = 0;
        }
    }

    fn take_ticket(&mut self) -> u64 {
        TICKET.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    }
}

/// Re-read the Feeds and ask for every row not asked for yet (or whose Extension was missing).
fn load(s: &mut Session) -> Task<Message> {
    let feeds = s.store.feeds().unwrap_or_default();
    s.feed.sync_rows(feeds);
    // Until the runner has listed its Sources, a missing one can't be told from a late one.
    if !s.sources_loaded {
        return Task::none();
    }
    let seen = shown(s);
    let mut tasks = Vec::new();
    for i in 0..s.feed.rows.len() {
        // A Feed of a hidden 18+ Source isn't asked for.
        if !matches!(s.feed.rows[i].status, Status::Idle | Status::NoExtension) || !seen.contains(&s.feed.rows[i].feed.id) {
            continue;
        }
        let feed = s.feed.rows[i].feed.clone();
        let Some(src) = s.sources.iter().find(|x| x.id == feed.source) else {
            s.feed.rows[i].status = Status::NoExtension;
            continue;
        };
        let listing = listing_for(src.supports_latest);
        let ticket = s.feed.take_ticket();
        s.feed.rows[i].status = Status::Loading;
        s.feed.rows[i].ticket = ticket;
        let (runner, gate, id, source) = (s.runner.clone(), s.feed.gate.clone(), feed.id, feed.source);
        tasks.push(Task::perform(
            async move {
                let _permit = gate.acquire().await.map_err(|e| e.to_string())?;
                let c = runner.client().await?;
                let ask = async {
                    match &feed.saved {
                        None => Ok((c.browse(source, listing, 1, None).await.map_err(|e| e.to_string())?.mangas, None)),
                        Some(saved) => {
                            let mut filters = c.source_filters(source).await.map_err(|e| e.to_string())?;
                            let note = browse::saved_note(filters.apply_saved_json(&saved.filters_json).map_err(|_| ()));
                            let page = c.search_filtered(source, 1, saved.query.trim(), &filters).await.map_err(|e| e.to_string())?;
                            Ok((page.mangas, note))
                        }
                    }
                };
                tokio::time::timeout(TIMEOUT, ask).await.map_err(|_| "took too long".to_owned())?
            },
            move |r| Message::Feed(Msg::Loaded(ticket, id, r)),
        ));
    }
    Task::batch(tasks)
}

impl App {
    pub fn update_feed(&mut self, msg: Msg) -> Task<Message> {
        let Some(s) = &mut self.session else { return Task::none() };
        match msg {
            Msg::Loaded(ticket, feed, result) => s.feed.loaded(ticket, feed, result),
            Msg::Open => {
                if let Screen::Browse(b) = &mut self.screen {
                    b.show_feed = true;
                    return load(s);
                }
            }
            Msg::Sources => {
                s.feed.adding = None;
                s.feed.confirm_remove = None;
                if let Screen::Browse(b) = &mut self.screen {
                    b.show_feed = false;
                }
            }
            Msg::Refresh => {
                s.feed.forget_results();
                return load(s);
            }
            Msg::Retry(id) => {
                if let Some(r) = s.feed.rows.iter_mut().find(|r| r.feed.id == id) {
                    r.status = Status::Idle;
                    r.ticket = 0;
                }
                return load(s);
            }
            Msg::Add => {
                if s.feed.can_add() {
                    s.feed.confirm_remove = None;
                    s.feed.adding = Some(Adding::default());
                }
            }
            Msg::AddSource(source) => {
                let saved = s.store.saved_searches(source).unwrap_or_default();
                s.feed.adding = Some(Adding { source: Some(source), saved });
            }
            Msg::AddBack => s.feed.adding = Some(Adding::default()),
            Msg::CancelAdd => s.feed.adding = None,
            Msg::AddPick(saved) => {
                let Some(source) = s.feed.adding.as_ref().and_then(|a| a.source) else { return Task::none() };
                if !s.feed.can_add() {
                    return Task::none();
                }
                s.feed.adding = None;
                if let Err(e) = s.store.add_feed(source, saved, true) {
                    self.error(format!("Couldn't add the Feed: {e}"));
                    return Task::none();
                }
                return load(s);
            }
            Msg::Up(id) | Msg::Down(id) => {
                // Past the Feed shown next to it, stepping over hidden ones.
                let Some(other) = neighbour(&shown(s), id, matches!(msg, Msg::Up(_))) else { return Task::none() };
                let moved = s.store.all_feeds().and_then(|all| s.store.set_feed_order(&swapped(all.into_iter().map(|f| f.id).collect(), id, other)));
                if let Err(e) = moved {
                    self.error(format!("Couldn't move the Feed: {e}"));
                    return Task::none();
                }
                return load(s);
            }
            Msg::AskRemove(id) => s.feed.confirm_remove = Some(id),
            Msg::CancelRemove => s.feed.confirm_remove = None,
            Msg::Remove(id) => {
                s.feed.confirm_remove = None;
                if let Err(e) = s.store.remove_feed(id) {
                    self.error(format!("Couldn't remove the Feed: {e}"));
                    return Task::none();
                }
                return load(s);
            }
            Msg::OpenListing(id) => {
                let Some(feed) = s.feed.rows.iter().find(|r| r.feed.id == id).map(|r| r.feed.clone()) else { return Task::none() };
                let Some(src) = s.sources.iter().find(|x| x.id == feed.source) else { return Task::none() };
                let listing = listing_for(src.supports_latest);
                return self.open_feed_listing(feed.source, listing, feed.saved.map(|x| x.id));
            }
            Msg::OpenManga(runner_id) => {
                let Some(m) = s.feed.manga(runner_id).cloned() else { return Task::none() };
                return self.open_found(m);
            }
        }
        Task::none()
    }
}

/// The Feed page's buttons, for the right of Browse's "Sources | Feed" row.
pub fn actions<'a>(s: &'a Session) -> Element<'a, Message> {
    let full = !s.feed.can_add();
    let mut r = row![].spacing(8).align_y(Alignment::Center);
    if full {
        r = r.push(ui::muted(format!("{MAX_FEEDS} Feeds is the most")));
    }
    r.push(
        button(ui::text("+ Add Feed").size(14))
            .on_press_maybe((!full && s.feed.adding.is_none()).then_some(Message::Feed(Msg::Add)))
            .padding([6, 14])
            .style(ui::primary),
    )
    .push(
        button(ui::text("Refresh").size(14))
            .on_press_maybe((!s.feed.rows.is_empty()).then_some(Message::Feed(Msg::Refresh)))
            .padding([6, 14])
            .style(ui::secondary),
    )
    .into()
}

pub fn view<'a>(s: &'a Session) -> Element<'a, Message> {
    if let Some(adding) = &s.feed.adding {
        return add_panel(adding, s);
    }
    if s.feed.rows.is_empty() {
        return ui::empty_state("No Feeds yet", "Add a Source's Latest list or one of your saved searches.");
    }
    let seen = shown(s);
    if seen.is_empty() {
        return ui::empty_state("No Feeds to show", "Your Feeds are of 18+ Sources, which are hidden.");
    }
    let in_library: std::collections::HashSet<(i64, &str)> =
        s.library_all.iter().filter(|m| m.favorite).map(|m| (m.source, m.url.as_str())).collect();
    let last = seen.len() - 1;
    let rows = s.feed.rows.iter().filter(|r| seen.contains(&r.feed.id)).enumerate().map(|(i, r)| -> Element<'a, Message> {
        let id = r.feed.id;
        let src = s.sources.iter().find(|x| x.id == r.feed.source);
        let name = src.map_or_else(|| s.source_name(r.feed.source), |x| x.name.clone());
        let what = match &r.feed.saved {
            Some(saved) => saved.name.as_str(),
            None if src.is_some_and(|x| !x.supports_latest) => "Popular",
            None => "Latest",
        };
        let status: Element<'a, Message> = match &r.status {
            Status::Idle if !s.sources_loaded => ui::muted("Starting Sources…").into(),
            Status::Idle | Status::Loading => ui::muted("Loading…").into(),
            Status::Done(m, note) => {
                let found = if m.is_empty() { "Nothing found".to_owned() } else { format!("{} found", m.len()) };
                ui::muted(match note {
                    Some(n) => format!("{found} · {n}"),
                    None => found,
                })
                .into()
            }
            Status::Failed(e) => row![
                ui::muted(format!("Couldn't load: {}", first_line(e))),
                button(ui::text("Retry").size(13)).on_press(Message::Feed(Msg::Retry(id))).padding([3, 10]).style(ui::secondary),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into(),
            Status::NoExtension => ui::muted("Its Extension isn't installed").into(),
        };
        let title = button(ui::text(format!("{name} · {what}")).size(16).font(ui::look().semibold))
            .on_press_maybe(src.map(|_| Message::Feed(Msg::OpenListing(id))))
            .padding([2, 4])
            .style(ui::ghost);
        let small = |label: &'static str, msg: Option<Msg>| {
            button(ui::text(label).size(14)).on_press_maybe(msg.map(Message::Feed)).padding([3, 9]).style(ui::ghost)
        };
        let controls: Element<'a, Message> = if s.feed.confirm_remove == Some(id) {
            row![
                ui::text("Remove this Feed?").size(13),
                button(ui::text("Remove").size(13)).on_press(Message::Feed(Msg::Remove(id))).padding([3, 10]).style(ui::primary),
                button(ui::text("Cancel").size(13)).on_press(Message::Feed(Msg::CancelRemove)).padding([3, 10]).style(ui::ghost),
            ]
            .spacing(6)
            .align_y(Alignment::Center)
            .into()
        } else {
            row![
                small("↑", (i > 0).then_some(Msg::Up(id))),
                small("↓", (i < last).then_some(Msg::Down(id))),
                small("✕", Some(Msg::AskRemove(id))),
            ]
            .spacing(2)
            .align_y(Alignment::Center)
            .into()
        };
        let header = row![
            src.map_or_else(|| Element::from(space().width(28)), |x| source_icon(s, &x.icon_url, &x.name, 28.0)),
            title,
            ui::muted(src.map(|x| lang_name(&x.lang)).unwrap_or_default()),
            status,
            space().width(Length::Fill),
            controls,
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        let Status::Done(list, _) = &r.status else { return column![header].padding([6, 0]).into() };
        if list.is_empty() {
            return column![header].padding([6, 0]).into();
        }
        let cards = list.iter().map(|m| -> Element<'a, Message> {
            let key = CoverKey::Runner(m.id);
            let mut c = column![
                container(cover_view(s.cover(key), &m.title)).width(130).height(190),
                container(ui::card_title(&m.title)).width(130),
            ]
            .spacing(6);
            if in_library.contains(&(m.source_id, m.url.as_str())) {
                c = c.push(ui::muted("In Library").size(12));
            }
            sensor(button(c).on_press(Message::Feed(Msg::OpenManga(m.id))).padding(6).style(ui::ghost))
                // Rows move, so a card can take over the widget state of one already shown there:
                // keyed, the sensor fires again for the new cover.
                .key(key)
                .on_show(move |_| Message::WantCover(key))
                .anticipate(300)
                .into()
        });
        column![
            header,
            scrollable(row(cards).spacing(6).padding(iced::Padding { bottom: 12.0, ..Default::default() }))
                .direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::new().width(6).scroller_width(6)))
                .width(Length::Fill),
        ]
        .spacing(8)
        .padding([6, 0])
        .into()
    });
    column(rows).spacing(10).into()
}

/// Pick a Source, then its Latest list or one of its saved searches.
fn add_panel<'a>(adding: &'a Adding, s: &'a Session) -> Element<'a, Message> {
    let cancel = button(ui::text("Cancel").size(14)).on_press(Message::Feed(Msg::CancelAdd)).padding([6, 14]).style(ui::ghost);
    let has = |source: i64, saved: Option<i64>| {
        s.feed.rows.iter().any(|r| r.feed.source == source && r.feed.saved.as_ref().map(|x| x.id) == saved)
    };
    let body: Element<'a, Message> = match adding.source.and_then(|id| s.sources.iter().find(|x| x.id == id)) {
        None => {
            let mut sources: Vec<_> = s
                .sources
                .iter()
                .filter(|x| x.id != 0 && lang_matches(&x.lang, &s.source_lang) && (s.show_nsfw || !x.is_nsfw()))
                .collect();
            sources.sort_by_key(|x| (x.name.to_lowercase(), lang_name(&x.lang)));
            let chips = sources.into_iter().map(|x| -> Element<'a, Message> {
                button(
                    row![source_icon(s, &x.icon_url, &x.name, 22.0), ui::text(&x.name).size(14), ui::muted(lang_name(&x.lang)).size(12)]
                        .spacing(8)
                        .align_y(Alignment::Center),
                )
                .on_press(Message::Feed(Msg::AddSource(x.id)))
                .padding([6, 12])
                .style(ui::chip(false))
                .into()
            });
            column![
                row![ui::text("Add a Feed: pick a Source").size(17).font(ui::look().semibold), space().width(Length::Fill), cancel]
                    .align_y(Alignment::Center),
                row(chips).spacing(8).wrap().vertical_spacing(8),
            ]
            .spacing(14)
            .into()
        }
        Some(src) => {
            let choice = |label: String, saved: Option<i64>| -> Element<'a, Message> {
                let added = has(src.id, saved);
                button(ui::text(if added { format!("{label} (added)") } else { label }).size(14))
                    .on_press_maybe((!added).then_some(Message::Feed(Msg::AddPick(saved))))
                    .padding([6, 14])
                    .style(ui::chip(false))
                    .into()
            };
            let mut choices = vec![choice(if src.supports_latest { "Latest" } else { "Popular" }.to_owned(), None)];
            choices.extend(adding.saved.iter().map(|x| choice(x.name.clone(), Some(x.id))));
            let mut col = column![
                row![
                    button(ui::text("← Sources").size(14)).on_press(Message::Feed(Msg::AddBack)).style(ui::ghost),
                    source_icon(s, &src.icon_url, &src.name, 26.0),
                    ui::text(format!("Add a Feed from {}", src.name)).size(17).font(ui::look().semibold),
                    ui::muted(lang_name(&src.lang)),
                    space().width(Length::Fill),
                    cancel,
                ]
                .spacing(10)
                .align_y(Alignment::Center),
                row(choices).spacing(8).wrap().vertical_spacing(8),
            ]
            .spacing(14);
            if adding.saved.is_empty() {
                col = col.push(ui::muted("No saved searches on this Source yet. Save one in its Filters panel and it can be a Feed too."));
            }
            col.into()
        }
    };
    container(body).padding(16).width(Length::Fill).style(ui::surface).into()
}

fn first_line(e: &str) -> &str {
    let line = e.lines().next().unwrap_or(e);
    match line.char_indices().nth(90) {
        Some((i, _)) => &line[..i],
        None => line,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manga(id: i64, url: &str) -> RunnerManga {
        serde_json::from_value(serde_json::json!({ "id": id, "sourceId": "1", "url": url, "title": url })).unwrap()
    }

    fn feed(id: i64, saved: Option<(i64, &str)>) -> Feed {
        Feed {
            id,
            source: 1,
            saved: saved.map(|(sid, q)| SavedSearch { id: sid, source: 1, name: "S".into(), query: q.into(), filters_json: "[]".into() }),
            global: true,
        }
    }

    /// Rows for these feeds, each marked as asked for with its id as the ticket.
    fn asked(feeds: Vec<Feed>) -> State {
        let mut st = State::default();
        st.sync_rows(feeds);
        for r in &mut st.rows {
            r.status = Status::Loading;
            r.ticket = r.feed.id as u64;
        }
        st
    }

    fn titles(st: &State, feed: i64) -> Option<Vec<String>> {
        match &st.rows.iter().find(|r| r.feed.id == feed)?.status {
            Status::Done(list, _) => Some(list.iter().map(|m| m.url.clone()).collect()),
            _ => None,
        }
    }

    #[test]
    fn dedup_keeps_the_first_of_each_url() {
        let out = dedup(vec![manga(1, "/a"), manga(2, "/b"), manga(3, "/a")]);
        assert_eq!(out.iter().map(|m| m.id).collect::<Vec<_>>(), [1, 2]);
    }

    #[test]
    fn listing_is_popular_without_latest() {
        assert_eq!(listing_for(true), Listing::Latest);
        assert_eq!(listing_for(false), Listing::Popular);
    }

    #[test]
    fn a_late_result_for_an_older_refresh_is_dropped() {
        let mut st = asked(vec![feed(1, None)]);
        st.forget_results();
        st.rows[0].status = Status::Loading;
        st.rows[0].ticket = 9;
        st.loaded(1, 1, Ok((vec![manga(1, "/old")], None)));
        assert!(titles(&st, 1).is_none(), "the first request's answer");
        st.loaded(9, 1, Ok((vec![manga(2, "/new"), manga(3, "/new")], None)));
        assert_eq!(titles(&st, 1).unwrap(), ["/new"]);
        // A row nothing was asked for takes nothing.
        let mut idle = State::default();
        idle.sync_rows(vec![feed(1, None)]);
        idle.loaded(0, 1, Ok((vec![manga(1, "/x")], None)));
        assert!(titles(&idle, 1).is_none());
    }

    #[test]
    fn a_result_lands_on_its_own_feed_after_a_reorder() {
        let mut st = asked(vec![feed(1, None), feed(2, None), feed(3, None)]);
        st.loaded(1, 1, Ok((vec![manga(1, "/one")], None)));
        // Moved, and one removed, while 2 and 3 load.
        st.sync_rows(vec![feed(3, None), feed(1, None)]);
        st.loaded(2, 2, Ok((vec![manga(2, "/two")], None)));
        st.loaded(3, 3, Ok((vec![manga(3, "/three")], None)));
        assert_eq!(st.rows.iter().map(|r| r.feed.id).collect::<Vec<_>>(), [3, 1]);
        assert_eq!(titles(&st, 3).unwrap(), ["/three"]);
        assert_eq!(titles(&st, 1).unwrap(), ["/one"], "kept across the reorder");
        assert!(st.manga(2).is_none());
    }

    #[test]
    fn a_changed_saved_search_is_asked_again_and_its_late_result_dropped() {
        let mut st = asked(vec![feed(1, Some((5, "old")))]);
        st.sync_rows(vec![feed(1, Some((5, "new")))]);
        assert!(matches!(st.rows[0].status, Status::Idle));
        st.loaded(1, 1, Ok((vec![manga(1, "/old")], None)));
        assert!(titles(&st, 1).is_none());
    }

    /// Feed ids start at 1 in every Profile, so the ticket alone has to tell a result for a
    /// Profile left behind from this one's.
    #[test]
    fn another_profiles_late_result_is_not_taken() {
        let (mut a, mut b) = (State::default(), State::default());
        a.sync_rows(vec![feed(1, None)]);
        b.sync_rows(vec![feed(1, None)]);
        let (ta, tb) = (a.take_ticket(), b.take_ticket());
        assert_ne!(ta, tb);
        b.rows[0].status = Status::Loading;
        b.rows[0].ticket = tb;
        b.loaded(ta, 1, Ok((vec![manga(1, "/from-a")], None)));
        assert!(titles(&b, 1).is_none());
    }

    #[test]
    fn feeds_of_hidden_18_plus_sources_are_left_out_and_stepped_over() {
        let mut st = State::default();
        st.sync_rows(vec![feed(1, None), Feed { source: 18, ..feed(2, None) }, feed(3, None)]);
        let adult: std::collections::HashSet<i64> = [18].into();
        assert_eq!(visible(&st.rows, &adult, true), [1, 2, 3]);
        let seen = visible(&st.rows, &adult, false);
        assert_eq!(seen, [1, 3]);
        // ↑ on the third swaps it with the first: the hidden one between isn't a step.
        assert_eq!(neighbour(&seen, 3, true), Some(1));
        assert_eq!(neighbour(&seen, 1, false), Some(3));
        assert_eq!(neighbour(&seen, 1, true), None);
        assert_eq!(neighbour(&seen, 3, false), None);
        assert_eq!(neighbour(&seen, 2, true), None);
        assert_eq!(swapped(vec![1, 2, 3], 3, 1), [3, 2, 1]);
    }

    #[test]
    fn add_is_off_at_twenty() {
        let mut st = State::default();
        st.sync_rows((1..MAX_FEEDS as i64).map(|i| feed(i, None)).collect());
        assert!(st.can_add());
        st.sync_rows((1..=MAX_FEEDS as i64).map(|i| feed(i, None)).collect());
        assert!(!st.can_add());
    }
}
