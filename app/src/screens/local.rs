//! Local Library: comics on this computer, read where they are. Added folders are rescanned each
//! time this tab opens, so new files appear and moved files keep their progress. Inkreel never
//! deletes, moves or edits these files.

use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
};

use iced::{
    Alignment, Element, Length, Task,
    widget::{button, column, container, grid, row, scrollable, sensor, space, text},
};
use inkreel_core::{
    ProfileStore,
    local::{self, Kind, LocalItem, ScanReport},
};

use crate::{
    app::{App, CoverKey, Message, Screen},
    screens::{library::cover_view, reader},
    ui,
};

#[derive(Default)]
pub struct State {
    pub items: Vec<LocalItem>,
    pub roots: Vec<PathBuf>,
    pub series: Option<String>,
    pub filter: String,
    pub scanning: bool,
    pub show_folders: bool,
    /// Chosen folder covers: series → content fingerprint (no entry = plain placeholder).
    pub covers: HashMap<String, String>,
    /// How a folder's files are shown; saved per Profile.
    pub view: View,
}

/// How a folder's files are laid out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    List,
    Grid,
}

pub const VIEW_KEY: &str = "local_view";

impl View {
    pub fn key(self) -> &'static str {
        match self {
            View::List => "list",
            View::Grid => "grid",
        }
    }

    pub fn from_key(k: &str) -> Option<Self> {
        match k {
            "list" => Some(View::List),
            "grid" => Some(View::Grid),
            _ => None,
        }
    }
}

impl State {
    pub fn reload(&mut self, store: &ProfileStore) {
        self.items = store.local_items().unwrap_or_default();
        self.roots = store.local_roots().unwrap_or_default();
        self.covers = store.local_series_covers().unwrap_or_default();
        self.view = store.setting(VIEW_KEY).ok().flatten().and_then(|v| View::from_key(&v)).unwrap_or_default();
    }

    /// Series name → its items in reading order.
    fn grouped(&self) -> BTreeMap<String, Vec<&LocalItem>> {
        let mut map: BTreeMap<String, Vec<&LocalItem>> = BTreeMap::new();
        for it in &self.items {
            map.entry(it.series.clone()).or_default().push(it);
        }
        for v in map.values_mut() {
            v.sort_by(|a, b| crate::downloads::natural_cmp(&a.title, &b.title));
        }
        map
    }
}

#[derive(Clone, Debug)]
pub enum Msg {
    AddFiles,
    AddFolder,
    Picked(Vec<PathBuf>),
    Rescan,
    Scanned(Result<ScanReport, String>, bool),
    Series(Option<String>),
    Filter(String),
    Read(i64),
    Continue(String),
    Locate(i64),
    Located(i64, Option<PathBuf>),
    Remove(i64),
    RemoveRoot(PathBuf),
    ToggleFolders,
    /// Use this content as the folder's cover, or `None` for the plain placeholder.
    SetCover(String, Option<String>),
    View(View),
}

/// Image file names inside a folder, in reading order.
pub fn folder_pages(dir: &std::path::Path) -> Result<Vec<String>, String> {
    let rd = std::fs::read_dir(dir).map_err(|e| format!("couldn't open {}: {e}", dir.display()))?;
    let mut names: Vec<String> = rd
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()) && local::is_image(&e.path()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort_by(|a, b| crate::downloads::natural_cmp(a, b));
    Ok(names)
}

impl App {
    pub fn update_local(&mut self, msg: Msg) -> Task<Message> {
        let window = self.window;
        let (Screen::Local(state), Some(s)) = (&mut self.screen, &mut self.session) else { return Task::none() };
        let data = self.data.clone();
        let profile = s.profile.id;
        match msg {
            Msg::AddFiles | Msg::AddFolder => {
                let folder = matches!(msg, Msg::AddFolder);
                return Task::perform(
                    async move {
                        let d = rfd::AsyncFileDialog::new();
                        if folder {
                            d.set_title("Add a folder to the Local Library")
                                .pick_folders()
                                .await
                                .map(|v| v.into_iter().map(|f| f.path().to_path_buf()).collect())
                                .unwrap_or_default()
                        } else {
                            d.set_title("Add comics to the Local Library")
                                .add_filter("Comics and books", &["cbz", "zip", "cbr", "rar", "cb7", "7z", "cbt", "pdf", "epub"])
                                .pick_files()
                                .await
                                .map(|v| v.into_iter().map(|f| f.path().to_path_buf()).collect())
                                .unwrap_or_default()
                        }
                    },
                    |paths| Message::Local(Msg::Picked(paths)),
                );
            }
            Msg::Picked(paths) => {
                if paths.is_empty() {
                    return Task::none();
                }
                state.scanning = true;
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let store = ProfileStore::open(&data, profile).map_err(|e| e.to_string())?;
                            let mut total = ScanReport::default();
                            for p in paths {
                                let r = store.add_local_root(&p, &local::scan(&p)).map_err(|e| e.to_string())?;
                                total.added += r.added;
                                total.moved += r.moved;
                                total.missing += r.missing;
                            }
                            Ok(total)
                        })
                        .await
                        .map_err(|e| e.to_string())?
                    },
                    |r| Message::Local(Msg::Scanned(r, true)),
                );
            }
            Msg::Rescan => {
                if state.scanning || state.roots.is_empty() {
                    return Task::none();
                }
                state.scanning = true;
                let roots = state.roots.clone();
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let store = ProfileStore::open(&data, profile).map_err(|e| e.to_string())?;
                            let mut total = ScanReport::default();
                            for root in roots {
                                // A drive that isn't plugged in: leave its items alone instead of
                                // marking everything missing.
                                if !root.exists() {
                                    let parent_there = root.parent().is_some_and(|p| p.exists());
                                    if !parent_there {
                                        continue;
                                    }
                                }
                                let r = store.sync_local_root(&root, &local::scan(&root)).map_err(|e| e.to_string())?;
                                total.added += r.added;
                                total.moved += r.moved;
                                total.missing += r.missing;
                            }
                            Ok(total)
                        })
                        .await
                        .map_err(|e| e.to_string())?
                    },
                    |r| Message::Local(Msg::Scanned(r, false)),
                );
            }
            Msg::Scanned(result, manual) => {
                state.scanning = false;
                state.reload(&s.store);
                match result {
                    Ok(r) => {
                        let mut parts = Vec::new();
                        if r.added > 0 {
                            parts.push(format!("{} added", r.added));
                        }
                        if r.moved > 0 {
                            parts.push(format!("{} moved (progress kept)", r.moved));
                        }
                        if r.missing > 0 {
                            parts.push(format!("{} missing", r.missing));
                        }
                        if !parts.is_empty() {
                            self.toast(format!("Local Library: {}", parts.join(", ")));
                        } else if manual {
                            self.toast("Nothing new to add there");
                        }
                    }
                    Err(e) => self.error(format!("Couldn't scan: {e}")),
                }
            }
            Msg::Series(name) => state.series = name,
            Msg::Filter(f) => state.filter = f,
            Msg::ToggleFolders => state.show_folders = !state.show_folders,
            Msg::SetCover(series, fingerprint) => match s.store.set_local_series_cover(&series, fingerprint.as_deref()) {
                Ok(()) => {
                    match fingerprint {
                        Some(fp) => state.covers.insert(series, fp),
                        None => state.covers.remove(&series),
                    };
                }
                Err(e) => self.error(format!("Couldn't change the cover: {e}")),
            },
            Msg::View(v) => {
                state.view = v;
                let _ = s.store.set_setting(VIEW_KEY, v.key());
            }
            Msg::Read(id) => {
                let Some(item) = state.items.iter().find(|i| i.id == id) else { return Task::none() };
                if item.missing {
                    return self.update_local(Msg::Locate(id));
                }
                let series = item.series.clone();
                let back = std::mem::replace(&mut self.screen, Screen::Library(Default::default()));
                let Some(s) = &self.session else { return Task::none() };
                let (r, task) = reader::State::open_local(&series, id, Box::new(back), s, window);
                self.screen = Screen::Reader(r);
                return task;
            }
            Msg::Continue(series) => {
                let groups = state.grouped();
                let Some(items) = groups.get(&series) else { return Task::none() };
                // The first unfinished item, else the most recently read one.
                let pick = items
                    .iter()
                    .find(|i| !i.finished && !i.missing)
                    .or_else(|| items.iter().max_by_key(|i| i.last_read))
                    .map(|i| i.id);
                if let Some(id) = pick {
                    return self.update_local(Msg::Read(id));
                }
            }
            Msg::Locate(id) => {
                let Some(item) = state.items.iter().find(|i| i.id == id) else { return Task::none() };
                let folder = item.kind == Kind::Folder;
                let title = format!("Where is \"{}\" now?", item.title);
                return Task::perform(
                    async move {
                        let d = rfd::AsyncFileDialog::new().set_title(title);
                        if folder {
                            d.pick_folder().await.map(|f| f.path().to_path_buf())
                        } else {
                            d.pick_file().await.map(|f| f.path().to_path_buf())
                        }
                    },
                    move |p| Message::Local(Msg::Located(id, p)),
                );
            }
            Msg::Located(_, None) => {}
            Msg::Located(id, Some(path)) => {
                let Some(item) = state.items.iter().find(|i| i.id == id) else { return Task::none() };
                // Accept it only if it's the same content, so progress isn't attached to the wrong file.
                let fp = if item.kind == Kind::Folder {
                    let mut images: Vec<(String, u64)> = std::fs::read_dir(&path)
                        .map(|rd| {
                            rd.filter_map(|e| e.ok())
                                .filter(|e| local::is_image(&e.path()))
                                .map(|e| (e.file_name().to_string_lossy().into_owned(), e.metadata().map(|m| m.len()).unwrap_or(0)))
                                .collect()
                        })
                        .unwrap_or_default();
                    images.sort();
                    Ok(local::folder_fingerprint(&images))
                } else {
                    local::file_fingerprint(&path)
                };
                match fp {
                    Ok(fp) if fp == item.fingerprint => {
                        let _ = s.store.relocate_local_item(id, &path);
                        state.reload(&s.store);
                        self.toast("Found it — progress kept");
                    }
                    Ok(_) => self.error("That isn't the same file (its contents differ)"),
                    Err(e) => self.error(format!("Couldn't read that: {e}")),
                }
            }
            Msg::Remove(id) => {
                let _ = s.store.remove_local_item(id);
                state.reload(&s.store);
                self.toast("Removed from the Local Library (the file itself is untouched)");
            }
            Msg::RemoveRoot(root) => {
                let _ = s.store.remove_local_root(&root);
                state.reload(&s.store);
                self.toast("Folder removed from the Local Library (files untouched)");
            }
        }
        Task::none()
    }
}

pub fn view<'a>(state: &'a State, s: &'a crate::app::Session) -> Element<'a, Message> {
    let toolbar = row![
        ui::section_title("Local Library"),
        space().width(Length::Fill),
        ui::text_input("Search", &state.filter).on_input(|v| Message::Local(Msg::Filter(v))).width(220),
        button(ui::text("Add files…").size(14)).on_press(Message::Local(Msg::AddFiles)).style(ui::primary),
        button(ui::text("Add folder…").size(14)).on_press(Message::Local(Msg::AddFolder)).style(ui::secondary),
        button(ui::text(if state.scanning { "Scanning…" } else { "Rescan" }).size(14))
            .on_press_maybe((!state.scanning && !state.roots.is_empty()).then_some(Message::Local(Msg::Rescan)))
            .style(ui::secondary),
        button(ui::text(format!("Folders ({})", state.roots.len())).size(14))
            .on_press(Message::Local(Msg::ToggleFolders))
            .style(ui::ghost),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let mut page = column![container(toolbar).padding([10, 16])];
    if state.show_folders {
        let mut roots = column![ui::muted("Added files and folders (folders are rescanned whenever you open this tab):")].spacing(6);
        for r in &state.roots {
            roots = roots.push(
                row![
                    ui::text(r.display().to_string()).size(13).width(Length::Fill),
                    if r.exists() { ui::muted("") } else { ui::muted("not found") },
                    button(ui::text("Remove").size(12)).on_press(Message::Local(Msg::RemoveRoot(r.clone()))).style(ui::ghost),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
        }
        page = page.push(container(ui::card(roots)).padding([0, 16]));
    }

    let body: Element<'a, Message> = if state.items.is_empty() {
        ui::empty_state(
            "Nothing here yet",
            "Add comics (CBZ, CBR, PDF, EPUB), EPUB novels, or folders of images. They're read where they are — nothing is copied or moved.",
        )
    } else if let Some(series) = &state.series {
        series_view(state, s, series)
    } else {
        series_grid(state, s)
    };
    page.push(body).height(Length::Fill).into()
}

fn series_grid<'a>(state: &'a State, s: &'a crate::app::Session) -> Element<'a, Message> {
    let f = state.filter.to_lowercase();
    let groups = state.grouped();
    let cards = groups
        .into_iter()
        .filter(|(name, items)| f.is_empty() || name.to_lowercase().contains(&f) || items.iter().any(|i| i.title.to_lowercase().contains(&f)))
        .map(|(name, items)| {
            let first = items[0];
            let cover_item = local::series_cover(&items, state.covers.get(&name).map(String::as_str));
            let key = CoverKey::Local(cover_item.unwrap_or(first).id);
            let unfinished = items.iter().filter(|i| !i.finished).count();
            let missing = items.iter().filter(|i| i.missing).count();
            let mut layers = iced::widget::stack![folder_cover(s, cover_item, &name)];
            if unfinished > 0 && items.len() > 1 {
                layers = layers.push(container(ui::badge(unfinished.to_string())).padding(6));
            }
            let sub = if missing > 0 {
                format!("{} item{} · {missing} missing", items.len(), if items.len() == 1 { "" } else { "s" })
            } else if items.len() == 1 {
                kind_label(first.kind).to_owned()
            } else {
                format!("{} items", items.len())
            };
            let label = name.clone();
            let body = column![
                container(layers).height(Length::Fill).width(Length::Fill),
                ui::card_title(label),
                ui::muted(sub),
            ]
            .spacing(4);
            let sensor = sensor(button(body).on_press(Message::Local(Msg::Series(Some(name)))).padding(0).style(ui::ghost)).key(key);
            match cover_item {
                Some(_) => sensor.on_show(move |_| Message::WantCover(key)).anticipate(400).into(),
                None => sensor.into(),
            }
        });
    scrollable(container(grid(cards).fluid(170).spacing(14).height(grid::aspect_ratio(2, 3.9))).padding(16))
        .height(Length::Fill)
        .into()
}

/// A folder's cover: the chosen file's cover, or the plain placeholder.
fn folder_cover<'a>(s: &'a crate::app::Session, cover: Option<&LocalItem>, name: &str) -> Element<'a, Message> {
    match cover {
        Some(it) => cover_view(s.cover(CoverKey::Local(it.id)), name),
        None => folder_placeholder(name),
    }
}

/// The default folder cover: a plain folder shape with the folder's name, like a file manager.
fn folder_placeholder<'a>(name: &str) -> Element<'a, Message> {
    let shape = |_: &iced::Theme| container::Style {
        background: Some(ui::look().text_dim.scale_alpha(0.28).into()),
        border: iced::Border { radius: 6.0.into(), ..Default::default() },
        ..Default::default()
    };
    let folder = column![
        container(space()).width(34).height(12).style(shape),
        container(space()).width(84).height(58).style(shape),
    ]
    .spacing(0);
    container(
        column![folder, ui::text(name.to_owned()).size(14).color(ui::look().text_dim).align_x(Alignment::Center)]
            .spacing(14)
            .align_x(Alignment::Center)
            .padding(12),
    )
    .center(Length::Fill)
    .style(|_: &iced::Theme| container::Style {
        background: Some(ui::look().surface_hi.into()),
        border: iced::Border { radius: ui::look().cover_radius.into(), width: 1.0, color: ui::look().border },
        ..Default::default()
    })
    .into()
}

fn kind_label(k: Kind) -> &'static str {
    match k {
        Kind::Cbz => "CBZ",
        Kind::Folder => "Image folder",
        Kind::Cbr => "CBR",
        Kind::Cb7 => "CB7",
        Kind::Cbt => "CBT",
        Kind::Pdf => "PDF",
        Kind::Epub => "EPUB",
    }
}

/// "PDF · page 4 of 30", "EPUB · 35% read", "CBZ · finished", …
fn item_status(s: &crate::app::Session, it: &LocalItem) -> String {
    let mut sub = vec![kind_label(it.kind).to_owned()];
    if it.missing {
        sub.push("file missing".into());
    }
    if s.novel.as_ref().is_some_and(|n| n.item_id == it.id) {
        sub.push("open in the novel reader".into());
    }
    if it.finished {
        sub.push("finished".into());
    } else if let Some(pos) = (it.kind == Kind::Epub).then(|| s.store.novel_position(&it.fingerprint).ok().flatten()).flatten() {
        // Novels keep their place as an EPUB CFI; show how far through the book that is.
        sub.push(format!("{}% read", (pos.fraction * 100.0).round()));
    } else if it.last_page > 0 {
        sub.push(if it.pages > 0 { format!("page {} of {}", it.last_page + 1, it.pages) } else { format!("page {}", it.last_page + 1) });
    }
    sub.join("  ·  ")
}

/// An item's own cover, loaded when it scrolls into view.
fn item_cover<'a>(s: &'a crate::app::Session, it: &LocalItem) -> Element<'a, Message> {
    let key = CoverKey::Local(it.id);
    let mut layers = iced::widget::stack![cover_view(s.cover(key), &it.title)];
    if it.pages > 0 && it.last_page > 0 && !it.finished {
        let pct = (it.last_page + 1) as f32 / it.pages as f32;
        layers = layers.push(container(crate::screens::home::progress(pct)).height(Length::Fill).align_y(Alignment::End).padding(6));
    }
    sensor(layers).key(key).on_show(move |_| Message::WantCover(key)).anticipate(400).into()
}

/// "Use as folder cover", or a quiet label on the file that already is.
fn cover_button<'a>(series: &str, it: &LocalItem, is_cover: bool, label: &'static str) -> Element<'a, Message> {
    if is_cover {
        ui::muted("Folder cover").size(12).into()
    } else {
        button(ui::text(label).size(12))
            .on_press_maybe((!it.missing).then(|| Message::Local(Msg::SetCover(series.to_owned(), Some(it.fingerprint.clone())))))
            .style(ui::ghost)
            .into()
    }
}

fn series_view<'a>(state: &'a State, s: &'a crate::app::Session, series: &'a str) -> Element<'a, Message> {
    let groups = state.grouped();
    let refs = groups.get(series).cloned().unwrap_or_default();
    let chosen = state.covers.get(series).map(String::as_str);
    let cover_item = local::series_cover(&refs, chosen).cloned();
    let items: Vec<LocalItem> = refs.iter().map(|i| (*i).clone()).collect();
    // Every copy of the cover file counts as the cover (copies share a fingerprint).
    let cover_fp = cover_item.as_ref().map(|i| i.fingerprint.as_str());
    let header_cover: Element<'a, Message> = match &cover_item {
        Some(it) => {
            let key = CoverKey::Local(it.id);
            sensor(cover_view(s.cover(key), series)).key(key).on_show(move |_| Message::WantCover(key)).into()
        }
        None => folder_placeholder(series),
    };
    let cover = container(header_cover).width(170).height(250);
    let read = items.iter().filter(|i| i.finished).count();
    let view_chip = |label: &'static str, v: View| {
        button(ui::text(label).size(13)).on_press(Message::Local(Msg::View(v))).padding([5, 12]).style(ui::chip(state.view == v))
    };
    let mut actions = row![
        button(ui::text(if items.iter().any(|i| i.last_read > 0) { "Continue" } else { "Start reading" }).size(15))
            .on_press(Message::Local(Msg::Continue(series.to_owned())))
            .style(ui::primary),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    if chosen.is_some() {
        actions = actions.push(
            button(ui::text("Reset to default cover").size(13))
                .on_press(Message::Local(Msg::SetCover(series.to_owned(), None)))
                .style(ui::secondary),
        );
    }
    let header = row![
        cover,
        column![
            ui::text(series).size(26),
            ui::muted(format!("{} item{} · {read} finished", items.len(), if items.len() == 1 { "" } else { "s" })),
            actions,
            row![view_chip("List", View::List), view_chip("Grid", View::Grid)].spacing(6),
        ]
        .spacing(12),
    ]
    .spacing(24);

    let files: Element<'a, Message> = match state.view {
        View::List => {
            let mut list = column![].spacing(4);
            for it in &items {
                let id = it.id;
                let info = column![ui::text(it.title.clone()).size(15), ui::muted(item_status(s, it)), ui::muted(it.path.display().to_string())].spacing(2);
                let open = button(row![container(item_cover(s, it)).width(60).height(90), info].spacing(14).align_y(Alignment::Center))
                    .on_press(Message::Local(Msg::Read(id)))
                    .style(ui::ghost)
                    .width(Length::Fill);
                let mut line = row![open].spacing(8).align_y(Alignment::Center);
                if it.missing {
                    line = line.push(button(ui::text("Locate…").size(12)).on_press(Message::Local(Msg::Locate(id))).style(ui::secondary));
                }
                line = line
                    .push(cover_button(series, it, cover_fp == Some(it.fingerprint.as_str()), "Use as folder cover"))
                    .push(button(ui::text("Remove").size(12)).on_press(Message::Local(Msg::Remove(id))).style(ui::ghost));
                list = list.push(line);
            }
            list.into()
        }
        View::Grid => {
            let cards = items.iter().map(|it| {
                let id = it.id;
                let open = button(
                    column![
                        container(item_cover(s, it)).height(Length::Fill).width(Length::Fill),
                        ui::card_title(it.title.clone()),
                        ui::muted(item_status(s, it)).size(12).wrapping(text::Wrapping::None),
                    ]
                    .spacing(4),
                )
                .on_press(Message::Local(Msg::Read(id)))
                .padding(0)
                .style(ui::ghost)
                .height(Length::Fill);
                let tools = row![
                    cover_button(series, it, cover_fp == Some(it.fingerprint.as_str()), "Use as cover"),
                    space().width(Length::Fill),
                    button(ui::text("Remove").size(12)).on_press(Message::Local(Msg::Remove(id))).style(ui::ghost),
                ]
                .align_y(Alignment::Center);
                column![open, tools].spacing(2).into()
            });
            grid(cards).fluid(160).spacing(14).height(grid::aspect_ratio(2, 4.2)).into()
        }
    };
    column![
        container(button(ui::text("← All series")).on_press(Message::Local(Msg::Series(None))).style(ui::ghost)).padding([0, 12]),
        scrollable(column![header, files].spacing(18).padding([8, 28])).height(Length::Fill),
    ]
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_mode_round_trips() {
        assert_eq!(View::default(), View::List);
        for v in [View::List, View::Grid] {
            assert_eq!(View::from_key(v.key()), Some(v));
        }
        assert_eq!(View::from_key("grid"), Some(View::Grid));
        assert_eq!(View::from_key("tiles"), None);
    }
}
