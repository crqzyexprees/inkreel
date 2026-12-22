//! The app's theme setting: each Profile keeps its own; the Profile picker uses the one last used
//! by a visible Profile on this computer. A hidden Profile's theme never reaches the picker, so
//! the picker can't show that one exists (see ADR 0003).

use inkreel_core::{Profile, ProfileStore, Profiles};

use crate::ui::ThemeKind;

/// This Profile's theme (a Profile setting).
pub const THEME_KEY: &str = "app_theme";
/// The picker's theme (an app setting): `<profile id>:<theme>` pairs, newest first, one per Profile.
pub const LAST_THEME_KEY: &str = "last_theme";
/// Enough to outlast any number of Profiles a person keeps; older entries drop off.
const PICKER_ENTRIES: usize = 32;

/// The Profile's theme; Dark when unset or unreadable.
pub fn profile_theme(store: &ProfileStore) -> ThemeKind {
    store.setting(THEME_KEY).ok().flatten().map(|v| ThemeKind::from_key(&v)).unwrap_or_default()
}

pub fn save_profile_theme(store: &ProfileStore, kind: ThemeKind) -> inkreel_core::Result<()> {
    store.set_setting(THEME_KEY, kind.key())
}

/// The theme the Profile picker opens in: the one the most recently used Profile that is visible
/// *now* had. A Profile hidden after it was used drops out, so the picker looks as if it never was.
pub fn picker_theme(profiles: &Profiles) -> ThemeKind {
    let visible: Vec<i64> = profiles.list().unwrap_or_default().iter().filter(|p| !p.hidden).map(|p| p.id).collect();
    picker_entries(profiles).into_iter().find(|(id, _)| visible.contains(id)).map(|(_, kind)| kind).unwrap_or_default()
}

/// Record `profile`'s theme as the newest for the picker, unless `profile` is hidden.
pub fn remember_for_picker(profiles: &Profiles, profile: &Profile, kind: ThemeKind) {
    if profile.hidden {
        return;
    }
    let existing: Vec<i64> = profiles.list().unwrap_or_default().iter().map(|p| p.id).collect();
    let mut entries = picker_entries(profiles);
    entries.retain(|(id, _)| *id != profile.id && existing.contains(id));
    entries.insert(0, (profile.id, kind));
    entries.truncate(PICKER_ENTRIES);
    let value = entries.iter().map(|(id, kind)| format!("{id}:{}", kind.key())).collect::<Vec<_>>().join(",");
    if let Err(e) = profiles.set_app_setting(LAST_THEME_KEY, &value) {
        tracing::warn!("could not remember the theme: {e}");
    }
}

/// The picker's entries, newest first; unreadable ones are skipped.
fn picker_entries(profiles: &Profiles) -> Vec<(i64, ThemeKind)> {
    let value = profiles.app_setting(LAST_THEME_KEY).ok().flatten().unwrap_or_default();
    value
        .split(',')
        .filter_map(|entry| {
            let (id, key) = entry.split_once(':')?;
            Some((id.trim().parse().ok()?, ThemeKind::from_key(key.trim())))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use inkreel_core::DataDir;

    use super::*;

    fn setup() -> (tempfile::TempDir, Profiles) {
        let dir = tempfile::tempdir().unwrap();
        let profiles = Profiles::open(DataDir::new(dir.path().join("data"))).unwrap();
        (dir, profiles)
    }

    #[test]
    fn each_profile_keeps_its_theme() {
        let (_dir, profiles) = setup();
        let a = profiles.create("A", None).unwrap();
        let b = profiles.create("B", None).unwrap();
        let (a_store, b_store) = (profiles.open_store(a.id).unwrap(), profiles.open_store(b.id).unwrap());
        save_profile_theme(&a_store, ThemeKind::Book).unwrap();
        assert_eq!(profile_theme(&a_store), ThemeKind::Book);
        assert_eq!(profile_theme(&b_store), ThemeKind::Dark);
        assert_eq!(a_store.setting(THEME_KEY).unwrap().as_deref(), Some("book"));
    }

    #[test]
    fn unreadable_theme_is_dark() {
        let (_dir, profiles) = setup();
        let a = profiles.create("A", None).unwrap();
        let store = profiles.open_store(a.id).unwrap();
        store.set_setting(THEME_KEY, "neon").unwrap();
        assert_eq!(profile_theme(&store), ThemeKind::Dark);
    }

    #[test]
    fn picker_uses_the_last_visible_profiles_theme() {
        let (_dir, profiles) = setup();
        let a = profiles.create("A", None).unwrap();
        assert_eq!(picker_theme(&profiles), ThemeKind::Dark);
        remember_for_picker(&profiles, &a, ThemeKind::Book);
        assert_eq!(picker_theme(&profiles), ThemeKind::Book);
        assert_eq!(profiles.app_setting(LAST_THEME_KEY).unwrap(), Some(format!("{}:book", a.id)));
    }

    #[test]
    fn hiding_a_profile_takes_its_theme_off_the_picker() {
        let (_dir, profiles) = setup();
        let b = profiles.create("B", None).unwrap();
        remember_for_picker(&profiles, &b, ThemeKind::Book);
        // A Profile is visible when it's created and first opened, so its theme reaches the picker then.
        let h = profiles.create("H", Some("4321")).unwrap();
        remember_for_picker(&profiles, &h, ThemeKind::Dark);
        assert_eq!(picker_theme(&profiles), ThemeKind::Dark);
        profiles.set_hidden(h.id, true).unwrap();
        assert_eq!(picker_theme(&profiles), ThemeKind::Book);
    }

    #[test]
    fn hidden_profile_never_reaches_the_picker() {
        let (_dir, profiles) = setup();
        let visible = profiles.create("A", None).unwrap();
        let hidden = profiles.create("H", Some("4321")).unwrap();
        profiles.set_hidden(hidden.id, true).unwrap();
        let hidden = profiles.get(hidden.id).unwrap();
        assert!(hidden.hidden);
        remember_for_picker(&profiles, &visible, ThemeKind::Dark);
        remember_for_picker(&profiles, &hidden, ThemeKind::Book);
        assert_eq!(picker_theme(&profiles), ThemeKind::Dark);
        // Nothing about the hidden Profile was written.
        assert_eq!(profiles.app_setting(LAST_THEME_KEY).unwrap(), Some(format!("{}:dark", visible.id)));
    }
}
