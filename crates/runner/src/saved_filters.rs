//! A Source's filters as Komikku saves them in a saved search (`BackupSavedSearch.filterList`,
//! written by its `FilterSerializer`), so saved searches move between Inkreel and the phone.

use serde_json::{Map, Value, json};

use crate::{Filter, FilterList, SortState, TriState};

const STRING: &str = "java.lang.String";
const INTEGER: &str = "java.lang.Integer";
const BOOLEAN: &str = "java.lang.Boolean";

impl FilterList {
    /// This list in Komikku's saved-search format.
    pub fn saved_json(&self) -> String {
        Value::Array(self.filters.iter().map(to_saved).collect()).to_string()
    }

    /// Reset to the Source's defaults, then apply a saved search's filters. Returns how many
    /// saved filters with a value couldn't be applied. Blank `json` means no filters; unreadable
    /// `json` is an error, and leaves the defaults.
    pub fn apply_saved_json(&mut self, json: &str) -> Result<usize, serde_json::Error> {
        self.reset();
        let saved: Vec<Value> = if json.trim().is_empty() { Vec::new() } else { serde_json::from_str(json)? };
        Ok(apply_all(&mut self.filters, &saved))
    }
}

/// One filter as Komikku's `FilterSerializer` writes it: states as strings, plus `_cmaps`
/// naming each one's Java class so Komikku can read it back.
fn to_saved(f: &Filter) -> Value {
    let (kind, name, mut obj) = match f {
        Filter::Header(name) => ("HEADER", name.as_str(), Map::new()),
        Filter::Separator => ("SEPARATOR", "", Map::new()),
        Filter::CheckBox { name, state } => ("CHECKBOX", name.as_str(), mapped(state.to_string(), BOOLEAN)),
        Filter::TriState { name, state } => ("TRISTATE", name.as_str(), mapped(tri_index(*state).to_string(), INTEGER)),
        Filter::Text { name, state } => ("TEXT", name.as_str(), mapped(state.clone(), STRING)),
        Filter::Select { name, values, state } => {
            let mut m = mapped(state.to_string(), INTEGER);
            m.insert("values".into(), json!(values));
            ("SELECT", name.as_str(), m)
        }
        Filter::Sort { name, values, state } => {
            let mut m = Map::new();
            m.insert("values".into(), json!(values));
            m.insert("state".into(), state.map_or(Value::Null, |s| json!({ "index": s.index, "ascending": s.ascending })));
            ("SORT", name.as_str(), m)
        }
        Filter::Group { name, filters } => {
            let mut m = Map::new();
            m.insert("state".into(), Value::Array(filters.iter().map(to_saved).collect()));
            ("GROUP", name.as_str(), m)
        }
    };
    obj.insert("_type".into(), json!(kind));
    obj.insert("name".into(), json!(name));
    let mut cmaps = match obj.remove("_cmaps") {
        Some(Value::Object(m)) => m,
        _ => Map::new(),
    };
    cmaps.insert("name".into(), json!(STRING));
    obj.insert("_cmaps".into(), Value::Object(cmaps));
    Value::Object(obj)
}

/// A `state` written as a string, with its class in `_cmaps`.
fn mapped(state: String, class: &str) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("state".into(), Value::String(state));
    m.insert("_cmaps".into(), json!({ "state": class }));
    m
}

fn tri_index(t: TriState) -> i64 {
    match t {
        TriState::Ignore => 0,
        TriState::Include => 1,
        TriState::Exclude => 2,
    }
}

/// Apply saved entries to filters position by position; returns the skipped ones with a value.
fn apply_all(filters: &mut [Filter], saved: &[Value]) -> usize {
    let mut skipped = 0;
    for (i, entry) in saved.iter().enumerate() {
        if entry.is_null() {
            continue;
        }
        let applied = filters.get_mut(i).is_some_and(|f| apply_one(f, entry, &mut skipped));
        if !applied {
            skipped += value_count(entry);
        }
    }
    skipped
}

/// Apply one saved entry if it is the same kind of filter with the same name and a usable
/// state. Groups apply their children (adding their skips to `skipped`).
fn apply_one(f: &mut Filter, entry: &Value, skipped: &mut usize) -> bool {
    let same = |want: &str, name: &str| kind(entry) == want && entry["name"].as_str() == Some(name);
    let state = &entry["state"];
    match f {
        // Captions have nothing to apply.
        Filter::Header(_) | Filter::Separator => matches!(kind(entry), "HEADER" | "SEPARATOR"),
        Filter::CheckBox { name, state: s } if same("CHECKBOX", name.as_str()) => as_bool(state).map(|b| *s = b).is_some(),
        Filter::TriState { name, state: s } if same("TRISTATE", name.as_str()) => {
            let t = match as_index(state) {
                Some(0) => TriState::Ignore,
                Some(1) => TriState::Include,
                Some(2) => TriState::Exclude,
                _ => return false,
            };
            *s = t;
            true
        }
        Filter::Text { name, state: s } if same("TEXT", name.as_str()) => state.as_str().map(|t| *s = t.to_owned()).is_some(),
        Filter::Select { name, values, state: s } if same("SELECT", name.as_str()) => match as_index(state).and_then(|i| choice(entry, i, values)) {
            Some(i) => {
                *s = i;
                true
            }
            _ => false,
        },
        Filter::Sort { name, values, state: s } if same("SORT", name.as_str()) => match state {
            Value::Null => {
                *s = None;
                true
            }
            Value::Object(o) => match (o.get("index").and_then(as_index).and_then(|i| choice(entry, i, values)), o.get("ascending").and_then(as_bool)) {
                (Some(index), Some(ascending)) => {
                    *s = Some(SortState { index, ascending });
                    true
                }
                _ => false,
            },
            _ => false,
        },
        Filter::Group { name, filters } if same("GROUP", name.as_str()) => {
            *skipped += apply_all(filters, state.as_array().map_or(&[], Vec::as_slice));
            true
        }
        _ => false,
    }
}

/// Where a saved Select / Sort choice is now. Komikku saves the option labels too: the choice
/// follows its label (options can be added or reordered by an extension update) and is gone if
/// the label is. Without labels (other forks), the saved position if it still exists.
fn choice(entry: &Value, index: usize, values: &[String]) -> Option<usize> {
    match entry["values"].as_array() {
        Some(saved) => {
            let label = saved.get(index)?.as_str()?;
            values.iter().position(|v| v == label)
        }
        None => (index < values.len()).then_some(index),
    }
}

/// How many filters with a value a saved entry holds (0 for captions and unset ones).
fn value_count(entry: &Value) -> usize {
    match kind(entry) {
        "HEADER" | "SEPARATOR" => 0,
        "GROUP" => entry["state"].as_array().map_or(0, |c| c.iter().map(value_count).sum()),
        _ => usize::from(has_value(&entry["state"])),
    }
}

fn has_value(state: &Value) -> bool {
    match state {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !matches!(s.as_str(), "" | "0" | "false"),
        Value::Array(a) => !a.is_empty(),
        Value::Object(_) => true,
    }
}

fn kind(entry: &Value) -> &str {
    entry["_type"].as_str().unwrap_or("")
}

/// A state Komikku writes as a string ("true", "2") or another fork writes as JSON.
fn as_bool(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

fn as_index(v: &Value) -> Option<usize> {
    match v {
        Value::Number(n) => n.as_u64().and_then(|n| usize::try_from(n).ok()),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use crate::{Filter, FilterList, SortState, TriState};

    const S: &str = "java.lang.String";

    fn defaults() -> FilterList {
        FilterList::new(vec![
            Filter::Header("Note".into()),
            Filter::Separator,
            Filter::CheckBox { name: "Completed".into(), state: false },
            Filter::TriState { name: "Gore".into(), state: TriState::Ignore },
            Filter::Text { name: "Author".into(), state: String::new() },
            Filter::Select { name: "Status".into(), values: vec!["Any".into(), "Ongoing".into(), "Completed".into()], state: 0 },
            Filter::Sort { name: "Sort".into(), values: vec!["Popular".into(), "Latest".into()], state: None },
            Filter::Group {
                name: "Language".into(),
                filters: vec![
                    Filter::CheckBox { name: "Japanese".into(), state: false },
                    Filter::CheckBox { name: "Korean".into(), state: false },
                ],
            },
        ])
    }

    fn set(list: &mut FilterList) {
        for (pos, f) in [
            ((2, None), Filter::CheckBox { name: "Completed".into(), state: true }),
            ((3, None), Filter::TriState { name: "Gore".into(), state: TriState::Exclude }),
            ((4, None), Filter::Text { name: "Author".into(), state: "Oda".into() }),
            (
                (5, None),
                Filter::Select { name: "Status".into(), values: vec!["Any".into(), "Ongoing".into(), "Completed".into()], state: 2 },
            ),
            (
                (6, None),
                Filter::Sort {
                    name: "Sort".into(),
                    values: vec!["Popular".into(), "Latest".into()],
                    state: Some(SortState { index: 1, ascending: true }),
                },
            ),
            ((7, Some(1)), Filter::CheckBox { name: "Korean".into(), state: true }),
        ] {
            *list.get_mut(pos).unwrap() = f;
        }
    }

    fn set_list() -> FilterList {
        let mut l = defaults();
        set(&mut l);
        l
    }

    fn check(name: &str, state: &str) -> Value {
        json!({"_type": "CHECKBOX", "name": name, "state": state, "_cmaps": {"name": S, "state": "java.lang.Boolean"}})
    }

    #[test]
    fn saved_json_is_komikku_format() {
        let saved: Value = serde_json::from_str(&set_list().saved_json()).unwrap();
        assert_eq!(
            saved,
            json!([
                {"_type": "HEADER", "name": "Note", "_cmaps": {"name": S}},
                {"_type": "SEPARATOR", "name": "", "_cmaps": {"name": S}},
                check("Completed", "true"),
                {"_type": "TRISTATE", "name": "Gore", "state": "2", "_cmaps": {"name": S, "state": "java.lang.Integer"}},
                {"_type": "TEXT", "name": "Author", "state": "Oda", "_cmaps": {"name": S, "state": S}},
                {"_type": "SELECT", "name": "Status", "values": ["Any", "Ongoing", "Completed"], "state": "2",
                 "_cmaps": {"name": S, "state": "java.lang.Integer"}},
                {"_type": "SORT", "name": "Sort", "values": ["Popular", "Latest"], "state": {"index": 1, "ascending": true},
                 "_cmaps": {"name": S}},
                {"_type": "GROUP", "name": "Language", "_cmaps": {"name": S},
                 "state": [check("Japanese", "false"), check("Korean", "true")]}
            ])
        );
        let unsorted: Value = serde_json::from_str(&defaults().saved_json()).unwrap();
        assert_eq!(unsorted[6]["state"], Value::Null);
    }

    #[test]
    fn saved_json_round_trips() {
        let mut list = set_list();
        let saved = list.saved_json();
        list.reset();
        assert_eq!(list.apply_saved_json(&saved).unwrap(), 0);
        assert_eq!(list.filters, set_list().filters);

        for blank in ["", "  ", "[]"] {
            let mut l = set_list();
            assert_eq!(l.apply_saved_json(blank).unwrap(), 0);
            assert_eq!(l.filters, defaults().filters);
        }
    }

    #[test]
    fn applies_what_komikku_writes() {
        let saved = json!([
            {"_type": "HEADER", "name": "Note", "_cmaps": {"name": S}},
            {"_type": "SEPARATOR", "name": "", "_cmaps": {"name": S}},
            {"_type": "CHECKBOX", "name": "Completed", "state": true, "_cmaps": {"name": S, "state": "java.lang.Boolean"}},
            {"_type": "TRISTATE", "name": "Gore", "state": 2, "_cmaps": {"name": S, "state": "java.lang.Integer"}},
            {"_type": "TEXT", "name": "Author", "state": "Oda", "_cmaps": {"name": S, "state": S}},
            {"_type": "SELECT", "name": "Status", "values": ["Any", "Ongoing", "Completed"], "state": "2",
             "_cmaps": {"name": S, "state": "java.lang.Integer"}},
            {"_type": "SORT", "name": "Sort", "values": ["Popular", "Latest"], "state": null, "_cmaps": {"name": S}},
            {"_type": "GROUP", "name": "Language", "_cmaps": {"name": S}, "state": [null, check("Korean", "true")]}
        ]);
        let mut list = defaults();
        // Something set beforehand is cleared: a saved search starts from the defaults.
        *list.get_mut((7, Some(0))).unwrap() = Filter::CheckBox { name: "Japanese".into(), state: true };
        assert_eq!(list.apply_saved_json(&saved.to_string()).unwrap(), 0);
        let mut want = set_list();
        *want.get_mut((6, None)).unwrap() =
            Filter::Sort { name: "Sort".into(), values: vec!["Popular".into(), "Latest".into()], state: None };
        assert_eq!(list.filters, want.filters);
    }

    #[test]
    fn unknown_and_changed_filters_are_skipped_and_counted() {
        let saved = json!([
            {"_type": "HEADER", "name": "Renamed note", "_cmaps": {"name": S}},
            {"_type": "SEPARATOR", "name": "", "_cmaps": {"name": S}},
            check("Finished", "true"),
            {"_type": "AUTOCOMPLETE", "name": "Gore", "state": ["x"], "_cmaps": {"name": S}},
            {"_type": "TEXT", "name": "Author", "state": "Oda", "_cmaps": {"name": S, "state": S}},
            {"_type": "SELECT", "name": "Status", "values": ["Any"], "state": "7", "_cmaps": {"name": S, "state": "java.lang.Integer"}},
            {"_type": "SORT", "name": "Sort", "values": ["Popular", "Latest"], "state": {"index": 1, "ascending": true},
             "_cmaps": {"name": S}},
            {"_type": "GROUP", "name": "Language", "_cmaps": {"name": S}, "state": [
                {"_type": "TRISTATE", "name": "Japanese", "state": "0", "_cmaps": {"name": S, "state": "java.lang.Integer"}},
                check("Korean", "true")]},
            {"_type": "TEXT", "name": "Extra", "state": "x", "_cmaps": {"name": S, "state": S}}
        ]);
        let mut list = defaults();
        assert_eq!(list.apply_saved_json(&saved.to_string()).unwrap(), 4);
        let mut want = set_list();
        *want.get_mut((2, None)).unwrap() = Filter::CheckBox { name: "Completed".into(), state: false };
        *want.get_mut((3, None)).unwrap() = Filter::TriState { name: "Gore".into(), state: TriState::Ignore };
        *want.get_mut((5, None)).unwrap() =
            Filter::Select { name: "Status".into(), values: vec!["Any".into(), "Ongoing".into(), "Completed".into()], state: 0 };
        assert_eq!(list.filters, want.filters);
    }

    #[test]
    fn a_changed_group_counts_its_children_with_a_value() {
        let saved = json!([
            {}, {}, {}, {}, {}, {}, {},
            {"_type": "GROUP", "name": "Languages", "_cmaps": {"name": S},
             "state": [check("Japanese", "true"), check("Korean", "false"), check("Thai", "true")]}
        ]);
        let mut list = defaults();
        assert_eq!(list.apply_saved_json(&saved.to_string()).unwrap(), 2);
        assert_eq!(list.filters, defaults().filters);
    }

    /// After an extension update a Select or Sort can gain or reorder options: a saved choice
    /// follows its label, and is skipped (counted) when the label is gone.
    #[test]
    fn select_and_sort_choices_follow_their_label() {
        let mut list = FilterList::new(vec![
            Filter::Select {
                name: "Status".into(),
                values: vec!["Any".into(), "Ongoing".into(), "Hiatus".into(), "Completed".into()],
                state: 0,
            },
            Filter::Sort { name: "Sort".into(), values: vec!["New".into(), "Popular".into(), "Latest".into()], state: None },
            Filter::Select { name: "Type".into(), values: vec!["Any".into(), "Manga".into()], state: 0 },
        ]);
        let saved = json!([
            {"_type": "SELECT", "name": "Status", "values": ["Any", "Ongoing", "Completed"], "state": "2",
             "_cmaps": {"name": S, "state": "java.lang.Integer"}},
            {"_type": "SORT", "name": "Sort", "values": ["Popular", "Latest"], "state": {"index": 1, "ascending": true},
             "_cmaps": {"name": S}},
            {"_type": "SELECT", "name": "Type", "values": ["Any", "Webtoon"], "state": "1",
             "_cmaps": {"name": S, "state": "java.lang.Integer"}}
        ]);
        assert_eq!(list.apply_saved_json(&saved.to_string()).unwrap(), 1);
        assert!(matches!(&list.filters[0], Filter::Select { state: 3, .. }), "Completed moved to 3: {:?}", list.filters[0]);
        assert!(
            matches!(&list.filters[1], Filter::Sort { state: Some(SortState { index: 2, ascending: true }), .. }),
            "Latest moved to 2: {:?}",
            list.filters[1]
        );
        assert!(matches!(&list.filters[2], Filter::Select { state: 0, .. }), "Webtoon is gone: {:?}", list.filters[2]);
    }

    #[test]
    fn unreadable_json_is_an_error() {
        for bad in ["{}", "not json"] {
            // Nothing applies, and nothing set before stays set.
            let mut list = set_list();
            assert!(list.apply_saved_json(bad).is_err());
            assert_eq!(list.filters, defaults().filters, "{bad}");
        }
    }
}
