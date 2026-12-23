//! A Source's own settings (Mihon's per-source settings screen: MangaDex's languages and image
//! quality, a site's preferred mirror, …). The runner keeps them in this Profile's runner
//! directory, so every Profile has its own (ADR 0003) and they last across restarts.

use std::collections::HashMap;

use iced::{
    Alignment, Element, Length, Task,
    widget::{button, checkbox, column, container, pick_list, row, scrollable, space, toggler},
};
use inkreel_runner::{PrefChange, PrefKind, SourceInfo, SourcePreference};
use tachibk::{Preference, SourcePreferences};

use crate::{
    app::{App, Message, Screen, Session, Tab},
    screens::browse::{self, is_multi, lang_name, source_icon},
    ui,
};

pub struct State {
    /// The Sources this screen can switch between (an Extension's languages), and the open one.
    pub sources: Vec<i64>,
    pub source: i64,
    pub prefs: Vec<SourcePreference>,
    pub loading: bool,
    /// A change is on its way to the runner.
    pub saving: bool,
    pub error: Option<String>,
    /// Text settings being typed, by position (saved on Enter / Save).
    pub drafts: HashMap<usize, String>,
    /// Anything changed (Browse reloads its list when it gets back).
    pub changed: bool,
    pub from: Tab,
    pub back: Box<Screen>,
}

#[derive(Clone, Debug)]
pub enum Msg {
    /// A Source's settings, read or after a change (to the one at that position), for a Profile.
    Loaded { profile: i64, source: i64, set: Option<usize>, result: Result<Vec<SourcePreference>, String> },
    Pick(SourceChoice),
    Set(usize, PrefChange),
    Draft(usize, String),
    SaveText(usize),
    Back,
}

/// A Source in the language switcher.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceChoice(pub i64, pub String);

impl std::fmt::Display for SourceChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

/// An entry of a list setting.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    label: String,
    value: String,
}

impl std::fmt::Display for Entry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

/// The configurable Sources among `ids`, the chosen language first, then multi-language, then by name.
pub fn configurable(s: &Session, ids: impl IntoIterator<Item = i64>) -> Vec<i64> {
    let mut v: Vec<&SourceInfo> =
        ids.into_iter().filter_map(|id| s.sources.iter().find(|x| x.id == id)).filter(|x| x.is_configurable).collect();
    v.sort_by_key(|x| (x.lang != s.source_lang, !is_multi(&x.lang), lang_name(&x.lang)));
    v.dedup_by_key(|x| x.id);
    v.into_iter().map(|x| x.id).collect()
}

impl App {
    /// Open the settings of `start`, with `sources` (all configurable) offered as a switcher.
    pub fn open_source_settings(&mut self, sources: Vec<i64>, start: i64) -> Task<Message> {
        let Some(from) = self.current_tab() else { return Task::none() };
        let back = Box::new(std::mem::replace(&mut self.screen, Screen::Browse(Default::default())));
        self.screen = Screen::SourceSettings(State {
            sources,
            source: start,
            prefs: Vec::new(),
            loading: true,
            saving: false,
            error: None,
            drafts: HashMap::new(),
            changed: false,
            from,
            back,
        });
        self.load_source_settings(start)
    }

    fn load_source_settings(&self, source: i64) -> Task<Message> {
        let Some(s) = &self.session else { return Task::none() };
        let (runner, profile) = (s.runner.clone(), s.profile.id);
        Task::perform(
            async move {
                let c = runner.client().await?;
                c.source_preferences(source).await.map_err(|e| e.to_string())
            },
            move |result| Message::SourceSettings(Msg::Loaded { profile, source, set: None, result }),
        )
    }

    pub fn update_source_settings(&mut self, msg: Msg) -> Task<Message> {
        // Also when the person has left the settings before the answer came.
        if let (Msg::Loaded { profile, source, set, result: Ok(prefs) }, Some(s)) = (&msg, &self.session)
            && *profile == s.profile.id
        {
            keep_for_backup(s, *source, *set, prefs);
        }
        let (Screen::SourceSettings(state), Some(s)) = (&mut self.screen, &self.session) else { return Task::none() };
        match msg {
            Msg::Loaded { profile, source, result, .. } => {
                if source != state.source || profile != s.profile.id {
                    return Task::none();
                }
                state.loading = false;
                state.saving = false;
                match result {
                    Ok(prefs) => {
                        state.prefs = prefs;
                        state.error = None;
                    }
                    Err(e) => state.error = Some(e),
                }
            }
            Msg::Pick(SourceChoice(id, _)) => {
                if id != state.source {
                    state.source = id;
                    state.prefs.clear();
                    state.drafts.clear();
                    state.loading = true;
                    return self.load_source_settings(id);
                }
            }
            Msg::Draft(pos, v) => {
                state.drafts.insert(pos, v);
            }
            Msg::SaveText(pos) => {
                if let Some(v) = state.drafts.remove(&pos) {
                    return self.update_source_settings(Msg::Set(pos, PrefChange::Text(v)));
                }
            }
            Msg::Set(pos, change) => {
                if state.saving {
                    return Task::none();
                }
                state.saving = true;
                state.changed = true;
                // Show the new value straight away; the runner's answer replaces it.
                if let Some(p) = state.prefs.iter_mut().find(|p| p.position == pos) {
                    apply(&mut p.kind, &change);
                }
                let (runner, source, profile) = (s.runner.clone(), state.source, s.profile.id);
                return Task::perform(
                    async move {
                        let c = runner.client().await?;
                        c.set_source_preference(source, pos, &change).await.map_err(|e| e.to_string())
                    },
                    move |result| Message::SourceSettings(Msg::Loaded { profile, source, set: Some(pos), result }),
                );
            }
            Msg::Back => {
                let changed = state.changed;
                let back = std::mem::replace(&mut state.back, Box::new(Screen::Browse(Default::default())));
                self.screen = *back;
                // A Source's list can depend on its settings (languages, content rating…).
                if changed && matches!(&self.screen, Screen::Browse(b) if b.source.is_some()) {
                    return self.update_browse(browse::Msg::Reload);
                }
            }
        }
        Task::none()
    }
}

/// Keep the settings chosen here (in the runner's file, or `set` just now) for the next Backup.
/// A Source's settings page is where their types are known; a Backup needs those.
fn keep_for_backup(s: &Session, source: i64, set: Option<usize>, prefs: &[SourcePreference]) {
    let chosen = inkreel_runner::saved_setting_keys(&s.store.runner_dir(), source);
    let prefs = prefs
        .iter()
        .filter_map(|p| {
            let key = p.key.as_ref().filter(|k| set == Some(p.position) || chosen.contains(*k))?;
            Some(Preference { key: key.clone(), value: p.phone_value()? })
        })
        .collect();
    if let Err(e) = s.store.merge_source_prefs(&[SourcePreferences { source_key: format!("source_{source}"), prefs }]) {
        tracing::warn!("couldn't keep a Source's settings for the next Backup: {e}");
    }
}

fn apply(kind: &mut PrefKind, change: &PrefChange) {
    match (kind, change) {
        (PrefKind::Switch(v), PrefChange::Switch(n)) | (PrefKind::CheckBox(v), PrefChange::CheckBox(n)) => *v = *n,
        (PrefKind::Text { value, .. }, PrefChange::Text(n)) => *value = n.clone(),
        (PrefKind::List { value, .. }, PrefChange::List(n)) => *value = Some(n.clone()),
        (PrefKind::MultiSelect { value, .. }, PrefChange::MultiSelect(n)) => *value = n.clone(),
        _ => {}
    }
}

pub fn view<'a>(state: &'a State, s: &'a Session) -> Element<'a, Message> {
    let src = s.sources.iter().find(|x| x.id == state.source);
    let name = src.map(|x| x.name.as_str()).unwrap_or("Source");
    let mut toolbar = row![
        button(ui::text("← Back")).on_press(Message::SourceSettings(Msg::Back)).style(ui::ghost),
        src.map_or_else(|| Element::from(space().width(0)), |x| source_icon(s, &x.icon_url, &x.name, 30.0)),
        ui::text(format!("{name} settings")).size(20).font(ui::look().semibold),
        space().width(Length::Fill),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    if state.sources.len() > 1 {
        let label = |id: i64| {
            let lang = s.sources.iter().find(|x| x.id == id).map(|x| lang_name(&x.lang)).unwrap_or_default();
            SourceChoice(id, lang)
        };
        let choices: Vec<SourceChoice> = state.sources.iter().map(|id| label(*id)).collect();
        toolbar = toolbar.push(ui::muted("Language"));
        toolbar = toolbar.push(
            pick_list(choices, Some(label(state.source)), |c| Message::SourceSettings(Msg::Pick(c)))
                .style(ui::select).font(ui::look().font)
                .text_size(14),
        );
    } else if let Some(x) = src {
        toolbar = toolbar.push(ui::muted(lang_name(&x.lang)));
    }

    let body: Element<'a, Message> = if let Some(e) = &state.error {
        ui::empty_state("Couldn't load these settings", e)
    } else if state.loading {
        ui::empty_state("Loading…", "")
    } else if state.prefs.iter().all(|p| !p.visible) {
        ui::empty_state("No settings", "This Source has nothing to set.")
    } else {
        let rows = state.prefs.iter().filter(|p| p.visible).map(|p| pref_row(state, p));
        let list = column(rows).spacing(4);
        scrollable(
            column![
                ui::muted("These settings belong to this Profile. Each language of a Source has its own."),
                ui::card(list).width(Length::Fill),
            ]
            .spacing(12)
            .padding([8, 20])
            .max_width(900),
        )
        .id(scroll_id())
        .height(Length::Fill)
        .into()
    };
    column![container(toolbar).padding([10, 16]), body].into()
}

/// The settings list (the autopilot scrolls it for screenshots).
pub fn scroll_id() -> iced::widget::Id {
    iced::widget::Id::new("source-settings")
}

fn pref_row<'a>(state: &'a State, p: &'a SourcePreference) -> Element<'a, Message> {
    let pos = p.position;
    let live = p.enabled && !state.saving;
    let title = ui::text(&p.title).size(15).color(if p.enabled { ui::look().text } else { ui::look().text_dim });
    let mut label = column![title].spacing(3).width(Length::Fill);
    if let Some(sum) = p.summary_text() {
        label = label.push(ui::muted(sum));
    }
    let set = move |c: PrefChange| Message::SourceSettings(Msg::Set(pos, c));
    let content: Element<'a, Message> = match &p.kind {
        PrefKind::Switch(v) => row![
            label,
            toggler(*v).on_toggle_maybe(live.then_some(move |b| set(PrefChange::Switch(b)))).size(22)
        ]
        .spacing(16)
        .align_y(Alignment::Center)
        .into(),
        PrefKind::CheckBox(v) => row![
            label,
            checkbox(*v).on_toggle_maybe(live.then_some(move |b| set(PrefChange::CheckBox(b))))
        ]
        .spacing(16)
        .align_y(Alignment::Center)
        .into(),
        PrefKind::List { value, entries, values } => {
            let options: Vec<Entry> =
                entries.iter().zip(values).map(|(l, v)| Entry { label: l.clone(), value: v.clone() }).collect();
            let selected = options.iter().find(|e| Some(&e.value) == value.as_ref()).cloned();
            if !p.enabled {
                let shown = selected.map(|e| e.label).unwrap_or_default();
                return container(row![label, ui::muted(shown)].spacing(16).align_y(Alignment::Center)).padding([10, 4]).into();
            }
            // pick_list has no disabled state; a pick while saving is ignored by `Msg::Set`.
            let pl = pick_list(options, selected, move |e: Entry| set(PrefChange::List(e.value)))
                .placeholder("Choose…")
                .style(ui::select).font(ui::look().font)
                .text_size(14);
            row![label, pl].spacing(16).align_y(Alignment::Center).into()
        }
        PrefKind::MultiSelect { value, entries, values } => {
            let chips = entries.iter().zip(values).map(|(l, v)| {
                let on = value.contains(v);
                let mut next: Vec<String> = value.iter().filter(|x| *x != v).cloned().collect();
                if !on {
                    // Keep the Source's own order.
                    next.push(v.clone());
                    next.sort_by_key(|x| values.iter().position(|y| y == x));
                }
                Element::from(
                    button(ui::text(if on { format!("✓ {l}") } else { l.clone() }).size(13))
                        .on_press_maybe(live.then(|| set(PrefChange::MultiSelect(next))))
                        .padding([4, 12])
                        .style(ui::chip(on)),
                )
            });
            column![label, row(chips).spacing(6).wrap().vertical_spacing(6)].spacing(8).into()
        }
        PrefKind::Text { value, dialog_message, .. } => {
            let draft = state.drafts.get(&pos);
            let shown = draft.unwrap_or(value);
            let dirty = draft.is_some_and(|d| d != value);
            if let Some(m) = dialog_message.as_deref().filter(|m| Some(*m) != p.summary.as_deref()) {
                label = label.push(ui::muted(m));
            }
            let mut input = ui::text_input(&p.title, shown);
            if live {
                input = input
                    .on_input(move |v| Message::SourceSettings(Msg::Draft(pos, v)))
                    .on_submit(Message::SourceSettings(Msg::SaveText(pos)));
            }
            column![
                label,
                row![
                    input,
                    button(ui::text("Save").size(13))
                        .on_press_maybe((live && dirty).then_some(Message::SourceSettings(Msg::SaveText(pos))))
                        .style(ui::secondary),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            ]
            .spacing(8)
            .into()
        }
    };
    container(content).padding([10, 4]).into()
}
