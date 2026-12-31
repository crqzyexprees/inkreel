//! Search every installed Source at once (Browse's "Search all sources", and Migrate).
//!
//! Each Source is one row that fills in as its results arrive; a few Sources are asked at a
//! time so a long list doesn't swamp the runner or the sites.

use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use iced::{
    Alignment, Element, Length, Task,
    widget::{button, column, container, row, scrollable, sensor, space},
};
use inkreel_runner::{Listing, RunnerManga};

use crate::{
    app::{App, CoverKey, Message, Screen, Session},
    screens::{
        browse::{lang_matches, lang_name, source_icon},
        library::cover_view,
    },
    ui,
};

/// How many Sources are asked at the same time.
const AT_ONCE: usize = 5;

static GENERATION: AtomicU64 = AtomicU64::new(1);

pub enum Status {
    Waiting,
    Done(Vec<RunnerManga>),
    Failed(String),
}

pub struct Row {
    pub source: i64,
    pub status: Status,
}

#[derive(Default)]
pub struct Global {
    /// Matches results to the search that asked for them.
    pub generation: u64,
    pub query: String,
    pub rows: Vec<Row>,
}

impl Global {
    /// Search every Source in the Profile's language (except `skip`) for `query`.
    pub fn start(&mut self, s: &Session, query: &str, skip: Option<i64>) -> Task<Message> {
        let query = query.trim().to_owned();
        self.generation = GENERATION.fetch_add(1, Ordering::Relaxed);
        self.query = query.clone();
        self.rows.clear();
        if query.is_empty() {
            return Task::none();
        }
        let mut sources: Vec<_> = s
            .sources
            .iter()
            .filter(|x| x.id != 0 && Some(x.id) != skip && lang_matches(&x.lang, &s.source_lang) && (s.show_nsfw || !x.is_nsfw()))
            .collect();
        sources.sort_by_key(|x| x.name.to_lowercase());
        let gate = Arc::new(tokio::sync::Semaphore::new(AT_ONCE));
        let generation = self.generation;
        let tasks = sources.into_iter().map(|src| {
            self.rows.push(Row { source: src.id, status: Status::Waiting });
            let (runner, gate, query, source) = (s.runner.clone(), gate.clone(), query.clone(), src.id);
            Task::perform(
                async move {
                    let _permit = gate.acquire().await.map_err(|e| e.to_string())?;
                    let c = runner.client().await?;
                    let page = tokio::time::timeout(
                        std::time::Duration::from_secs(40),
                        c.browse(source, Listing::Search, 1, Some(&query)),
                    )
                    .await
                    .map_err(|_| "took too long".to_owned())?
                    .map_err(|e| e.to_string())?;
                    Ok(page.mangas)
                },
                move |r| Message::Found(generation, source, r),
            )
        });
        Task::batch(tasks.collect::<Vec<_>>())
    }

    pub fn found(&mut self, generation: u64, source: i64, result: Result<Vec<RunnerManga>, String>) {
        if generation != self.generation {
            return;
        }
        if let Some(row) = self.rows.iter_mut().find(|r| r.source == source) {
            row.status = match result {
                Ok(m) => Status::Done(m),
                Err(e) => Status::Failed(e),
            };
        }
    }

    pub fn manga(&self, runner_id: i64) -> Option<&RunnerManga> {
        self.rows.iter().find_map(|r| match &r.status {
            Status::Done(list) => list.iter().find(|m| m.id == runner_id),
            _ => None,
        })
    }

    pub fn waiting(&self) -> usize {
        self.rows.iter().filter(|r| matches!(r.status, Status::Waiting)).count()
    }
}

impl App {
    /// Results for whichever screen is searching.
    pub fn found(&mut self, generation: u64, source: i64, result: Result<Vec<RunnerManga>, String>) {
        match &mut self.screen {
            Screen::Browse(b) => {
                if let Some(g) = &mut b.global {
                    g.found(generation, source, result);
                }
            }
            Screen::Migrate(m) => m.search.found(generation, source, result),
            // A Browse left for another tab keeps filling in.
            _ => {
                if let Some(g) = self.session.as_mut().and_then(|s| s.browse_view.as_mut()).and_then(|b| b.global.as_mut()) {
                    g.found(generation, source, result);
                }
            }
        }
    }
}

/// The results, one row per Source: Sources with matches first, then the rest as they finish.
///
/// `taken`: results (Source, address) that can't be picked, with the words to say why.
pub fn view<'a>(
    g: &'a Global,
    s: &'a Session,
    pick: impl Fn(i64) -> Message + Copy + 'a,
    highlight: Option<i64>,
    taken: Option<(&'a std::collections::HashSet<(i64, String)>, &'a str)>,
) -> Element<'a, Message> {
    if g.rows.is_empty() {
        let msg = if g.query.is_empty() { "Type a title and press Enter." } else { "No installed Sources in this language." };
        return ui::empty_state("Search all sources", msg);
    }
    let in_library: std::collections::HashSet<(i64, &str)> =
        s.library_all.iter().filter(|m| m.favorite).map(|m| (m.source, m.url.as_str())).collect();
    let mut order: Vec<&Row> = g.rows.iter().collect();
    order.sort_by_key(|r| match &r.status {
        Status::Done(m) if !m.is_empty() => 0,
        Status::Waiting => 1,
        Status::Done(_) => 2,
        Status::Failed(_) => 3,
    });
    let rows = order.into_iter().map(|r| -> Element<'a, Message> {
        let src = s.sources.iter().find(|x| x.id == r.source);
        let name = src.map(|x| x.name.as_str()).unwrap_or("Source");
        let status: Element<'a, Message> = match &r.status {
            Status::Waiting => ui::muted("Searching…").into(),
            Status::Done(m) if m.is_empty() => ui::muted("No results").into(),
            Status::Done(m) => ui::muted(format!("{} found", m.len())).into(),
            Status::Failed(e) => ui::muted(format!("Couldn't search: {}", first_line(e))).into(),
        };
        let header = row![
            src.map_or_else(|| Element::from(space().width(28)), |x| source_icon(s, &x.icon_url, &x.name, 28.0)),
            ui::text(name).size(16).font(ui::look().semibold),
            ui::muted(src.map(|x| lang_name(&x.lang)).unwrap_or_default()),
            status,
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        let Status::Done(list) = &r.status else { return column![header].padding([6, 0]).into() };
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
            let why_not = taken.filter(|(set, _)| set.contains(&(m.source_id, m.url.clone()))).map(|(_, why)| why);
            if let Some(why) = why_not {
                c = c.push(ui::muted(why).size(12));
            } else if in_library.contains(&(m.source_id, m.url.as_str())) {
                c = c.push(ui::muted("In Library").size(12));
            }
            let selected = highlight == Some(m.id);
            sensor(
                button(c)
                    .on_press_maybe(why_not.is_none().then(|| pick(m.id)))
                    .padding(6)
                    .style(move |t, st| if selected { ui::chip(true)(t, st) } else { ui::ghost(t, st) }),
            )
            // Rows move as Sources answer, so a card often takes over the widget state of a card
            // already shown there: keyed, the sensor fires again for the new cover.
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

fn first_line(e: &str) -> &str {
    let line = e.lines().next().unwrap_or(e);
    match line.char_indices().nth(90) {
        Some((i, _)) => &line[..i],
        None => line,
    }
}
