//! Similar titles on a manga's page: what else its own Source has under the words of its
//! title (Komikku's "related by search"), and what AniList's readers also liked.
//!
//! Nothing here is stored. Nothing is asked for until the section is opened (or the person
//! chose automatic loading), and nothing goes to AniList when its switch is off.

use iced::{
    Alignment, Element, Length, Task,
    widget::{button, column, container, row, scrollable, sensor, space},
};
use inkreel_core::{LibraryEntry, ProfileStore};
use inkreel_runner::{Listing, RunnerManga};
use serde::Deserialize;

use crate::{
    app::{App, CoverKey, Message, Screen, Session, icon_key},
    screens::library::cover_view,
    ui,
};

/// Searches by keyword on top of the whole-title one. Komikku searches every keyword; this
/// spares the Source.
pub const MAX_KEYWORDS: usize = 4;
pub const MAX_RESULTS: usize = 30;

/// Words that say nothing about a title.
const FILLER: [&str; 14] = ["the", "of", "and", "to", "in", "a", "an", "no", "wa", "ni", "ga", "wo", "de", "na"];

/// Punctuation that separates words (Komikku's `stripKeywordForRelatedMangas`).
const PUNCTUATION: &str = "!~#$%^&*+_|/\\,?:;'\"<>(){}[]。、！？「」『』（）・：；～“”‘’—―«»《》〘〙【】｜";

/// The words of a title worth searching for: lowercased, without punctuation, numbers, single
/// characters and filler words; the longest first (then in the title's order), at most four.
pub fn keywords(title: &str) -> Vec<String> {
    let spaced: String = title.chars().map(|c| if PUNCTUATION.contains(c) { ' ' } else { c }).collect();
    let mut words: Vec<String> = Vec::new();
    for w in spaced.split_whitespace() {
        // A dash or a full stop separates words only at a word's edge ("-Starting", "Dr."):
        // inside one ("Re-Start") it stays.
        let w = w.trim_matches(|c| c == '-' || c == '.').to_lowercase();
        let number = w.chars().all(|c| c.is_ascii_digit());
        if w.chars().count() > 1 && !number && !FILLER.contains(&w.as_str()) && !words.contains(&w) {
            words.push(w);
        }
    }
    // Stable: equally long words stay in the title's order.
    words.sort_by_key(|w| std::cmp::Reverse(w.chars().count()));
    words.truncate(MAX_KEYWORDS);
    words
}

/// The searches to run on the manga's Source: its whole title, then each keyword that isn't
/// the whole title again.
pub fn queries(title: &str) -> Vec<String> {
    let title = title.trim();
    if title.is_empty() {
        return Vec::new();
    }
    let mut out = vec![title.to_owned()];
    out.extend(keywords(title).into_iter().filter(|k| *k != title.to_lowercase()));
    out
}

/// One list from every search's results (`found[i]` answers `queries[i]`): without the manga
/// itself and repeats; what the most searches found first, then what the whole title found,
/// then in the order seen. At most [`MAX_RESULTS`].
pub fn rank(found: Vec<Vec<RunnerManga>>, own_url: &str) -> Vec<RunnerManga> {
    struct Hit {
        manga: RunnerManga,
        searches: usize,
        whole_title: bool,
    }
    let mut hits: Vec<Hit> = Vec::new();
    for (i, list) in found.into_iter().enumerate() {
        let mut in_this_search = std::collections::HashSet::new();
        for m in list {
            if m.url == own_url || !in_this_search.insert(m.url.clone()) {
                continue;
            }
            match hits.iter_mut().find(|h| h.manga.url == m.url) {
                Some(h) => h.searches += 1,
                None => hits.push(Hit { manga: m, searches: 1, whole_title: i == 0 }),
            }
        }
    }
    hits.sort_by_key(|h| (std::cmp::Reverse(h.searches), !h.whole_title));
    hits.truncate(MAX_RESULTS);
    hits.into_iter().map(|h| h.manga).collect()
}

// ---- AniList ----------------------------------------------------------------------------

const ANILIST_URL: &str = "https://graphql.anilist.co";
const ANILIST_QUERY: &str = "query($s: String) { Media(search: $s, type: MANGA) { id isAdult siteUrl title { romaji english native } \
recommendations(sort: RATING_DESC, perPage: 20) { nodes { rating mediaRecommendation { \
id isAdult format siteUrl title { romaji english native } coverImage { large } } } } } }";

/// A title AniList's readers also liked: a name and a picture, not yet a manga on a Source.
#[derive(Clone, Debug, PartialEq)]
pub struct Recommended {
    pub title: String,
    pub cover: Option<String>,
    pub site_url: String,
    pub adult: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AniList {
    /// The entry AniList matched to the title asked for: shown, so a wrong match is plain.
    pub matched: String,
    pub list: Vec<Recommended>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AniListError {
    /// AniList has no manga by that title.
    Unknown,
    /// Its limit (30 requests a minute) was reached.
    TooMany,
    Other(String),
}

impl AniListError {
    /// Whether asking again could help.
    pub fn can_retry(&self) -> bool {
        !matches!(self, AniListError::Unknown)
    }
}

impl std::fmt::Display for AniListError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AniListError::Unknown => f.write_str("AniList doesn't know this title."),
            AniListError::TooMany => f.write_str("AniList is taking a breather (too many requests). Try again in a minute."),
            AniListError::Other(e) => write!(f, "Couldn't ask AniList: {e}"),
        }
    }
}

#[derive(Deserialize)]
struct Titles {
    romaji: Option<String>,
    english: Option<String>,
    native: Option<String>,
}

impl Titles {
    fn shown(self) -> Option<String> {
        [self.english, self.romaji, self.native].into_iter().flatten().map(|t| t.trim().to_owned()).find(|t| !t.is_empty())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Media {
    id: i64,
    #[serde(default)]
    is_adult: bool,
    #[serde(default)]
    site_url: Option<String>,
    title: Titles,
    #[serde(default)]
    cover_image: Option<Cover>,
    #[serde(default)]
    recommendations: Option<Nodes>,
}

#[derive(Deserialize)]
struct Cover {
    large: Option<String>,
}

#[derive(Deserialize)]
struct Nodes {
    #[serde(default)]
    nodes: Vec<Node>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Node {
    #[serde(default)]
    rating: i64,
    media_recommendation: Option<Media>,
}

#[derive(Deserialize)]
struct Answer {
    data: Option<Data>,
    #[serde(default)]
    errors: Vec<ApiError>,
}

#[derive(Deserialize)]
struct Data {
    #[serde(rename = "Media")]
    media: Option<Media>,
}

#[derive(Deserialize)]
struct ApiError {
    #[serde(default)]
    message: String,
    #[serde(default)]
    status: i64,
}

/// AniList's answer as the row shows it. Entries that were removed (null), that nobody rated
/// up, the matched manga itself, repeats, and (with 18+ hidden) adult ones are left out.
pub fn parse_anilist(body: &str, show_adult: bool) -> Result<AniList, AniListError> {
    let answer: Answer = serde_json::from_str(body).map_err(|e| AniListError::Other(format!("unexpected answer ({e})")))?;
    let Some(media) = answer.data.and_then(|d| d.media) else {
        return Err(match answer.errors.first() {
            Some(e) if e.status == 404 => AniListError::Unknown,
            Some(e) if e.status == 429 => AniListError::TooMany,
            Some(e) if !e.message.is_empty() => AniListError::Other(e.message.clone()),
            _ => AniListError::Unknown,
        });
    };
    let own = media.id;
    let matched = media.title.shown().unwrap_or_default();
    let mut seen = std::collections::HashSet::new();
    let list = media
        .recommendations
        .map(|r| r.nodes)
        .unwrap_or_default()
        .into_iter()
        .filter(|n| n.rating >= 1)
        .filter_map(|n| n.media_recommendation)
        .filter(|m| m.id != own && (show_adult || !m.is_adult) && seen.insert(m.id))
        .filter_map(|m| {
            Some(Recommended {
                adult: m.is_adult,
                site_url: m.site_url.unwrap_or_default(),
                cover: m.cover_image.and_then(|c| c.large).filter(|u| u.starts_with("http")),
                title: m.title.shown()?,
            })
        })
        .collect();
    Ok(AniList { matched, list })
}

static ANILIST_HTTP: std::sync::LazyLock<reqwest::Client> = std::sync::LazyLock::new(|| {
    reqwest::Client::builder()
        // The app and its version: nothing about the person.
        .user_agent(concat!("Inkreel/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(20))
        .connect_timeout(std::time::Duration::from_secs(10))
        .build()
        .unwrap_or_default()
});

/// Ask AniList what readers of the manga called `title` also liked. One request; the title is
/// all that's sent.
pub async fn anilist(title: String, show_adult: bool) -> Result<AniList, AniListError> {
    anilist_at(ANILIST_URL, title, show_adult).await
}

async fn anilist_at(url: &str, title: String, show_adult: bool) -> Result<AniList, AniListError> {
    let body = serde_json::json!({ "query": ANILIST_QUERY, "variables": { "s": title } }).to_string();
    let resp = ANILIST_HTTP
        .post(url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .body(body)
        .send()
        .await
        .map_err(|e| AniListError::Other(if e.is_timeout() { "it took too long".to_owned() } else { "no connection".to_owned() }))?;
    let status = resp.status().as_u16();
    match status {
        404 => return Err(AniListError::Unknown),
        429 => return Err(AniListError::TooMany),
        _ => {}
    }
    let text = resp.text().await.map_err(|e| AniListError::Other(e.to_string()))?;
    match parse_anilist(&text, show_adult) {
        Err(AniListError::Other(_)) if !(200..300).contains(&status) => Err(AniListError::Other(format!("HTTP {status}"))),
        other => other,
    }
}

// ---- The section on a manga's page -------------------------------------------------------

/// Profile setting: "1" loads the section when a manga's page opens (default: when it's opened).
pub const AUTO_KEY: &str = "similar_auto";
/// Profile setting: "0" never asks AniList, and its row isn't shown.
pub const ANILIST_KEY: &str = "similar_anilist";

/// Same-Source searches running at once, and how long each may take.
const AT_ONCE: usize = 3;
const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(40);

pub fn auto_load(store: &ProfileStore) -> bool {
    store.setting(AUTO_KEY).ok().flatten().as_deref() == Some("1")
}

pub fn anilist_on(store: &ProfileStore) -> bool {
    // A setting that can't be read counts as off: nothing is sent on a guess.
    store.setting(ANILIST_KEY).is_ok_and(|v| v.as_deref() != Some("0"))
}

/// Tickets are never reused, so an answer for a page left behind can't be taken by another.
static TICKET: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub enum Row<T> {
    Idle,
    Loading,
    Done(T),
    /// What went wrong, and whether asking again could help.
    Failed(String, bool),
}

pub struct Section {
    pub open: bool,
    /// The request the rows are waiting for (0: none).
    pub ticket: u64,
    pub source: Row<Vec<RunnerManga>>,
    /// `None`: AniList is switched off.
    pub anilist: Option<Row<AniList>>,
    /// The Source the row asks (a merged manga's Info Source's); `None`: not asked yet.
    pub asked_on: Option<i64>,
}

impl Default for Section {
    fn default() -> Self {
        Self { open: false, ticket: 0, source: Row::Idle, anilist: None, asked_on: None }
    }
}

#[derive(Clone, Debug)]
pub enum Msg {
    /// Open the section (loading it the first time) or close it.
    Toggle,
    Refresh,
    RetrySource,
    RetryAniList,
    /// The manga's id and the request's ticket, then the answer.
    Source(i64, u64, Result<Vec<RunnerManga>, String>),
    AniList(i64, u64, Result<AniList, AniListError>),
    /// A cover in "On this Source" (the runner's manga id).
    Open(i64),
    /// Search every Source for a title or a name.
    Find(String),
}

impl Section {
    pub fn take_source(&mut self, ticket: u64, result: Result<Vec<RunnerManga>, String>) {
        if ticket != self.ticket || ticket == 0 || !matches!(self.source, Row::Loading) {
            return;
        }
        self.source = match result {
            Ok(list) => Row::Done(list),
            Err(e) => Row::Failed(e, true),
        };
    }

    pub fn take_anilist(&mut self, ticket: u64, result: Result<AniList, AniListError>) {
        if ticket != self.ticket || ticket == 0 || !matches!(self.anilist, Some(Row::Loading)) {
            return;
        }
        self.anilist = Some(match result {
            Ok(a) => Row::Done(a),
            Err(e) => Row::Failed(e.to_string(), e.can_retry()),
        });
    }

    pub fn manga(&self, runner_id: i64) -> Option<&RunnerManga> {
        match &self.source {
            Row::Done(list) => list.iter().find(|m| m.id == runner_id),
            _ => None,
        }
    }

    /// Whether an answer is still on its way.
    pub fn waiting(&self) -> bool {
        matches!(self.source, Row::Loading) || matches!(self.anilist, Some(Row::Loading))
    }

    /// Mark the rows as asked for under a new ticket. `source`/`anilist`: which to ask.
    fn begin(&mut self, source: bool, anilist: Option<bool>) -> u64 {
        if self.ticket == 0 || !self.waiting() {
            self.ticket = TICKET.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        if source {
            self.source = Row::Loading;
        }
        match anilist {
            Some(true) => self.anilist = Some(Row::Loading),
            Some(false) => {}
            None => self.anilist = None,
        }
        self.ticket
    }
}

/// Search the manga's own Source for its title and keywords, a few at a time.
/// `entry` is the manga whose Source is asked; `id` the page's manga, which the answer is for.
fn ask_source(s: &Session, entry: &LibraryEntry, id: i64, ticket: u64) -> Task<Message> {
    let (runner, source, own_url) = (s.runner.clone(), entry.source, entry.url.clone());
    let queries = queries(&entry.source_title);
    Task::perform(
        async move {
            let gate = std::sync::Arc::new(tokio::sync::Semaphore::new(AT_ONCE));
            let mut set = tokio::task::JoinSet::new();
            for (i, q) in queries.into_iter().enumerate() {
                let (runner, gate) = (runner.clone(), gate.clone());
                set.spawn(async move {
                    let found: Result<Vec<RunnerManga>, String> = async {
                        let _permit = gate.acquire().await.map_err(|e| e.to_string())?;
                        let c = runner.client().await?;
                        let page = tokio::time::timeout(TIMEOUT, c.browse(source, Listing::Search, 1, Some(&q)))
                            .await
                            .map_err(|_| "took too long".to_owned())?
                            .map_err(|e| e.to_string())?;
                        Ok(page.mangas)
                    }
                    .await;
                    (i, found)
                });
            }
            let mut found: Vec<Vec<RunnerManga>> = Vec::new();
            let (mut worked, mut error) = (false, None);
            while let Some(done) = set.join_next().await {
                let Ok((i, result)) = done else { continue };
                match result {
                    Ok(list) => {
                        worked = true;
                        if found.len() <= i {
                            found.resize_with(i + 1, Vec::new);
                        }
                        found[i] = list;
                    }
                    Err(e) => error = Some(e),
                }
            }
            // One search that failed doesn't spoil the others'.
            match (worked, error) {
                (false, Some(e)) => Err(e),
                _ => Ok(rank(found, &own_url)),
            }
        },
        move |r| Message::Similar(Msg::Source(id, ticket, r)),
    )
}

fn ask_anilist(s: &Session, entry: &LibraryEntry, ticket: u64) -> Task<Message> {
    let (id, title, adult) = (entry.id, entry.source_title.clone(), s.show_nsfw);
    Task::perform(anilist(title, adult), move |r| Message::Similar(Msg::AniList(id, ticket, r)))
}

/// Ask for the rows named (`source`, `anilist`), or say why a row can't be asked for.
fn ask(section: &mut Section, s: &Session, entry: &LibraryEntry, source: bool, anilist: bool) -> Task<Message> {
    let anilist_wanted = anilist_on(&s.store);
    let ticket = section.begin(source, if anilist_wanted { Some(anilist) } else { None });
    let mut tasks = Vec::new();
    if source {
        if !s.sources_loaded {
            section.source = Row::Failed("Sources are still starting.".to_owned(), true);
        } else {
            // A merged manga's own Source is its Info Source.
            let info = (entry.source == inkreel_core::MERGED_SOURCE)
                .then(|| {
                    let sources = s.store.merge_sources(entry.id).unwrap_or_default();
                    let of = sources.iter().find(|x| x.info && x.manga_id.is_some()).or(sources.iter().find(|x| x.manga_id.is_some()))?;
                    s.store.manga(of.manga_id?).ok().flatten()
                })
                .flatten();
            let from = info.as_ref().unwrap_or(entry);
            section.asked_on = Some(from.source);
            if s.sources.iter().any(|x| x.id == from.source) {
                tasks.push(ask_source(s, from, entry.id, ticket));
            } else {
                section.source = Row::Failed("Its Extension isn't installed.".to_owned(), false);
            }
        }
    }
    if anilist && anilist_wanted {
        tasks.push(ask_anilist(s, entry, ticket));
    }
    Task::batch(tasks)
}

impl App {
    pub fn update_similar(&mut self, msg: Msg) -> Task<Message> {
        if let Msg::Find(text) = msg {
            return self.search_all_from(text);
        }
        // An answer is for the page that asked, which may be under another by now (a cover
        // clicked while a row loads, the reader, a Search all).
        let msg = match msg {
            Msg::Source(id, ticket, result) => {
                if let Some(m) = self.screen.find_manga_mut(&|m| m.entry.id == id && m.similar.ticket == ticket) {
                    m.similar.take_source(ticket, result);
                }
                return Task::none();
            }
            Msg::AniList(id, ticket, result) => {
                let Some(s) = &mut self.session else { return Task::none() };
                if let Some(m) = self.screen.find_manga_mut(&|m| m.entry.id == id && m.similar.ticket == ticket) {
                    if let Ok(a) = &result {
                        // Its covers are plain pictures on the web, loaded like Source icons.
                        s.remember_icons(a.list.iter().filter_map(|r| r.cover.as_deref()));
                    }
                    m.similar.take_anilist(ticket, result);
                }
                return Task::none();
            }
            other => other,
        };
        let (Screen::Manga(state), Some(s)) = (&mut self.screen, &mut self.session) else { return Task::none() };
        let section = &mut state.similar;
        match msg {
            Msg::Find(_) => {}
            Msg::Toggle => {
                section.open = !section.open;
                if section.open && matches!(section.source, Row::Idle) {
                    return ask(section, s, &state.entry, true, true);
                }
            }
            Msg::Refresh => return ask(section, s, &state.entry, true, true),
            Msg::RetrySource => return ask(section, s, &state.entry, true, false),
            Msg::RetryAniList => return ask(section, s, &state.entry, false, true),
            Msg::Source(..) | Msg::AniList(..) => {}
            Msg::Open(runner_id) => {
                let Some(m) = section.manga(runner_id).cloned() else { return Task::none() };
                return self.open_found(m);
            }
        }
        Task::none()
    }
}

/// A row's heading, with what it's waiting for or what went wrong.
fn row_head<'a>(title: String, note: Option<String>, retry: Option<Msg>) -> Element<'a, Message> {
    let mut r = row![ui::text(title).size(15).font(ui::look().semibold)].spacing(10).align_y(Alignment::Center);
    if let Some(n) = note {
        r = r.push(ui::muted(n));
    }
    if let Some(m) = retry {
        r = r.push(button(ui::text("Retry").size(13)).on_press(Message::Similar(m)).padding([3, 10]).style(ui::secondary));
    }
    r.into()
}

fn strip<'a>(cards: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    scrollable(row(cards).spacing(6).padding(iced::Padding { bottom: 12.0, ..Default::default() }))
        .direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::new().width(6).scroller_width(6)))
        .width(Length::Fill)
        .into()
}

fn card<'a>(s: &'a Session, key: CoverKey, title: &'a str, note: Option<&'static str>, on_press: Message) -> Element<'a, Message> {
    let mut c = column![
        container(cover_view(s.cover(key), title)).width(130).height(190),
        container(ui::card_title(title)).width(130),
    ]
    .spacing(6);
    if let Some(n) = note {
        c = c.push(ui::muted(n).size(12));
    }
    sensor(button(c).on_press(on_press).padding(6).style(ui::ghost))
        .key(key)
        .on_show(move |_| Message::WantCover(key))
        .anticipate(300)
        .into()
}

/// The "Similar titles" section of a manga's page.
pub fn view<'a>(section: &'a Section, entry: &'a LibraryEntry, s: &'a Session) -> Element<'a, Message> {
    let mut head = row![
        button(ui::text(if section.open { "Similar titles ▾" } else { "Similar titles ▸" }).size(18))
            .on_press(Message::Similar(Msg::Toggle))
            .padding([4, 8])
            .style(ui::ghost),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    if !section.open {
        return head.into();
    }
    head = head.push(space().width(Length::Fill)).push(
        button(ui::text("Refresh").size(13))
            .on_press_maybe((!section.waiting()).then_some(Message::Similar(Msg::Refresh)))
            .padding([4, 12])
            .style(ui::secondary),
    );
    let mut col = column![head].spacing(10);

    let source_name = s.source_name(section.asked_on.unwrap_or(entry.source));
    let on_source = "On this Source".to_owned();
    match &section.source {
        Row::Idle | Row::Loading => col = col.push(row_head(on_source, Some("Searching…".to_owned()), None)),
        Row::Failed(e, retry) => {
            let note = if *retry { format!("Couldn't search: {}", first_line(e)) } else { e.clone() };
            col = col.push(row_head(on_source, Some(note), retry.then_some(Msg::RetrySource)));
        }
        Row::Done(list) if list.is_empty() => {
            col = col.push(row_head(on_source, Some(format!("Nothing similar on {source_name}")), None));
        }
        Row::Done(list) => {
            let in_library: std::collections::HashSet<(i64, &str)> =
                s.library_all.iter().filter(|m| m.favorite).map(|m| (m.source, m.url.as_str())).collect();
            let cards = list
                .iter()
                .map(|m| {
                    let owned = in_library.contains(&(m.source_id, m.url.as_str()));
                    card(s, CoverKey::Runner(m.id), &m.title, owned.then_some("In Library"), Message::Similar(Msg::Open(m.id)))
                })
                .collect();
            col = col.push(row_head(on_source, Some(source_name), None)).push(strip(cards));
        }
    }

    let also = "Readers also liked".to_owned();
    match &section.anilist {
        None => {}
        Some(Row::Idle | Row::Loading) => col = col.push(row_head(also, Some("Asking AniList…".to_owned()), None)),
        Some(Row::Failed(e, retry)) => col = col.push(row_head(also, Some(e.clone()), retry.then_some(Msg::RetryAniList))),
        Some(Row::Done(a)) if a.list.is_empty() => {
            col = col.push(row_head(also, Some(format!("AniList has no suggestions for “{}”", a.matched)), None));
        }
        Some(Row::Done(a)) => {
            let cards = a
                .list
                .iter()
                .map(|r| {
                    // No picture: a key nothing answers, so the title card shows.
                    let key = icon_key(r.cover.as_deref().unwrap_or(&r.site_url));
                    card(s, key, &r.title, None, Message::Similar(Msg::Find(r.title.clone())))
                })
                .collect();
            col = col
                .push(row_head(also, Some(format!("from AniList's “{}” · a click searches your Sources", a.matched)), None))
                .push(strip(cards));
        }
    }
    col.into()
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

    fn urls(list: &[RunnerManga]) -> Vec<&str> {
        list.iter().map(|m| m.url.as_str()).collect()
    }

    #[test]
    fn keywords_drop_punctuation_numbers_and_filler() {
        // A hyphen inside a word stays, as in Komikku.
        assert_eq!(keywords("The Rising of the Shield Hero 2: Re-Start!"), ["re-start", "rising", "shield", "hero"]);
        assert_eq!(keywords("Kaguya-sama wa Kokurasetai - Tensai-tachi no Renai Zunousen"), ["tensai-tachi", "kaguya-sama", "kokurasetai", "zunousen"]);
        assert_eq!(keywords("A [B] (c) \"x\" 100"), Vec::<String>::new());
        assert_eq!(keywords("Dr. Stone"), ["stone", "dr"]);
        assert_eq!(keywords("Spy × Family: Spy"), ["family", "spy"], "a repeated word once");
    }

    #[test]
    fn keywords_are_capped_at_four_longest_first() {
        let k = keywords("One Two Three Four Fives Sixes Sevens");
        assert_eq!(k, ["sevens", "three", "fives", "sixes"]);
    }

    #[test]
    fn a_one_word_title_searches_once() {
        assert_eq!(queries("Bleach"), ["Bleach"]);
        assert_eq!(queries(" Solo Leveling "), ["Solo Leveling", "leveling", "solo"]);
    }

    #[test]
    fn a_title_of_numbers_or_japanese_is_one_search() {
        assert_eq!(queries("20"), ["20"]);
        assert_eq!(queries("進撃の巨人"), ["進撃の巨人"]);
        assert_eq!(queries("  "), Vec::<String>::new());
        assert!(queries("薬屋のひとりごと 〜猫猫の後宮謎解き手帳〜").len() <= 1 + MAX_KEYWORDS);
    }

    #[test]
    fn rank_puts_the_most_found_first_and_leaves_itself_out() {
        let found = vec![
            vec![manga(1, "/self"), manga(2, "/sequel"), manga(3, "/whole-only")],
            vec![manga(4, "/word-only"), manga(5, "/twice"), manga(5, "/twice")],
            vec![manga(5, "/twice"), manga(2, "/sequel"), manga(1, "/self")],
            vec![manga(2, "/sequel")],
        ];
        let out = rank(found, "/self");
        assert_eq!(urls(&out), ["/sequel", "/twice", "/whole-only", "/word-only"]);
        assert_eq!(out[0].id, 2);
    }

    #[test]
    fn rank_stops_at_thirty() {
        let found = vec![(0..50).map(|i| manga(i, &format!("/m/{i}"))).collect()];
        assert_eq!(rank(found, "/none").len(), MAX_RESULTS);
        assert!(rank(Vec::new(), "/none").is_empty());
    }

    const SAMPLE: &str = include_str!("similar_anilist_sample.json");

    #[test]
    fn anilist_sample_is_read() {
        let a = parse_anilist(SAMPLE, true).unwrap();
        assert_eq!(a.matched, "One Piece");
        let titles: Vec<_> = a.list.iter().map(|r| r.title.as_str()).collect();
        // In AniList's order; the removed entry, the unrated one, One Piece itself and the
        // repeat are gone. Without an English title the romaji one is shown.
        assert_eq!(titles, ["Hunter x Hunter", "Dragon Ball", "Adults Only", "FAIRY TAIL"]);
        assert_eq!(a.list[0].cover.as_deref(), Some("https://s4.anilist.co/file/anilistcdn/media/manga/cover/medium/bx30026-uCvXMudMzmwI.jpg"));
        assert_eq!(a.list[0].site_url, "https://anilist.co/manga/30026");
        assert_eq!(a.list[3].cover, None);
    }

    #[test]
    fn adult_entries_follow_the_18_plus_switch() {
        let a = parse_anilist(SAMPLE, false).unwrap();
        assert!(a.list.iter().all(|r| !r.adult));
        assert_eq!(a.list.len(), 3);
    }

    #[test]
    fn an_error_body_is_unknown_or_other() {
        let unknown = r#"{"errors":[{"message":"Not Found.","status":404,"locations":[{"line":1,"column":20}]}],"data":{"Media":null}}"#;
        assert_eq!(parse_anilist(unknown, true), Err(AniListError::Unknown));
        let busy = r#"{"errors":[{"message":"Too Many Requests.","status":429}],"data":null}"#;
        assert_eq!(parse_anilist(busy, true), Err(AniListError::TooMany));
        let other = r#"{"errors":[{"message":"Internal Server Error","status":500}],"data":null}"#;
        assert_eq!(parse_anilist(other, true), Err(AniListError::Other("Internal Server Error".into())));
        assert!(matches!(parse_anilist("<html>", true), Err(AniListError::Other(_))));
        // A manga nobody recommended anything for: matched, with an empty list.
        let none = r#"{"data":{"Media":{"id":1,"title":{"romaji":"X"},"recommendations":{"nodes":[]}}}}"#;
        assert_eq!(parse_anilist(none, true), Ok(AniList { matched: "X".into(), list: vec![] }));
        assert!(!AniListError::Unknown.can_retry() && AniListError::TooMany.can_retry());
    }

    fn loading(anilist: bool) -> (Section, u64) {
        let mut sec = Section::default();
        let ticket = sec.begin(true, anilist.then_some(true));
        (sec, ticket)
    }

    #[test]
    fn a_late_answer_for_another_request_is_dropped() {
        let (mut sec, first) = loading(true);
        sec.take_source(first, Ok(vec![manga(1, "/a")]));
        sec.take_anilist(first, Err(AniListError::TooMany));
        // Refresh: a new request; the old one's answers arrive after.
        sec.source = Row::Idle;
        let second = sec.begin(true, Some(true));
        assert_ne!(first, second);
        sec.take_source(first, Ok(vec![manga(9, "/late")]));
        sec.take_anilist(first, Ok(AniList { matched: "Late".into(), list: vec![] }));
        assert!(matches!(sec.source, Row::Loading) && matches!(sec.anilist, Some(Row::Loading)));
        sec.take_source(second, Ok(vec![manga(2, "/b")]));
        assert!(sec.manga(2).is_some() && sec.manga(9).is_none());
        // A section nothing was asked of takes nothing.
        let mut idle = Section::default();
        idle.take_source(0, Ok(vec![manga(1, "/a")]));
        assert!(matches!(idle.source, Row::Idle));
        // Another page's section never shares a ticket.
        let (mut other, t) = loading(false);
        assert_ne!(t, second);
        other.take_source(second, Ok(vec![manga(3, "/c")]));
        assert!(other.manga(3).is_none());
    }

    #[test]
    fn the_anilist_row_is_absent_when_switched_off() {
        let (mut sec, ticket) = loading(false);
        assert!(sec.anilist.is_none());
        sec.take_anilist(ticket, Ok(AniList { matched: "X".into(), list: vec![] }));
        assert!(sec.anilist.is_none(), "an answer nobody asked for isn't shown");
    }

    #[test]
    fn waiting_is_over_when_both_rows_have_answered() {
        let (mut sec, ticket) = loading(true);
        assert!(sec.waiting());
        sec.take_source(ticket, Err("no connection".into()));
        assert!(sec.waiting());
        sec.take_anilist(ticket, Err(AniListError::Unknown));
        assert!(!sec.waiting());
        assert!(matches!(&sec.source, Row::Failed(e, true) if e == "no connection"));
        assert!(matches!(&sec.anilist, Some(Row::Failed(_, false))), "an unknown title can't be retried");
        // Retrying one row keeps the other's answer and its ticket.
        let again = sec.begin(true, Some(false));
        assert!(matches!(sec.source, Row::Loading) && matches!(sec.anilist, Some(Row::Failed(..))));
        sec.take_source(again, Ok(vec![]));
        assert!(!sec.waiting());
    }

    #[test]
    fn an_answer_reaches_its_page_while_another_covers_it() {
        use crate::app::App;
        let (_dir, mut app) = App::for_test();
        let (a, b) = (app.test_manga("A"), app.test_manga("B"));
        let _ = app.open_manga(a, None);
        let _ = app.update_similar(Msg::Toggle);
        let Screen::Manga(m) = &app.screen else { panic!() };
        let ticket = m.similar.ticket;
        assert!(matches!(m.similar.anilist, Some(Row::Loading)));
        // A cover is clicked before AniList answers: B's page is over A's.
        let here = std::mem::replace(&mut app.screen, Screen::Library(Default::default()));
        let _ = app.open_manga(b, Some(Box::new(here)));
        let _ = app.update_similar(Msg::AniList(a, ticket, Ok(AniList { matched: "A".into(), list: vec![] })));
        let Screen::Manga(m) = &app.screen else { panic!() };
        assert!(m.similar.anilist.is_none(), "B's own section is untouched");
        let _ = app.update_manga(crate::screens::manga::Msg::Back);
        let Screen::Manga(m) = &app.screen else { panic!() };
        assert_eq!(m.entry.id, a);
        assert!(matches!(&m.similar.anilist, Some(Row::Done(x)) if x.matched == "A"), "not stuck on Asking AniList…");
    }

    #[test]
    fn keywords_split_on_curly_quotes_dashes_and_brackets() {
        assert_eq!(keywords("Re:ZERO -Starting Life in Another World-"), ["starting", "another", "world", "zero"]);
        assert_eq!(keywords("“Oshi no Ko”"), ["oshi", "ko"]);
        assert_eq!(keywords("【Oshi】 ‘Ko’ — «Aa» 《Bb》"), ["oshi", "ko", "aa", "bb"]);
        assert_eq!(keywords("Kaguya-sama"), ["kaguya-sama"], "a hyphen inside a word stays");
        assert_eq!(keywords("- -- x-"), Vec::<String>::new());
    }

    /// A stand-in for AniList on this computer: answers one request with `status` and `body`,
    /// and hands back what it was sent.
    async fn stand_in(status: u16, body: &'static str) -> (String, tokio::sync::oneshot::Receiver<String>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let (tx, rx) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            let Ok((mut sock, _)) = listener.accept().await else { return };
            let mut got = Vec::new();
            let mut buf = [0u8; 4096];
            // Headers, then the body they announce.
            loop {
                let Ok(n) = sock.read(&mut buf).await else { return };
                got.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&got).to_lowercase();
                let Some(end) = text.find("\r\n\r\n") else { continue };
                let len: usize = text.split("content-length:").nth(1).and_then(|r| r.lines().next()).and_then(|v| v.trim().parse().ok()).unwrap_or(0);
                if n == 0 || got.len() >= end + 4 + len {
                    break;
                }
            }
            let resp = format!("HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
            let _ = sock.write_all(resp.as_bytes()).await;
            let _ = tx.send(String::from_utf8_lossy(&got).into_owned());
        });
        (url, rx)
    }

    #[tokio::test]
    async fn too_many_requests_can_be_retried_and_an_unknown_title_cannot() {
        let busy = r#"{"errors":[{"message":"Too Many Requests.","status":429}],"data":null}"#;
        let (url, _) = stand_in(429, busy).await;
        let e = anilist_at(&url, "A".into(), true).await.unwrap_err();
        assert_eq!(e, AniListError::TooMany);
        assert!(e.can_retry());
        // The row it becomes: the message, with Retry.
        let mut sec = Section::default();
        let ticket = sec.begin(false, Some(true));
        sec.take_anilist(ticket, Err(e));
        assert!(matches!(&sec.anilist, Some(Row::Failed(m, true)) if m.contains("too many requests")));

        let (url, _) = stand_in(404, r#"{"errors":[{"message":"Not Found.","status":404}],"data":{"Media":null}}"#).await;
        assert_eq!(anilist_at(&url, "A".into(), true).await, Err(AniListError::Unknown));
        // Trouble at AniList's end, with a page that isn't an answer.
        let (url, _) = stand_in(502, "<html>Bad Gateway</html>").await;
        assert_eq!(anilist_at(&url, "A".into(), true).await, Err(AniListError::Other("HTTP 502".into())));
        // Nobody there at all.
        assert!(matches!(anilist_at("http://127.0.0.1:1", "A".into(), true).await, Err(AniListError::Other(_))));
    }

    #[tokio::test]
    async fn only_the_title_and_the_apps_name_are_sent() {
        let (url, sent) = stand_in(200, SAMPLE).await;
        let a = anilist_at(&url, "One \"Piece\"".into(), true).await.unwrap();
        assert_eq!(a.matched, "One Piece");
        let sent = sent.await.unwrap();
        let (head, body) = sent.split_once("\r\n\r\n").unwrap();
        let head = head.to_lowercase();
        assert!(head.contains(&format!("user-agent: inkreel/{}", env!("CARGO_PKG_VERSION"))), "{head}");
        assert!(!head.contains("cookie") && !head.contains("authorization"), "{head}");
        let body: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!(body["variables"], serde_json::json!({ "s": "One \"Piece\"" }));
        assert_eq!(body.as_object().unwrap().len(), 2, "the query and its one variable");
    }

    #[tokio::test]
    #[ignore = "network"]
    async fn live_anilist() {
        let a = anilist("One Piece".into(), false).await.unwrap();
        assert!(a.matched.to_lowercase().contains("one piece"), "{}", a.matched);
        assert!(!a.list.is_empty());
        assert_eq!(anilist("zzqqxxnotatitle12345".into(), false).await, Err(AniListError::Unknown));
    }
}
