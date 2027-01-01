//! Extensions and Extension Repos for the open Profile (each Profile has its own, ADR 0003).
//! Nothing installs or updates by itself: Extensions are code, so the person decides.

use std::collections::HashSet;

use iced::{
    Alignment, Element, Length, Task,
    widget::{button, checkbox, column, container, pick_list, row, scrollable, space},
};
use inkreel_runner::Extension;

use crate::{
    app::{App, Message, REPO_WARNING, Screen},
    install_all::{self, Need, SourcePkgs, needed},
    screens::{
        browse::{self, LangChoice, lang_choices, lang_matches, lang_name, source_icon},
        source_settings,
    },
    ui,
};

#[derive(Default)]
pub struct State {
    pub extensions: Vec<Extension>,
    pub loading: bool,
    pub error: Option<String>,
    pub filter: String,
    pub busy: HashSet<String>,
    pub repo_input: String,
    /// "Add this Repo?" is showing for the address typed.
    pub asking_repo: bool,
    pub source_pkgs: SourcePkgs,
}

#[derive(Clone, Debug)]
pub enum Msg {
    Refresh,
    Loaded(Result<Vec<Extension>, String>),
    Install(String),
    Uninstall(String),
    Update(String),
    UpdateAll,
    /// Installs, updates or uninstalls finished in this Profile: their packages, and the Sources now.
    Done(i64, Vec<String>, Result<Vec<inkreel_runner::SourceInfo>, String>),
    Filter(String),
    Lang(LangChoice),
    ShowNsfw(bool),
    RepoInput(String),
    /// Ask about the address typed, then add it (or not).
    AddRepo,
    ConfirmRepo(bool),
    RepoAdded(String, Result<(), String>),
    RemoveRepo(String),
    UpdatesCounted(Result<usize, String>),
    RepoIndex(Result<Vec<inkreel_runner::RepoExtension>, String>),
    InstallNeeded,
    /// Open the settings of an installed Extension's Sources.
    Settings(String),
}

impl App {
    pub fn update_extensions(&mut self, msg: Msg) -> Task<Message> {
        if let (Msg::Settings(pkg), Some(s)) = (&msg, &self.session) {
            let list = source_settings::configurable(s, s.sources.iter().filter(|x| &x.pkg_name == pkg).map(|x| x.id));
            let Some(first) = list.first().copied() else { return Task::none() };
            return self.open_source_settings(list, first);
        }
        let Some(s) = &mut self.session else { return Task::none() };
        if let Msg::UpdatesCounted(r) = &msg {
            if let Ok(n) = r {
                s.extension_updates = *n;
            }
            return Task::none();
        }
        // Handled wherever the person is now: installs often finish after they've moved on.
        if let Msg::Done(profile, pkgs, result) = msg {
            // Another Profile's runner answered: its Sources aren't this Profile's.
            if profile != s.profile.id {
                return Task::none();
            }
            let check = match result {
                Ok(sources) => {
                    for src in &sources {
                        let _ = s.store.set_source_name(src.id, &src.display_name);
                    }
                    let before: HashSet<i64> = s.sources.iter().map(|x| x.id).collect();
                    let added: HashSet<i64> = sources.iter().map(|x| x.id).filter(|id| !before.contains(id)).collect();
                    s.set_sources(sources);
                    s.sources_loaded = true;
                    // Manga a newly installed Extension can check are checked right away.
                    let ids: HashSet<i64> =
                        s.extension_users.iter().filter(|m| added.contains(&m.source) && crate::update::checked(m)).map(|m| m.id).collect();
                    if ids.is_empty() { Task::none() } else { self.start_library_update_for(Some(ids)) }
                }
                Err(e) => {
                    self.error(e);
                    Task::none()
                }
            };
            let Screen::Extensions(state) = &mut self.screen else { return check };
            for p in &pkgs {
                state.busy.remove(p);
            }
            return Task::batch([check, self.update_extensions(Msg::Refresh)]);
        }
        let Screen::Extensions(state) = &mut self.screen else { return Task::none() };
        let (runner, profile) = (s.runner.clone(), s.profile.id);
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
                        s.remember_icons(list.iter().map(|e| e.icon_url.as_str()));
                        state.extensions = list;
                    }
                    Err(e) => state.error = Some(e),
                }
            }
            Msg::Install(pkg) | Msg::Update(pkg) | Msg::Uninstall(pkg) if is_busy(state, s, &pkg) => {}
            Msg::Install(pkg) => return change(state, runner, profile, vec![pkg], Action::Install),
            Msg::Uninstall(pkg) => return change(state, runner, profile, vec![pkg], Action::Uninstall),
            Msg::Update(pkg) => return change(state, runner, profile, vec![pkg], Action::Update),
            Msg::UpdateAll => {
                let pkgs: Vec<String> =
                    state.extensions.iter().filter(|e| e.is_installed && e.has_update).map(|e| e.pkg_name.clone()).collect();
                if !pkgs.is_empty() {
                    return change(state, runner, profile, pkgs, Action::Update);
                }
            }
            Msg::Done(..) => {}
            Msg::Filter(f) => state.filter = f,
            Msg::Lang(LangChoice(l)) => {
                let _ = s.store.set_setting(browse::LANG_KEY, &l);
                s.source_lang = l;
            }
            Msg::ShowNsfw(on) => {
                let _ = s.store.set_setting(browse::NSFW_KEY, if on { "1" } else { "0" });
                s.show_nsfw = on;
            }
            Msg::RepoInput(v) => {
                state.repo_input = v;
                state.asking_repo = false;
            }
            Msg::AddRepo => state.asking_repo = !state.repo_input.trim().is_empty(),
            Msg::ConfirmRepo(false) => state.asking_repo = false,
            Msg::ConfirmRepo(true) => {
                state.asking_repo = false;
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
            Msg::UpdatesCounted(_) | Msg::Settings(_) => {}
            Msg::RepoIndex(Ok(list)) => {
                state.source_pkgs = install_all::source_pkgs(list);
            }
            Msg::RepoIndex(Err(_)) => {}
            Msg::InstallNeeded => {
                let (need, _) = needed(&state.source_pkgs, &s.sources, &s.extension_users, &[]);
                return self.install_all(need);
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
    profile: i64,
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
        move |r| Message::Extensions(Msg::Done(profile, pkgs.clone(), r)),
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

pub fn view<'a>(state: &'a State, s: &'a crate::app::Session) -> Element<'a, Message> {
    let repos = s.store.extension_repos().unwrap_or_default();
    let mut repo_col = column![ui::section_title("Extension Repos")].spacing(8);
    if repos.is_empty() {
        repo_col = repo_col.push(ui::muted("No Repos yet. Add one to see Extensions (only add Repos you trust)."));
    }
    for (url, name) in repos {
        repo_col = repo_col.push(
            row![
                ui::text(name).size(15),
                ui::muted(url.clone()).width(Length::Fill),
                button(ui::text("Remove").size(13)).on_press(Message::Extensions(Msg::RemoveRepo(url))).style(ui::ghost),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        );
    }
    repo_col = repo_col.push(if state.asking_repo {
        row![
            column![ui::text(format!("Add the Extension Repo {}?", state.repo_input.trim())).size(15), ui::muted(REPO_WARNING)]
                .spacing(2)
                .width(Length::Fill),
            button(ui::text("Add")).on_press(Message::Extensions(Msg::ConfirmRepo(true))).style(ui::primary),
            button(ui::text("Cancel")).on_press(Message::Extensions(Msg::ConfirmRepo(false))).style(ui::secondary),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
    } else {
        row![
            ui::text_input("Repo URL (ends in index.pb or index.min.json)", &state.repo_input)
                .on_input(|v| Message::Extensions(Msg::RepoInput(v)))
                .on_submit(Message::Extensions(Msg::AddRepo)),
            button(ui::text("Add Repo")).on_press(Message::Extensions(Msg::AddRepo)).style(ui::secondary),
        ]
        .spacing(8)
    });

    let updates = state.extensions.iter().filter(|e| e.is_installed && e.has_update).count();
    let choices = lang_choices(state.extensions.iter().map(|e| e.lang.as_str()));
    let toolbar = row![
        ui::section_title("Extensions"),
        space().width(Length::Fill),
        ui::text_input("Search Extensions", &state.filter).on_input(|v| Message::Extensions(Msg::Filter(v))).width(240),
        checkbox(s.show_nsfw).font(ui::look().font).label("Show 18+").on_toggle(|v| Message::Extensions(Msg::ShowNsfw(v))).text_size(14),
        pick_list(choices, Some(LangChoice(s.source_lang.clone())), |l| Message::Extensions(Msg::Lang(l)))
            .style(ui::select).font(ui::look().font)
            .text_size(14),
        button(ui::text(if state.loading { "Refreshing…" } else { "Refresh" }).size(14))
            .on_press_maybe((!state.loading).then_some(Message::Extensions(Msg::Refresh)))
            .style(ui::secondary),
    ]
    .spacing(10)
    .align_y(Alignment::Center);

    let f = state.filter.to_lowercase();
    let matches = |e: &&Extension| f.is_empty() || e.name.to_lowercase().contains(&f);
    // Installed: everything you have, whatever the language, updates first.
    let installed: Vec<&Extension> = state.extensions.iter().filter(|e| e.is_installed).filter(matches).collect();
    let installed_head = row![
        ui::text(format!("Installed ({})", installed.len())).size(17).font(ui::look().semibold),
        space().width(Length::Fill),
        button(ui::text(if updates > 0 { format!("Update all ({updates})") } else { "All up to date".into() }).size(14))
            .on_press_maybe((updates > 0).then_some(Message::Extensions(Msg::UpdateAll)))
            .style(ui::primary),
    ]
    .align_y(Alignment::Center);
    let mut installed_list = column(installed.iter().map(|e| ext_row(state, s, e))).spacing(2);
    if installed.is_empty() && !state.loading {
        installed_list = installed_list.push(ui::muted(if f.is_empty() { "Nothing installed yet. Pick from the list below." } else { "No installed Extension matches." }));
    }

    // Available: what can be installed, in the chosen language.
    let available: Vec<&Extension> = state
        .extensions
        .iter()
        .filter(|e| !e.is_installed && lang_matches(&e.lang, &s.source_lang) && (s.show_nsfw || !e.is_nsfw))
        .filter(matches)
        .collect();
    let lang_label = if s.source_lang.is_empty() { "all languages".to_owned() } else { lang_name(&s.source_lang) };
    let available_head = row![
        ui::text(format!("Available to install ({})", available.len())).size(17).font(ui::look().semibold),
        ui::muted(format!("in {lang_label}")),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    let mut available_list = column(available.iter().take(300).map(|e| ext_row(state, s, e))).spacing(2);
    if let Some(err) = &state.error {
        available_list = available_list.push(ui::text(format!("Couldn't load Extensions: {err}")).size(14));
    } else if state.extensions.is_empty() && !state.loading {
        available_list = available_list.push(ui::muted("No Extensions listed. Add an Extension Repo below."));
    } else if available.len() > 300 {
        available_list = available_list.push(ui::muted(format!("…and {} more. Search to narrow it down.", available.len() - 300)));
    }

    let mut page = column![toolbar].spacing(16);
    let (need, unknown) = needed(&state.source_pkgs, &s.sources, &s.extension_users, &[]);
    if !need.is_empty() || (unknown > 0 && !state.source_pkgs.is_empty()) {
        let total: usize = need.iter().map(|n| n.manga).sum();
        let mut card = column![
            row![
                ui::text(format!("Your Library needs {} Extension{}", need.len(), if need.len() == 1 { "" } else { "s" })).size(16),
                space().width(Length::Fill),
                button(ui::text("Install all").size(14))
                    .on_press_maybe((!need.is_empty() && s.installing.is_none()).then_some(Message::Extensions(Msg::InstallNeeded)))
                    .style(ui::primary),
            ]
            .align_y(Alignment::Center),
            ui::muted(format!("{total} manga in your Library can't be read or updated until their Extension is installed.")),
        ]
        .spacing(8);
        for Need { pkg, name, manga: n } in need {
            let busy = is_busy(state, s, &pkg);
            card = card.push(
                row![
                    ui::text(name).size(14).width(Length::Fill),
                    ui::muted(format!("{n} manga")),
                    if busy {
                        Element::from(ui::muted("Installing…"))
                    } else {
                        button(ui::text("Install").size(13)).on_press(Message::Extensions(Msg::Install(pkg))).style(ui::secondary).into()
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
    page = page
        .push(ui::card(column![installed_head, installed_list].spacing(10)))
        .push(column![available_head, available_list].spacing(10).padding([0, 4]))
        .push(ui::card(repo_col));
    scrollable(page.padding(20)).height(Length::Fill).into()
}

/// Being installed, updated or removed.
fn is_busy(state: &State, s: &crate::app::Session, pkg: &str) -> bool {
    state.busy.contains(pkg) || s.installing.as_ref().is_some_and(|i| i.includes(pkg))
}

fn ext_row<'a>(state: &'a State, s: &'a crate::app::Session, e: &'a Extension) -> Element<'a, Message> {
    let busy = is_busy(state, s, &e.pkg_name);
    let pkg = e.pkg_name.clone();
    let actions: Element<'a, Message> = if busy {
        ui::muted("Working…").into()
    } else if e.is_installed {
        let mut r = row![].spacing(6);
        if e.has_update {
            r = r.push(button(ui::text("Update").size(13)).on_press(Message::Extensions(Msg::Update(pkg.clone()))).style(ui::primary));
        }
        if s.sources.iter().any(|x| x.pkg_name == e.pkg_name && x.is_configurable) {
            r = r.push(
                button(ui::text("⚙ Settings").size(13)).on_press(Message::Extensions(Msg::Settings(pkg.clone()))).style(ui::ghost),
            );
        }
        r.push(button(ui::text("Uninstall").size(13)).on_press(Message::Extensions(Msg::Uninstall(pkg))).style(ui::ghost)).into()
    } else {
        button(ui::text("Install").size(13)).on_press(Message::Extensions(Msg::Install(pkg))).style(ui::secondary).into()
    };
    let mut tags = vec![lang_name(&e.lang), format!("v{}", e.version_name)];
    if e.has_update {
        tags.push("update available".into());
    }
    if e.is_nsfw {
        tags.push("may be 18+".into());
    }
    if e.is_obsolete {
        tags.push("obsolete".into());
    }
    container(
        row![
            source_icon(s, &e.icon_url, &e.name, 36.0),
            column![ui::text(&e.name).size(15), ui::muted(tags.join(" · "))].spacing(2).width(Length::Fill),
            actions
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .padding([6, 4])
    .into()
}
