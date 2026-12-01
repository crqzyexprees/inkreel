//! Motion. Short eased transitions: the sliding tab highlight, screens fading up into place,
//! covers fading in as they load and growing slightly under the pointer, and the toast sliding
//! up. While anything is moving, the app subscribes to window frames so it redraws smoothly;
//! otherwise it stays idle.

use std::{collections::HashMap, time::Duration};

use iced::{Animation, animation::Easing, time::Instant};

use crate::app::{CoverKey, Tab};

/// Width of one top-bar tab (fixed, so the highlight can slide between them).
pub const TAB_WIDTH: f32 = 112.0;
/// How long a freshly loaded cover takes to fade in.
pub const COVER_FADE: Duration = Duration::from_millis(260);
/// Cover zoom under the pointer.
pub const HOVER_ZOOM: f32 = 1.06;

pub struct Fx {
    /// Fades and lifts the body when the screen changes.
    pub screen: Animation<bool>,
    pub tab_x: Animation<f32>,
    /// The tab highlight fades out on Home (which has no tab).
    pub tab_shown: Animation<bool>,
    pub toast: Animation<bool>,
    pub hover: HashMap<CoverKey, Animation<bool>>,
    last_screen: Option<(u8, i64)>,
    last_tab: Option<Tab>,
}

fn smooth<T: Copy + PartialEq + iced::animation::Float>(v: T, ms: u64) -> Animation<T> {
    Animation::new(v).duration(Duration::from_millis(ms)).easing(Easing::EaseOutCubic)
}

impl Default for Fx {
    fn default() -> Self {
        Self {
            screen: smooth(true, 240),
            tab_x: smooth(0.0, 280),
            tab_shown: smooth(false, 200),
            toast: smooth(false, 260),
            hover: HashMap::new(),
            last_screen: None,
            last_tab: None,
        }
    }
}

impl Fx {
    /// Call after every update with the current screen identity and tab.
    pub fn observe(&mut self, screen: (u8, i64), tab: Option<Tab>, now: Instant) {
        if self.last_screen != Some(screen) {
            if self.last_screen.is_some() {
                self.screen = smooth(false, 240).go(true, now);
            }
            self.last_screen = Some(screen);
            self.hover.clear();
        }
        if self.last_tab != tab {
            match tab.and_then(Tab::index) {
                Some(i) => {
                    let x = i as f32 * TAB_WIDTH;
                    // First appearance: jump there instead of sliding in from the left edge.
                    if !self.tab_shown.value() {
                        self.tab_x = smooth(x, 280);
                    } else {
                        self.tab_x.go_mut(x, now);
                    }
                    self.tab_shown.go_mut(true, now);
                }
                None => self.tab_shown.go_mut(false, now),
            }
            self.last_tab = tab;
        }
    }

    pub fn show_toast(&mut self, now: Instant) {
        self.toast = smooth(false, 260).go(true, now);
    }

    pub fn hover(&mut self, key: CoverKey, on: bool, now: Instant) {
        self.hover.entry(key).or_insert_with(|| smooth(false, 180)).go_mut(on, now);
    }

    /// 1.0 normally, up to [`HOVER_ZOOM`] under the pointer.
    pub fn zoom(&self, key: CoverKey, now: Instant) -> f32 {
        self.hover.get(&key).map_or(1.0, |a| a.interpolate(1.0, HOVER_ZOOM, now))
    }

    /// 0 → 1 as a new screen settles.
    pub fn screen_progress(&self, now: Instant) -> f32 {
        self.screen.interpolate(0.0, 1.0, now)
    }

    pub fn animating(&self, now: Instant) -> bool {
        self.screen.is_animating(now)
            || self.tab_x.is_animating(now)
            || self.tab_shown.is_animating(now)
            || self.toast.is_animating(now)
            || self.hover.values().any(|a| a.is_animating(now))
    }
}

/// Opacity of a cover that finished loading at `loaded`.
pub fn cover_opacity(loaded: Instant, now: Instant) -> f32 {
    let t = now.saturating_duration_since(loaded).as_secs_f32() / COVER_FADE.as_secs_f32();
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}
