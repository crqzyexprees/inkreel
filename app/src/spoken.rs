//! Spoken screens: Inkreel says where you are and what is under the keyboard cursor.
//!
//! The interface toolkit gives a screen reader nothing, so until it does the app speaks for
//! itself through the same path as page narration (`speech::say`). Off unless the reader turns
//! it on: F8 anywhere, or `INKREEL_SPOKEN_SCREENS=1`.
//!
//!   F8            spoken screens on / off
//!   Ctrl+1 … 7    go to a tab (Library, History, Local, Browse, Extensions, Stats, Settings)
//!   Down / Up     move through the things on this screen; each is spoken
//!   Enter         open the one just spoken
//!   F1            say again where you are
//!
//! Nothing here lists Profiles: the Profiles screen only says its name (a hidden Profile must
//! never be revealed, ADR 0003).

use iced::{Task, keyboard, keyboard::key::Named};

use crate::app::{App, Message, Screen, Tab};

#[derive(Default)]
pub struct Spoken {
    pub on: bool,
    /// Which item of the screen the keyboard cursor is on.
    cursor: Option<usize>,
    /// The last screen title said, so it is said once per change.
    last_title: String,
}

impl Spoken {
    pub fn from_env() -> Self {
        Self { on: std::env::var_os("INKREEL_SPOKEN_SCREENS").is_some_and(|v| v == "1"), ..Default::default() }
    }
}

impl App {
    /// Where the reader is, in a sentence.
    pub fn spoken_title(&self) -> String {
        let count = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
        match &self.screen {
            Screen::Profiles(_) => "Profiles.".to_owned(),
            Screen::Local(st) => match &st.series {
                Some(name) => format!("Local, folder {name}. {}.", count(st.items.iter().filter(|i| &i.series == name).count(), "book", "books")),
                None => format!("Local. {}. Down arrow moves through them.", count(st.items.len(), "book", "books")),
            },
            Screen::Reader(r) => {
                format!("Reader. {}, {}. Press N to hear the page, period for the next panel, comma for the one before, Escape to leave.", r.manga.entry.title, r.chapter.name)
            }
            _ => format!("{}. Control and a number from 1 to 7 changes tab.", self.current_tab().map_or("Inkreel", Tab::spoken_name)),
        }
    }

    /// The things on this screen the keyboard cursor can stop on: what to say, and what Enter does.
    fn spoken_items(&self) -> Vec<(String, Message)> {
        match &self.screen {
            Screen::Local(st) => st
                .items
                .iter()
                .filter(|i| st.series.as_ref().is_none_or(|s| &i.series == s))
                .map(|i| {
                    let state = if i.missing {
                        "file missing".to_owned()
                    } else if i.finished {
                        "finished".to_owned()
                    } else if i.last_page > 0 {
                        format!("at page {} of {}", i.last_page + 1, i.pages)
                    } else {
                        if i.pages > 0 { format!("{} pages, not started", i.pages) } else { "not started".to_owned() }
                    };
                    (format!("{}, {state}", i.title), Message::Local(crate::screens::local::Msg::Read(i.id)))
                })
                .collect(),
            Screen::Profiles(_) | Screen::Reader(_) | Screen::Novel(_) => Vec::new(),
            _ => Tab::BAR.iter().map(|t| (format!("{} tab", t.spoken_name()), Message::Nav(*t))).collect(),
        }
    }

    /// After every update: say the screen's name when it has changed.
    pub fn spoken_after_update(&mut self) {
        if !self.spoken.on {
            return;
        }
        let title = self.spoken_title();
        if title != self.spoken.last_title {
            self.spoken.last_title.clone_from(&title);
            self.spoken.cursor = None;
            crate::speech::say(&title);
        }
    }

    pub fn spoken_toast(&self, text: &str) {
        if self.spoken.on {
            crate::speech::say(text);
        }
    }

    /// Keys of spoken screens. `None` = not ours, carry on as usual.
    pub fn spoken_key(&mut self, key: &keyboard::Key, mods: keyboard::Modifiers) -> Option<Task<Message>> {
        if key.as_ref() == keyboard::Key::Named(Named::F8) {
            self.spoken.on = !self.spoken.on;
            self.spoken.last_title.clear();
            if !self.spoken.on {
                crate::speech::say("Spoken screens off.");
            }
            return Some(Task::none());
        }
        if !self.spoken.on {
            return None;
        }
        if let keyboard::Key::Character(c) = key.as_ref()
            && mods.command()
            && let Ok(n @ 1..=7) = c.parse::<usize>()
        {
            return Some(self.leave_for(Tab::BAR[n - 1]));
        }
        if matches!(self.screen, Screen::Reader(_) | Screen::Novel(_)) {
            return None;
        }
        let items = self.spoken_items();
        match key.as_ref() {
            keyboard::Key::Named(Named::F1) => {
                crate::speech::say(&self.spoken_title());
                Some(Task::none())
            }
            keyboard::Key::Named(named @ (Named::ArrowDown | Named::ArrowUp)) => {
                if items.is_empty() {
                    crate::speech::say("Nothing to choose here.");
                    return Some(Task::none());
                }
                let at = match (self.spoken.cursor, named) {
                    (None, Named::ArrowDown) => 0,
                    (None, _) => items.len() - 1,
                    (Some(i), Named::ArrowDown) => (i + 1).min(items.len() - 1),
                    (Some(i), _) => i.saturating_sub(1),
                };
                self.spoken.cursor = Some(at);
                crate::speech::say(&format!("{}. {} of {}.", items[at].0, at + 1, items.len()));
                Some(Task::none())
            }
            keyboard::Key::Named(Named::Enter) => {
                let (_, message) = items.into_iter().nth(self.spoken.cursor?)?;
                Some(Task::done(message))
            }
            _ => None,
        }
    }
}
