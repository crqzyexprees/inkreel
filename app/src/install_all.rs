//! One click to install every Extension the Library needs: offered after a Restore, and used by
//! the Extensions tab's "Install all".

use std::collections::{HashMap, HashSet, VecDeque};

use iced::{
    Alignment, Element, Length, Task, Theme,
    widget::{button, column, container, row, space},
};
use inkreel_core::LibraryEntry;
use inkreel_runner::{Extension, RepoExtension, SourceInfo};

use crate::{
    app::{App, Message, Session},
    screens::extensions,
    ui,
};

/// An Extension to install.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Need {
    pub pkg: String,
    pub name: String,
    /// Library manga that need it.
    pub manga: usize,
}

/// Source id → (package, Extension name), as the Repos' indexes say.
pub type SourcePkgs = HashMap<i64, (String, String)>;

pub fn source_pkgs(list: Vec<RepoExtension>) -> SourcePkgs {
    list.into_iter().flat_map(|e| e.source_ids.into_iter().map(move |id| (id, (e.pkg.clone(), e.name.clone())))).collect()
}

/// Library manga whose Source isn't installed here.
pub fn uninstalled(library: &[LibraryEntry], installed: &HashSet<i64>) -> usize {
    // A merged manga (Source 6969) has no Extension: its Sources are counted as themselves.
    library.iter().filter(|m| m.favorite && m.source != inkreel_core::MERGED_SOURCE && !installed.contains(&m.source)).count()
}

/// The same over `Session::extension_users`: every one of those is read from, in the Library
/// or not (a merged manga's Source may not be).
pub fn users_uninstalled(users: &[LibraryEntry], installed: &HashSet<i64>) -> usize {
    users.iter().filter(|m| m.source != inkreel_core::MERGED_SOURCE && !installed.contains(&m.source)).count()
}

/// Extensions not installed yet that the Library's manga need, most manga first, then those of
/// the `phone`'s other Sources; and how many Library manga use Sources none of the Repos have.
pub fn needed(pkgs: &SourcePkgs, sources: &[SourceInfo], library: &[LibraryEntry], phone: &[i64]) -> (Vec<Need>, usize) {
    let installed: HashSet<i64> = sources.iter().map(|x| x.id).collect();
    let mut by_pkg: HashMap<&str, Need> = HashMap::new();
    let mut unknown = 0;
    let wanted = library.iter().map(|m| (m.source, 1)).chain(phone.iter().map(|id| (*id, 0))).filter(|(id, _)| *id != inkreel_core::MERGED_SOURCE);
    for (source, manga) in wanted.filter(|(id, _)| !installed.contains(id)) {
        match pkgs.get(&source) {
            Some((pkg, name)) => {
                by_pkg.entry(pkg).or_insert_with(|| Need { pkg: pkg.clone(), name: name.clone(), manga: 0 }).manga += manga;
            }
            None => unknown += manga,
        }
    }
    let mut need: Vec<Need> = by_pkg.into_values().collect();
    need.sort_by(|a, b| b.manga.cmp(&a.manga).then_with(|| a.name.cmp(&b.name)));
    (need, unknown)
}

/// After a Restore, until answered.
#[derive(Default)]
pub struct Offer {
    /// Sources the Backup has settings for: their Extensions were installed on the phone.
    phone: Vec<i64>,
    /// Asking the Repos what they have.
    checking: bool,
    found: Option<(Vec<Need>, usize)>,
}

impl Offer {
    pub fn new(phone: Vec<i64>) -> Self {
        Self { phone, ..Default::default() }
    }

    /// Leave out what was installed meanwhile, by hand. False once nothing is left to offer.
    pub fn still_needed(&mut self, sources: &[SourceInfo]) -> bool {
        let Some((need, _)) = &mut self.found else { return true };
        need.retain(|n| !sources.iter().any(|x| x.pkg_name == n.pkg));
        !need.is_empty()
    }

    /// Showing (for the autopilot).
    pub fn ready(&self) -> bool {
        self.found.is_some()
    }
}

/// Extensions being installed, one after the other.
pub struct Installing {
    queue: VecDeque<Need>,
    total: usize,
    done: Vec<String>,
    failed: Vec<(String, String)>,
}

impl Installing {
    fn new(need: Vec<Need>) -> Self {
        Self { total: need.len(), queue: need.into(), done: Vec::new(), failed: Vec::new() }
    }

    pub fn includes(&self, pkg: &str) -> bool {
        self.queue.iter().any(|n| n.pkg == pkg)
    }

    /// The one being installed is finished (an answer for any other is ignored).
    fn finish(&mut self, pkg: &str, result: Result<(), String>) -> bool {
        if self.queue.front().is_none_or(|n| n.pkg != pkg) {
            return false;
        }
        let Some(n) = self.queue.pop_front() else { return false };
        match result {
            Ok(()) => self.done.push(n.pkg),
            Err(e) => self.failed.push((n.name, e)),
        }
        true
    }

    /// Finish the one being installed, and no more.
    fn stop(&mut self) {
        self.queue.truncate(1);
    }

    fn summary(&self) -> String {
        let n = self.done.len();
        let installed = format!("{n} Extension{} installed", if n == 1 { "" } else { "s" });
        match self.failed.as_slice() {
            [] => installed,
            [(name, e)] => format!("{installed}. Couldn't install {name}: {e}"),
            [.., (_, e)] => {
                let names: Vec<&str> = self.failed.iter().map(|(n, _)| n.as_str()).collect();
                format!("{installed}. Couldn't install {}: {} (last error: {e})", names.len(), short_list(&names))
            }
        }
    }
}

/// "A, B, C and 4 more"
fn short_list(names: &[&str]) -> String {
    match names.len() {
        0..=4 => names.join(", "),
        n => format!("{} and {} more", names[..3].join(", "), n - 3),
    }
}

#[derive(Clone, Debug)]
pub enum Msg {
    /// What the runner lists and what the Repos' indexes say, for this Profile.
    Found(i64, Result<(Vec<Extension>, Vec<RepoExtension>), String>),
    Install,
    Later,
    Installed(i64, String, Result<(), String>),
    Stop,
}

impl App {
    /// A sync took changes into the open Profile: the Library and Home show them, and manga
    /// from Sources not installed here bring the offer, as after a Restore.
    pub fn sync_took_changes(&mut self) -> Task<Message> {
        let Some(s) = &mut self.session else { return Task::none() };
        let installed: HashSet<i64> = s.sources.iter().map(|x| x.id).collect();
        let before = users_uninstalled(&s.extension_users, &installed);
        s.reload_library();
        // A merged manga whose Info Source changed elsewhere has its cover fetched again.
        for m in s.library_all.iter().filter(|m| m.source == inkreel_core::MERGED_SOURCE) {
            if !s.store.covers_dir().join(format!("{}.jpg", m.id)).is_file() {
                s.covers.remove(&crate::app::CoverKey::Manga(m.id));
            }
        }
        if users_uninstalled(&s.extension_users, &installed) > before && s.install_offer.is_none() {
            s.install_offer = Some(Offer::new(vec![]));
        }
        if let crate::app::Screen::Home(_) = self.screen {
            self.screen = crate::app::Screen::Home(crate::screens::home::State::load(&s.store, &s.library));
        }
        self.check_install_offer()
    }

    /// Work out what a restored Library needs, once its Repos are answered and the runner is up.
    pub fn check_install_offer(&mut self) -> Task<Message> {
        let Some(s) = &mut self.session else { return Task::none() };
        let Some(offer) = &mut s.install_offer else { return Task::none() };
        if offer.checking || offer.found.is_some() || !s.pending_repos.is_empty() || !s.sources_loaded {
            return Task::none();
        }
        let repos: Vec<String> = s.store.extension_repos().unwrap_or_default().into_iter().map(|r| r.0).collect();
        if repos.is_empty() {
            // Nowhere to install from. The Library says how many manga that leaves out.
            s.install_offer = None;
            return Task::none();
        }
        offer.checking = true;
        let (runner, profile) = (s.runner.clone(), s.profile.id);
        Task::perform(
            async move {
                let c = runner.client().await?;
                let mut index = Vec::new();
                for url in &repos {
                    // The runner may not have been told about a Repo added just now.
                    if let Err(e) = c.add_repo(url).await {
                        tracing::warn!("couldn't add Repo {url} to the runner: {e}");
                    }
                    match inkreel_runner::repo_extensions(url).await {
                        Ok(mut e) => index.append(&mut e),
                        Err(e) => tracing::warn!("couldn't read Repo index {url}: {e}"),
                    }
                }
                Ok((c.refresh_extensions().await.map_err(|e| e.to_string())?, index))
            },
            move |r| Message::InstallAll(Msg::Found(profile, r)),
        )
    }

    pub fn update_install_all(&mut self, msg: Msg) -> Task<Message> {
        let Some(s) = &mut self.session else { return Task::none() };
        match msg {
            Msg::Found(profile, result) => {
                if profile != s.profile.id {
                    return Task::none();
                }
                let Some(offer) = &mut s.install_offer else { return Task::none() };
                offer.checking = false;
                match result {
                    Ok((listed, index)) => {
                        let (mut need, unknown) = needed(&source_pkgs(index), &s.sources, &s.extension_users, &offer.phone);
                        need.retain(|n| listed.iter().any(|e| e.pkg_name == n.pkg && !e.is_installed));
                        if need.is_empty() {
                            s.install_offer = None;
                        } else {
                            offer.found = Some((need, unknown));
                        }
                    }
                    Err(e) => {
                        s.install_offer = None;
                        self.error(format!("Couldn't look up the Extensions your Library needs: {e}"));
                    }
                }
                Task::none()
            }
            Msg::Install => {
                let Some((need, _)) = s.install_offer.take().and_then(|o| o.found) else { return Task::none() };
                self.install_all(need)
            }
            Msg::Later => {
                s.install_offer = None;
                Task::none()
            }
            Msg::Stop => {
                if let Some(i) = &mut s.installing {
                    i.stop();
                }
                Task::none()
            }
            Msg::Installed(profile, pkg, result) => {
                let Some(i) = s.installing.as_mut().filter(|_| profile == s.profile.id) else { return Task::none() };
                if let Err(e) = &result {
                    tracing::warn!("couldn't install {pkg}: {e}");
                }
                if i.finish(&pkg, result) { self.install_next() } else { Task::none() }
            }
        }
    }

    /// Install these one after the other. One that fails doesn't stop the rest.
    pub fn install_all(&mut self, mut need: Vec<Need>) -> Task<Message> {
        // Not twice at once: one may be installing from the Extensions tab already.
        if let crate::app::Screen::Extensions(state) = &self.screen {
            need.retain(|n| !state.busy.contains(&n.pkg));
        }
        let Some(s) = &mut self.session else { return Task::none() };
        if need.is_empty() || s.installing.is_some() {
            return Task::none();
        }
        s.installing = Some(Installing::new(need));
        self.install_next()
    }

    fn install_next(&mut self) -> Task<Message> {
        let Some(s) = &mut self.session else { return Task::none() };
        let (runner, profile) = (s.runner.clone(), s.profile.id);
        let Some(i) = &s.installing else { return Task::none() };
        if let Some(next) = i.queue.front() {
            let pkg = next.pkg.clone();
            let id = pkg.clone();
            return Task::perform(
                async move {
                    let c = runner.client().await?;
                    c.install_extension(&id).await.map_err(|e| e.to_string())
                },
                move |r| Message::InstallAll(Msg::Installed(profile, pkg.clone(), r)),
            );
        }
        let Some(done) = s.installing.take() else { return Task::none() };
        let summary = done.summary();
        if done.failed.is_empty() { self.toast(summary) } else { self.error(summary) }
        // Their Sources, and a check of the manga that can be checked now.
        Task::perform(
            async move {
                let c = runner.client().await?;
                c.sources().await.map_err(|e| e.to_string())
            },
            move |r| Message::Extensions(extensions::Msg::Done(profile, done.done.clone(), r)),
        )
    }
}

/// The bar under the tabs: the offer, or how far installing is.
pub fn bar(s: &Session) -> Element<'_, Message> {
    let title = |t: String| ui::text(t).size(15);
    let plural = |n: usize| if n == 1 { "" } else { "s" };
    let content = if let Some(i) = &s.installing {
        let now = i.queue.front().map(|n| n.name.as_str()).unwrap_or_default();
        let at = (i.done.len() + i.failed.len() + 1).min(i.total);
        let stop = (i.queue.len() > 1).then(|| button(ui::text("Stop")).on_press(Message::InstallAll(Msg::Stop)).style(ui::secondary));
        row![column![title(format!("Installing Extension {at} of {}", i.total)), ui::muted(now)].spacing(2).width(Length::Fill), stop]
    } else if let Some(Offer { found: Some((need, unknown)), .. }) = &s.install_offer {
        let names: Vec<&str> = need.iter().map(|n| n.name.as_str()).collect();
        let mut about = short_list(&names);
        if *unknown > 0 {
            about.push_str(&format!(" · {unknown} manga use Sources none of your Repos have"));
        }
        row![
            column![title(format!("Your Library needs {} Extension{}", need.len(), plural(need.len()))), ui::muted(about)]
                .spacing(2)
                .width(Length::Fill),
            button(ui::text("Install all")).on_press(Message::InstallAll(Msg::Install)).style(ui::primary),
            button(ui::text("Not now")).on_press(Message::InstallAll(Msg::Later)).style(ui::secondary),
        ]
    } else if s.install_offer.as_ref().is_some_and(|o| o.checking) {
        row![ui::muted("Looking for the Extensions your Library needs…")]
    } else {
        return space().height(0).into();
    };
    prompt_bar(content.spacing(10).align_y(Alignment::Center))
}

/// A question or notice across the window, under the tabs.
pub fn prompt_bar<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content)
        .padding([10, 16])
        .width(Length::Fill)
        .style(|theme: &Theme| container::Style {
            background: Some(theme.extended_palette().primary.weak.color.scale_alpha(0.25).into()),
            ..Default::default()
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn need(name: &str, manga: usize) -> Need {
        Need { pkg: format!("pkg.{name}"), name: name.into(), manga }
    }

    /// A sync that brings manga from Sources not installed here brings the Install offer.
    #[test]
    fn library_manga_whose_source_isnt_installed() {
        let manga = |source, favorite| LibraryEntry { source, favorite, ..Default::default() };
        let library = [manga(1, true), manga(2, true), manga(2, true), manga(3, false)];
        assert_eq!(uninstalled(&library, &HashSet::from([2])), 1);
        assert_eq!(uninstalled(&library, &HashSet::new()), 3);
    }

    #[test]
    fn what_a_restored_library_needs() {
        let ext = |name: &str, ids: &[i64]| RepoExtension { pkg: format!("pkg.{name}"), name: name.into(), source_ids: ids.to_vec(), ..Default::default() };
        let pkgs = source_pkgs(vec![ext("Dex", &[1, 2]), ext("Bato", &[3]), ext("Komga", &[4]), ext("Unused", &[5])]);
        let manga = |source| LibraryEntry { source, ..Default::default() };
        let library = [3, 1, 2, 1, 99].map(manga);
        // Two languages of one Extension count together; Komga is only known from its settings;
        // a phone Source no Repo has isn't about any manga here.
        assert_eq!(
            needed(&pkgs, &[], &library, &[4, 1, 98]),
            (vec![need("Dex", 3), need("Bato", 1), need("Komga", 0)], 1)
        );
        assert_eq!(needed(&pkgs, &[], &library, &[]), (vec![need("Dex", 3), need("Bato", 1)], 1));
        assert_eq!(needed(&SourcePkgs::new(), &[], &[], &[4]), (vec![], 0));
    }

    #[test]
    fn one_failure_does_not_stop_the_rest() {
        let mut i = Installing::new(vec![need("A", 1), need("B", 1), need("C", 1)]);
        assert!(i.finish("pkg.A", Ok(())));
        assert!(!i.finish("pkg.A", Ok(())), "not being installed any more");
        assert!(i.finish("pkg.B", Err("no network".into())));
        assert!(i.includes("pkg.C") && !i.includes("pkg.B"));
        assert!(i.finish("pkg.C", Ok(())));
        assert_eq!((i.queue.len(), i.done.as_slice()), (0, ["pkg.A".to_owned(), "pkg.C".to_owned()].as_slice()));
        assert_eq!(i.summary(), "2 Extensions installed. Couldn't install B: no network");
    }

    #[test]
    fn stopping_finishes_the_current_one() {
        let mut i = Installing::new(vec![need("A", 1), need("B", 1)]);
        i.stop();
        assert!(i.finish("pkg.A", Ok(())));
        assert!(i.queue.is_empty());
        assert_eq!(i.summary(), "1 Extension installed");
    }

    #[test]
    fn long_lists_are_cut_short() {
        assert_eq!(short_list(&["A", "B"]), "A, B");
        assert_eq!(short_list(&["A", "B", "C", "D", "E"]), "A, B, C and 2 more");
    }
}
