//! Extensions and Extension Repos for the open Profile (each Profile has its own, ADR 0003).
//! Nothing installs or updates by itself: Extensions are code, so the person decides.

use std::collections::HashSet;

use iced::{
    Alignment, Element, Length, Task,
    widget::{button, column, container, pick_list, row, scrollable, space, text, text_input},
};
use inkreel_runner::Extension;

use crate::{
    app::{App, Message, Screen},
    ui,
};

#[derive(Default)]
pub struct State {
    pub extensions: Vec<Extension>,
    pub loading: bool,
    pub error: Option<String>,
    pub filter: String,
    pub lang: Option<String>,
    pub busy: HashSet<String>,
    pub repo_input: String,
    /// Source id → (package, Extension name), read from the Repos' indexes.
    pub source_pkgs: std::collections::HashMap<i64, (String, String)>,
}

#[derive(Clone, Debug)]
pub enum Msg {
    Refresh,
    Loaded(Result<Vec<Extension>, String>),
    Install(String),
    Uninstall(String),
    Update(String),
    UpdateAll,
    Done(Vec<String>, Result<Vec<inkreel_runner::SourceInfo>, String>),
    Filter(String),
    Lang(String),
    RepoInput(String),
    AddRepo,
    RepoAdded(String, Result<(), String>),
    RemoveRepo(String),
    UpdatesCounted(Result<usize, String>),
    RepoIndex(Result<Vec<inkreel_runner::RepoExtension>, String>),
    InstallNeeded,
}

const ALL_LANGS: &str = "All languages";

impl App {
    pub fn update_extensions(&mut self, msg: Msg) -> Task<Message> {
        let Some(s) = &mut self.session else { return Task::none() };
        if let Msg::UpdatesCounted(r) = &msg {
            if let Ok(n) = r {
                s.extension_updates = *n;
            }
            return Task::none();
        }
        let Screen::Extensions(state) = &mut self.screen else { return Task::none() };
        let runner = s.runner.clone();
        match msg {
            Msg::Refresh => {
                state.loading = true;
                state.error = None;
                let repos: Vec<String> = s.store.extension_repos().unwrap_or_default().into_iter().map(|r| r.0).collect();
                let list = Task::perform(
                    async move {
                        let c = runner.client().await?;
                        c.refresh_extensions().await.map_err(|e| e.to_string())
                    },
                    |r| Message::Extensions(Msg::Loaded(r)),
                );
                let index = Task::perform(
                    async move {
                        let mut all = Vec::new();
                        for url in repos {
                            match inkreel_runner::repo_extensions(&url).await {
                                Ok(mut e) => all.append(&mut e),
                                Err(e) => tracing::warn!("couldn't read Repo index {url}: {e}"),
                            }
                        }
                        Ok(all)
                    },
                    |r| Message::Extensions(Msg::RepoIndex(r)),
                );
                return Task::batch([list, index]);
            }
            Msg::Loaded(result) => {
                state.loading = false;
                match result {
                    Ok(mut list) => {
                        list.sort_by(|a, b| {
                            b.is_installed.cmp(&a.is_installed).then(b.has_update.cmp(&a.has_update)).then(a.name.cmp(&b.name))
                        });
                        s.extension_updates = list.iter().filter(|e| e.is_installed && e.has_update).count();
                        if state.lang.is_none() {
                            state.lang = Some("en".into());
                        }
                        state.extensions = list;
                    }
                    Err(e) => state.error = Some(e),
                }
            }
            Msg::Install(pkg) | Msg::Update(pkg) | Msg::Uninstall(pkg) if state.busy.contains(&pkg) => {}
            Msg::Install(pkg) => return change(state, runner, vec![pkg], Action::Install),
            Msg::Uninstall(pkg) => return change(state, runner, vec![pkg], Action::Uninstall),
            Msg::Update(pkg) => return change(state, runner, vec![pkg], Action::Update),
            Msg::UpdateAll => {
                let pkgs: Vec<String> =
                    state.extensions.iter().filter(|e| e.is_installed && e.has_update).map(|e| e.pkg_name.clone()).collect();
                if !pkgs.is_empty() {
                    return change(state, runner, pkgs, Action::Update);
                }
            }
            Msg::Done(pkgs, result) => {
                for p in &pkgs {
                    state.busy.remove(p);
                }
                match result {
                    Ok(sources) => {
                        for src in &sources {
                            let _ = s.store.set_source_name(src.id, &src.display_name);
                        }
                        s.sources = sources;
                    }
                    Err(e) => self.error(e),
                }
                return self.update_extensions(Msg::Refresh);
            }
            Msg::Filter(f) => state.filter = f,
            Msg::Lang(l) => state.lang = Some(l),
            Msg::RepoInput(v) => state.repo_input = v,
            Msg::AddRepo => {
                let url = state.repo_input.trim().to_owned();
                if url.is_empty() {
                    return Task::none();
                }
                let u = url.clone();
                return Task::perform(
                    async move {
                        let c = runner.client().await?;
                        c.add_repo(&u).await.map_err(|e| e.to_string())
                    },
                    move |r| Message::Extensions(Msg::RepoAdded(url.clone(), r)),
                );
            }
            Msg::RepoAdded(url, result) => match result {
                Ok(()) => {
                    let repo = tachibk::BackupExtensionRepo {
                        index_url: Some(url.clone()),
                        name: Some(repo_name(&url)),
                        ..Default::default()
                    };
                    let _ = s.store.add_extension_repo(&repo);
                    state.repo_input.clear();
                    return self.update_extensions(Msg::Refresh);
                }
                Err(e) => self.error(format!("Couldn't add that Repo: {e}")),
            },
            Msg::RemoveRepo(url) => {
                // The runner keeps the repo's listing until restarted; our list is what counts.
                let _ = s.store.remove_extension_repo(&url);
            }
            Msg::UpdatesCounted(_) => {}
            Msg::RepoIndex(Ok(list)) => {
                state.source_pkgs = list
                    .into_iter()
                    .flat_map(|e| e.source_ids.into_iter().map(move |id| (id, (e.pkg.clone(), e.name.clone()))))
                    .collect();
            }
            Msg::RepoIndex(Err(_)) => {}
            Msg::InstallNeeded => {
                let (needed, _) = needed(state, s);
                let pkgs: Vec<String> = needed.into_iter().map(|n| n.0).filter(|p| !state.busy.contains(p)).collect();
                if !pkgs.is_empty() {
                    return change(state, runner, pkgs, Action::Install);
                }
            }
        }
        Task::none()
    }
}

#[derive(Clone, Copy)]
enum Action {
    Install,
    Uninstall,
    Update,
}

fn change(
    state: &mut State,
    runner: crate::runner_handle::RunnerHandle,
    pkgs: Vec<String>,
    action: Action,
) -> Task<Message> {
    state.busy.extend(pkgs.iter().cloned());
    let ids = pkgs.clone();
    Task::perform(
        async move {
            let c = runner.client().await?;
            match action {
                Action::Install => {
                    for p in &ids {
                        c.install_extension(p).await.map_err(|e| e.to_string())?;
                    }
                }
                Action::Uninstall => {
                    for p in &ids {
                        c.uninstall_extension(p).await.map_err(|e| e.to_string())?;
                    }
                }
                Action::Update => c.update_extensions(&ids).await.map_err(|e| e.to_string())?,
            }
            c.sources().await.map_err(|e| e.to_string())
        },
        move |r| Message::Extensions(Msg::Done(pkgs.clone(), r)),
    )
}

fn repo_name(url: &str) -> String {
    // github.com/<owner>/... or raw.githubusercontent.com/<owner>/...
    let parts: Vec<&str> = url.split('/').collect();
    parts
        .iter()
        .position(|p| p.contains("github"))
        .and_then(|i| parts.get(i + 1))
        .map(|owner| {
            let mut c = owner.chars();
            c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
        })
        .unwrap_or_else(|| url.to_owned())
}

/// Extensions the Library needs but this Profile hasn't installed: (pkg, name, manga count),
/// plus how many Library manga use Sources that none of the Repos provide.
fn needed(state: &State, s: &crate::app::Session) -> (Vec<(String, String, usize)>, usize) {
    let installed: HashSet<i64> = s.sources.iter().map(|x| x.id).collect();
    let mut by_pkg: std::collections::BTreeMap<String, (String, usize)> = Default::default();
    let mut unknown = 0;
    for m in s.library.iter().filter(|m| !installed.contains(&m.source)) {
        match state.source_pkgs.get(&m.source) {
            Some((pkg, name)) => by_pkg.entry(pkg.clone()).or_insert((name.clone(), 0)).1 += 1,
            None => unknown += 1,
        }
    }
    let mut v: Vec<_> = by_pkg.into_iter().map(|(pkg, (name, n))| (pkg, name, n)).collect();
    v.sort_by(|a, b| b.2.cmp(&a.2));
    (v, unknown)
}

pub fn view<'a>(state: &'a State, s: &'a crate::app::Session) -> Element<'a, Message> {
    let repos = s.store.extension_repos().unwrap_or_default();
    let mut repo_col = column![ui::section_title("Extension Repos")].spacing(8);
    if repos.is_empty() {
        repo_col = repo_col.push(ui::muted("No Repos yet. Add one to see Extensions (only add Repos you trust)."));
    }
    for (url, name) in repos {
        repo_col = repo_col.push(
            row![
                text(name).size(15),
                ui::muted(url.clone()).width(Length::Fill),
                button(text("Remove").size(13)).on_press(Message::Extensions(Msg::RemoveRepo(url))).style(button::text),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        );
    }
    repo_col = repo_col.push(
        row![
            text_input("Repo URL (index.min.json)", &state.repo_input)
                .on_input(|v| Message::Extensions(Msg::RepoInput(v)))
                .on_submit(Message::Extensions(Msg::AddRepo)),
            button("Add Repo").on_press(Message::Extensions(Msg::AddRepo)).style(button::secondary),
        ]
        .spacing(8),
    );

    let mut langs: Vec<String> = state.extensions.iter().map(|e| e.lang.clone()).collect::<HashSet<_>>().into_iter().collect();
    langs.sort();
    langs.insert(0, ALL_LANGS.into());
    let updates = state.extensions.iter().filter(|e| e.is_installed && e.has_update).count();
    let toolbar = row![
        ui::section_title("Extensions"),
        space().width(Length::Fill),
        text_input("Search Extensions", &state.filter).on_input(|v| Message::Extensions(Msg::Filter(v))).width(240),
        pick_list(langs, state.lang.clone(), |l| Message::Extensions(Msg::Lang(l))).text_size(14),
        button(text(if updates > 0 { format!("Update all ({updates})") } else { "Update all".into() }).size(14))
            .on_press_maybe((updates > 0).then_some(Message::Extensions(Msg::UpdateAll)))
            .style(button::primary),
        button(text(if state.loading { "Refreshing…" } else { "Refresh" }).size(14))
            .on_press_maybe((!state.loading).then_some(Message::Extensions(Msg::Refresh)))
            .style(button::secondary),
    ]
    .spacing(10)
    .align_y(Alignment::Center);

    let f = state.filter.to_lowercase();
    let lang = state.lang.as_deref().filter(|l| *l != ALL_LANGS);
    let rows = state
        .extensions
        .iter()
        .filter(|e| f.is_empty() || e.name.to_lowercase().contains(&f))
        .filter(|e| e.is_installed || lang.is_none_or(|l| e.lang == l || e.lang == "all"))
        .take(300)
        .map(|e| ext_row(state, e));
    let mut list = column(rows).spacing(2);
    if let Some(err) = &state.error {
        list = list.push(text(format!("Couldn't load Extensions: {err}")).size(14));
    } else if state.extensions.is_empty() && !state.loading {
        list = list.push(ui::muted("No Extensions listed. Add an Extension Repo above."));
    }

    let mut page = column![ui::card(repo_col)].spacing(16);
    let (need, unknown) = needed(state, s);
    if !need.is_empty() || (unknown > 0 && !state.source_pkgs.is_empty()) {
        let total: usize = need.iter().map(|n| n.2).sum();
        let mut card = column![
            row![
                text(format!("Your Library needs {} Extension{}", need.len(), if need.len() == 1 { "" } else { "s" })).size(16),
                space().width(Length::Fill),
                button(text("Install all").size(14))
                    .on_press_maybe((!need.is_empty()).then_some(Message::Extensions(Msg::InstallNeeded)))
                    .style(button::primary),
            ]
            .align_y(Alignment::Center),
            ui::muted(format!("{total} manga in your Library can't be read or updated until their Extension is installed.")),
        ]
        .spacing(8);
        for (pkg, name, n) in need {
            let busy = state.busy.contains(&pkg);
            card = card.push(
                row![
                    text(name).size(14).width(Length::Fill),
                    ui::muted(format!("{n} manga")),
                    if busy {
                        Element::from(ui::muted("Installing…"))
                    } else {
                        button(text("Install").size(13)).on_press(Message::Extensions(Msg::Install(pkg))).style(button::secondary).into()
                    },
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            );
        }
        if unknown > 0 {
            card = card.push(ui::muted(format!(
                "{unknown} manga use Sources that none of your Repos provide. Add the Repo they came from."
            )));
        }
        page = page.push(ui::card(card));
    }
    scrollable(page.push(toolbar).push(list).padding(20)).height(Length::Fill).into()
}

fn ext_row<'a>(state: &'a State, e: &'a Extension) -> Element<'a, Message> {
    let busy = state.busy.contains(&e.pkg_name);
    let pkg = e.pkg_name.clone();
    let actions: Element<'a, Message> = if busy {
        ui::muted("Working…").into()
    } else if e.is_installed {
        let mut r = row![].spacing(6);
        if e.has_update {
            r = r.push(button(text("Update").size(13)).on_press(Message::Extensions(Msg::Update(pkg.clone()))).style(button::primary));
        }
        r.push(button(text("Uninstall").size(13)).on_press(Message::Extensions(Msg::Uninstall(pkg))).style(button::text)).into()
    } else {
        button(text("Install").size(13)).on_press(Message::Extensions(Msg::Install(pkg))).style(button::secondary).into()
    };
    let mut tags = vec![e.lang.to_uppercase(), format!("v{}", e.version_name)];
    if e.is_obsolete {
        tags.push("obsolete".into());
    }
    container(
        row![
            column![text(&e.name).size(15), ui::muted(tags.join(" · "))].spacing(2).width(Length::Fill),
            actions
        ]
        .align_y(Alignment::Center),
    )
    .padding([6, 4])
    .into()
}
