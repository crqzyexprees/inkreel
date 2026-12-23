//! A Source's settings (Mihon's per-source preference screen) and its Browse filters.
//!
//! Settings are stored by the runner in the open Profile's runner directory
//! (`settings/source_<id>.xml`), so each Profile has its own and they survive a restart.
//! Filters are not stored anywhere: Inkreel keeps their state and sends it with each request.

use serde::Deserialize;
use serde_json::{Value, json};
use tachibk::PrefValue;

use crate::{
    Result,
    api::{Client, MANGA_FIELDS, MangaPage, RunnerManga},
};

// ---- settings ---------------------------------------------------------------------------------

/// One entry of a Source's settings screen.
#[derive(Clone, Debug, PartialEq)]
pub struct SourcePreference {
    /// Where it sits in the Source's list; changes are addressed by position.
    pub position: usize,
    pub key: Option<String>,
    pub title: String,
    pub summary: Option<String>,
    pub visible: bool,
    pub enabled: bool,
    pub kind: PrefKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PrefKind {
    Switch(bool),
    CheckBox(bool),
    Text { value: String, dialog_title: Option<String>, dialog_message: Option<String> },
    /// One of `values`, shown to people as the matching `entries`.
    List { value: Option<String>, entries: Vec<String>, values: Vec<String> },
    /// Any of `values`, shown as the matching `entries`.
    MultiSelect { value: Vec<String>, entries: Vec<String>, values: Vec<String> },
}

/// A new value for a [`SourcePreference`].
#[derive(Clone, Debug, PartialEq)]
pub enum PrefChange {
    Switch(bool),
    CheckBox(bool),
    Text(String),
    List(String),
    MultiSelect(Vec<String>),
}

impl SourcePreference {
    /// Its value as Android stores it, for a Backup.
    pub fn phone_value(&self) -> Option<PrefValue> {
        Some(match &self.kind {
            PrefKind::Switch(v) | PrefKind::CheckBox(v) => PrefValue::Bool(*v),
            PrefKind::Text { value, .. } => PrefValue::String(value.clone()),
            PrefKind::List { value, .. } => PrefValue::String(value.clone()?),
            PrefKind::MultiSelect { value, .. } => PrefValue::StringSet(value.clone()),
        })
    }

    /// The summary as Android shows it: a list's `%s` becomes the chosen entry.
    pub fn summary_text(&self) -> Option<String> {
        let s = self.summary.as_deref()?.trim();
        let s = match &self.kind {
            PrefKind::List { value, entries, values } => {
                let chosen = value
                    .as_ref()
                    .and_then(|v| values.iter().position(|x| x == v))
                    .and_then(|i| entries.get(i))
                    .map(String::as_str)
                    .unwrap_or("");
                s.replace("%s", chosen)
            }
            _ => s.replace("%s", ""),
        };
        let s = s.trim().to_owned();
        (!s.is_empty()).then_some(s)
    }
}

const PREF_FIELDS: &str = "__typename
  ... on SwitchPreference { key title summary visible enabled b: currentValue bDefault: default }
  ... on CheckBoxPreference { key title summary visible enabled b: currentValue bDefault: default }
  ... on EditTextPreference { key title summary visible enabled s: currentValue sDefault: default text dialogTitle dialogMessage }
  ... on ListPreference { key title summary visible enabled s: currentValue sDefault: default entries entryValues }
  ... on MultiSelectListPreference { key title summary visible enabled l: currentValue lDefault: default entries entryValues dialogTitle dialogMessage }";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RawPref {
    #[serde(rename = "__typename")]
    typename: String,
    key: Option<String>,
    title: Option<String>,
    summary: Option<String>,
    #[serde(default = "yes")]
    visible: bool,
    #[serde(default = "yes")]
    enabled: bool,
    b: Option<bool>,
    b_default: Option<bool>,
    s: Option<String>,
    s_default: Option<String>,
    text: Option<String>,
    l: Option<Vec<String>>,
    l_default: Option<Vec<String>>,
    #[serde(default)]
    entries: Vec<String>,
    #[serde(default)]
    entry_values: Vec<String>,
    dialog_title: Option<String>,
    dialog_message: Option<String>,
}

fn yes() -> bool {
    true
}

pub(crate) fn parse_prefs(raw: Vec<RawPref>) -> Vec<SourcePreference> {
    raw.into_iter()
        .enumerate()
        .filter_map(|(position, r)| {
            let kind = match r.typename.as_str() {
                "SwitchPreference" => PrefKind::Switch(r.b.or(r.b_default).unwrap_or(false)),
                "CheckBoxPreference" => PrefKind::CheckBox(r.b.or(r.b_default).unwrap_or(false)),
                "EditTextPreference" => PrefKind::Text {
                    value: r.s.or(r.text).or(r.s_default).unwrap_or_default(),
                    dialog_title: r.dialog_title,
                    dialog_message: r.dialog_message,
                },
                "ListPreference" => PrefKind::List { value: r.s.or(r.s_default), entries: r.entries, values: r.entry_values },
                "MultiSelectListPreference" => PrefKind::MultiSelect {
                    value: r.l.or(r.l_default).unwrap_or_default(),
                    entries: r.entries,
                    values: r.entry_values,
                },
                // A kind this runner version doesn't describe: keep positions right, skip it.
                _ => return None,
            };
            Some(SourcePreference {
                position,
                title: r.title.filter(|t| !t.trim().is_empty()).or_else(|| r.key.clone()).unwrap_or_default(),
                key: r.key,
                summary: r.summary,
                visible: r.visible,
                enabled: r.enabled,
                kind,
            })
        })
        .collect()
}

impl Client {
    /// A Source's settings, in the order the Source lists them.
    pub async fn source_preferences(&self, source: i64) -> Result<Vec<SourcePreference>> {
        let raw: Vec<RawPref> = self
            .gql(
                &format!("query($s: LongString!) {{ source(id: $s) {{ preferences {{ {PREF_FIELDS} }} }} }}"),
                json!({ "s": source.to_string() }),
                &["source", "preferences"],
            )
            .await?;
        Ok(parse_prefs(raw))
    }

    /// Change one setting; returns the settings afterwards (others may appear or change).
    pub async fn set_source_preference(
        &self,
        source: i64,
        position: usize,
        change: &PrefChange,
    ) -> Result<Vec<SourcePreference>> {
        let raw: Vec<RawPref> = self
            .gql(
                &format!(
                    "mutation($s: LongString!, $c: SourcePreferenceChangeInput!) {{
                       updateSourcePreference(input: {{ source: $s, change: $c }}) {{ preferences {{ {PREF_FIELDS} }} }} }}"
                ),
                json!({ "s": source.to_string(), "c": pref_change_input(position, change) }),
                &["updateSourcePreference", "preferences"],
            )
            .await?;
        Ok(parse_prefs(raw))
    }
}

fn pref_change_input(position: usize, change: &PrefChange) -> Value {
    let (field, value) = match change {
        PrefChange::Switch(b) => ("switchState", json!(b)),
        PrefChange::CheckBox(b) => ("checkBoxState", json!(b)),
        PrefChange::Text(s) => ("editTextState", json!(s)),
        PrefChange::List(s) => ("listState", json!(s)),
        PrefChange::MultiSelect(v) => ("multiSelectState", json!(v)),
    };
    json!({ "position": position, field: value })
}

// ---- filters ----------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TriState {
    #[default]
    Ignore,
    Include,
    Exclude,
}

impl TriState {
    /// The next state when clicked: ignore → include → exclude → ignore.
    pub fn next(self) -> Self {
        match self {
            TriState::Ignore => TriState::Include,
            TriState::Include => TriState::Exclude,
            TriState::Exclude => TriState::Ignore,
        }
    }

    fn api(self) -> &'static str {
        match self {
            TriState::Ignore => "IGNORE",
            TriState::Include => "INCLUDE",
            TriState::Exclude => "EXCLUDE",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SortState {
    pub index: usize,
    pub ascending: bool,
}

/// One entry of a Source's filter list, with its current state.
#[derive(Clone, Debug, PartialEq)]
pub enum Filter {
    Header(String),
    Separator,
    CheckBox { name: String, state: bool },
    TriState { name: String, state: TriState },
    Text { name: String, state: String },
    Select { name: String, values: Vec<String>, state: usize },
    Sort { name: String, values: Vec<String>, state: Option<SortState> },
    Group { name: String, filters: Vec<Filter> },
}

/// A Source's filters as the person set them, next to the Source's defaults.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FilterList {
    pub filters: Vec<Filter>,
    defaults: Vec<Filter>,
}

impl FilterList {
    pub fn new(filters: Vec<Filter>) -> Self {
        Self { defaults: filters.clone(), filters }
    }

    pub fn is_empty(&self) -> bool {
        self.filters.is_empty()
    }

    pub fn reset(&mut self) {
        self.filters = self.defaults.clone();
    }

    /// The filter at `pos`, or a Group's child at `pos.1`.
    pub fn get_mut(&mut self, pos: (usize, Option<usize>)) -> Option<&mut Filter> {
        let f = self.filters.get_mut(pos.0)?;
        match (pos.1, f) {
            (None, f) => Some(f),
            (Some(i), Filter::Group { filters, .. }) => filters.get_mut(i),
            _ => None,
        }
    }

    /// How many filters differ from the Source's defaults.
    pub fn active(&self) -> usize {
        self.changes().len()
    }

    /// What differs from the defaults, as the runner wants it.
    pub(crate) fn changes(&self) -> Vec<Value> {
        let mut out = Vec::new();
        for (i, (f, d)) in self.filters.iter().zip(&self.defaults).enumerate() {
            if let (Filter::Group { filters, .. }, Filter::Group { filters: dfs, .. }) = (f, d) {
                for (j, (c, dc)) in filters.iter().zip(dfs).enumerate() {
                    if c != dc
                        && let Some(v) = change_input(j, c)
                    {
                        out.push(json!({ "position": i, "groupChange": v }));
                    }
                }
            } else if f != d {
                out.extend(change_input(i, f));
            }
        }
        out
    }
}

fn change_input(position: usize, f: &Filter) -> Option<Value> {
    let (field, value) = match f {
        Filter::CheckBox { state, .. } => ("checkBoxState", json!(state)),
        Filter::TriState { state, .. } => ("triState", json!(state.api())),
        Filter::Text { state, .. } => ("textState", json!(state)),
        Filter::Select { state, .. } => ("selectState", json!(state)),
        Filter::Sort { state: Some(s), .. } => ("sortState", json!({ "index": s.index, "ascending": s.ascending })),
        _ => return None,
    };
    Some(json!({ "position": position, field: value }))
}

const FILTER_FIELDS: &str = "__typename
  ... on HeaderFilter { name }
  ... on SeparatorFilter { name }
  ... on CheckBoxFilter { name c: default }
  ... on TriStateFilter { name t: default }
  ... on TextFilter { name s: default }
  ... on SelectFilter { name i: default values }
  ... on SortFilter { name o: default { index ascending } values }";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RawFilter {
    #[serde(rename = "__typename")]
    typename: String,
    #[serde(default)]
    name: String,
    c: Option<bool>,
    t: Option<String>,
    s: Option<String>,
    i: Option<usize>,
    o: Option<RawSort>,
    #[serde(default)]
    values: Vec<String>,
    #[serde(default)]
    filters: Vec<RawFilter>,
}

#[derive(Deserialize)]
pub(crate) struct RawSort {
    index: usize,
    ascending: bool,
}

pub(crate) fn parse_filter(r: RawFilter) -> Filter {
    let name = r.name;
    match r.typename.as_str() {
        "SeparatorFilter" => Filter::Separator,
        "CheckBoxFilter" => Filter::CheckBox { name, state: r.c.unwrap_or(false) },
        "TriStateFilter" => Filter::TriState {
            name,
            state: match r.t.as_deref() {
                Some("INCLUDE") => TriState::Include,
                Some("EXCLUDE") => TriState::Exclude,
                _ => TriState::Ignore,
            },
        },
        "TextFilter" => Filter::Text { name, state: r.s.unwrap_or_default() },
        "SelectFilter" => Filter::Select { name, values: r.values, state: r.i.unwrap_or(0) },
        "SortFilter" => Filter::Sort {
            name,
            values: r.values,
            state: r.o.map(|o| SortState { index: o.index, ascending: o.ascending }),
        },
        "GroupFilter" => Filter::Group { name, filters: r.filters.into_iter().map(parse_filter).collect() },
        // Headers, and anything newer than this client knows: shown as a caption.
        _ => Filter::Header(name),
    }
}

impl Client {
    /// A Source's filters, set to the Source's defaults.
    pub async fn source_filters(&self, source: i64) -> Result<FilterList> {
        let raw: Vec<RawFilter> = self
            .gql(
                &format!(
                    "query($s: LongString!) {{ source(id: $s) {{ filters {{ {FILTER_FIELDS}
                       ... on GroupFilter {{ name filters {{ {FILTER_FIELDS} }} }} }} }} }}"
                ),
                json!({ "s": source.to_string() }),
                &["source", "filters"],
            )
            .await?;
        Ok(FilterList::new(raw.into_iter().map(parse_filter).collect()))
    }

    /// Search a Source with filters (`query` may be empty to browse by filters alone).
    pub async fn search_filtered(&self, source: i64, page: u32, query: &str, filters: &FilterList) -> Result<MangaPage> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct P {
            mangas: Vec<RunnerManga>,
            has_next_page: bool,
        }
        let p: P = self
            .gql(
                &format!(
                    "mutation($s: LongString!, $p: Int!, $q: String, $f: [FilterChangeInput!]) {{
                       fetchSourceManga(input: {{ source: $s, type: SEARCH, page: $p, query: $q, filters: $f }}) {{
                         hasNextPage mangas {{ {MANGA_FIELDS} }} }} }}"
                ),
                json!({ "s": source.to_string(), "p": page, "q": query, "f": filters.changes() }),
                &["fetchSourceManga"],
            )
            .await?;
        Ok(MangaPage { mangas: p.mangas, has_next_page: p.has_next_page })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_preferences_and_fills_list_summary() {
        let raw: Vec<RawPref> = serde_json::from_value(json!([
            {"__typename": "ListPreference", "key": "q", "title": "Cover quality", "summary": "%s", "visible": true,
             "enabled": true, "s": ".512.jpg", "sDefault": "", "entries": ["Original", "Medium"], "entryValues": ["", ".512.jpg"]},
            {"__typename": "SomethingNew", "key": "x", "title": "x", "visible": true, "enabled": true},
            {"__typename": "MultiSelectListPreference", "key": "lang", "title": "Languages", "summary": null, "visible": true,
             "enabled": true, "l": null, "lDefault": ["ja"], "entries": ["Japanese"], "entryValues": ["ja"]},
            {"__typename": "SwitchPreference", "key": "ds", "title": "Data saver", "visible": false, "enabled": true,
             "b": null, "bDefault": true}
        ]))
        .unwrap();
        let p = parse_prefs(raw);
        assert_eq!(p.len(), 3);
        assert_eq!(p[0].summary_text().as_deref(), Some("Medium"));
        // Positions count every entry, even ones this client skips.
        assert_eq!(p[1].position, 2);
        assert_eq!(p[1].kind, PrefKind::MultiSelect { value: vec!["ja".into()], entries: vec!["Japanese".into()], values: vec!["ja".into()] });
        assert_eq!(p[2].kind, PrefKind::Switch(true));
        assert_eq!(
            pref_change_input(9, &PrefChange::MultiSelect(vec!["ko".into()])),
            json!({"position": 9, "multiSelectState": ["ko"]})
        );
    }

    /// Against a running runner with MangaDex (EN) installed:
    /// `INKREEL_TEST_RUNNER=http://127.0.0.1:<port> cargo test -p inkreel-runner -- --ignored live`
    #[tokio::test]
    #[ignore]
    async fn live_settings_and_filters() {
        let Ok(url) = std::env::var("INKREEL_TEST_RUNNER") else { return };
        let c = Client::new(url).unwrap();
        const MANGADEX_EN: i64 = 2499283573021220255;
        let src = c.sources().await.unwrap().into_iter().find(|s| s.id == MANGADEX_EN).unwrap();
        assert!(src.is_configurable);
        assert!(src.pkg_name.ends_with(".mangadex"));
        let prefs = c.source_preferences(MANGADEX_EN).await.unwrap();
        let p = prefs.iter().find(|p| p.key.as_deref() == Some("originalLanguage_en")).unwrap();
        let after = c.set_source_preference(MANGADEX_EN, p.position, &PrefChange::MultiSelect(vec!["ko".into()])).await.unwrap();
        let q = after.iter().find(|x| x.position == p.position).unwrap();
        assert!(matches!(&q.kind, PrefKind::MultiSelect { value, .. } if value == &["ko".to_owned()]));
        c.set_source_preference(MANGADEX_EN, p.position, &PrefChange::MultiSelect(vec![])).await.unwrap();

        let mut f = c.source_filters(MANGADEX_EN).await.unwrap();
        assert!(f.filters.iter().any(|x| matches!(x, Filter::Group { .. })));
        let plain = c.search_filtered(MANGADEX_EN, 1, "", &f).await.unwrap();
        let korean = f
            .filters
            .iter()
            .position(|x| matches!(x, Filter::Group { name, .. } if name == "Original language"))
            .unwrap();
        if let Some(Filter::CheckBox { state, .. }) = f.get_mut((korean, Some(2))) {
            *state = true;
        }
        assert_eq!(f.active(), 1);
        let filtered = c.search_filtered(MANGADEX_EN, 1, "", &f).await.unwrap();
        let titles = |p: &MangaPage| p.mangas.iter().map(|m| m.title.clone()).collect::<Vec<_>>();
        assert_ne!(titles(&plain), titles(&filtered));
    }

    #[test]
    fn filter_changes_are_only_what_differs() {
        let raw: Vec<RawFilter> = serde_json::from_value(json!([
            {"__typename": "HeaderFilter", "name": "Note"},
            {"__typename": "GroupFilter", "name": "Language", "filters": [
                {"__typename": "CheckBoxFilter", "name": "Japanese", "c": false},
                {"__typename": "CheckBoxFilter", "name": "Korean", "c": false}]},
            {"__typename": "SortFilter", "name": "Sort", "o": {"index": 5, "ascending": false}, "values": ["A", "B"]},
            {"__typename": "TriStateFilter", "name": "Gore", "t": "IGNORE"}
        ]))
        .unwrap();
        let mut list = FilterList::new(raw.into_iter().map(parse_filter).collect());
        assert_eq!(list.active(), 0);
        if let Some(Filter::CheckBox { state, .. }) = list.get_mut((1, Some(1))) {
            *state = true;
        }
        if let Some(Filter::Sort { state, .. }) = list.get_mut((2, None)) {
            *state = Some(SortState { index: 1, ascending: true });
        }
        if let Some(Filter::TriState { state, .. }) = list.get_mut((3, None)) {
            *state = state.next().next();
        }
        assert_eq!(
            list.changes(),
            vec![
                json!({"position": 1, "groupChange": {"position": 1, "checkBoxState": true}}),
                json!({"position": 2, "sortState": {"index": 1, "ascending": true}}),
                json!({"position": 3, "triState": "EXCLUDE"}),
            ]
        );
        list.reset();
        assert_eq!(list.active(), 0);
    }
}
