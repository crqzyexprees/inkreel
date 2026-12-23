//! Speaking text aloud, and the spoken edition of a book (its narration file).
//!
//! Inkreel links no speech engine. It hands text to the system's own speech service,
//! Speech Dispatcher (`spd-say`, the service the Orca screen reader speaks through), so the
//! reader hears the voice, speed and language they already set up. `INKREEL_SPEAK` names
//! another program instead: it is started once per utterance and gets the text on stdin.

use std::io::Write;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

static CURRENT: Mutex<Option<Child>> = Mutex::new(None);

/// Stop whatever is being spoken.
pub fn stop() {
    if let Ok(mut cur) = CURRENT.lock()
        && let Some(mut child) = cur.take()
    {
        let _ = child.kill();
        let _ = child.wait();
    }
    if std::env::var_os("INKREEL_SPEAK").is_none() {
        let _ = Command::new("spd-say").arg("-C").stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
}

/// Say `text`, cutting off anything still being spoken. Returns false when the computer has
/// nothing to speak with (the text is still shown on screen).
pub fn say(text: &str) -> bool {
    stop();
    let child = match std::env::var_os("INKREEL_SPEAK") {
        Some(program) => Command::new(program).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(|mut c| {
            if let Some(mut stdin) = c.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
                let _ = stdin.write_all(b"\n");
            }
            c
        }),
        None => Command::new("spd-say").args(["-w", "--"]).arg(text).stdout(Stdio::null()).stderr(Stdio::null()).spawn(),
    };
    match child {
        Ok(c) => {
            if let Ok(mut cur) = CURRENT.lock() {
                *cur = Some(c);
            }
            true
        }
        Err(_) => false,
    }
}

/// One thing said or written in a panel.
#[derive(Clone, Debug, serde::Deserialize)]
pub struct Line {
    /// Who says it, when known.
    #[serde(default)]
    pub speaker: Option<String>,
    /// `speech`, `thought`, `caption`, `sound` or `sign`.
    #[serde(default)]
    pub kind: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, serde::Deserialize)]
pub struct Panel {
    /// What the picture shows, in a sentence or two.
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub lines: Vec<Line>,
}

#[derive(Clone, Debug, Default, serde::Deserialize)]
pub struct PageNarration {
    /// Panels in reading order.
    #[serde(default)]
    pub panels: Vec<Panel>,
}

/// The spoken edition of a book: `<profile>/narrations/<book fingerprint>/narration.json`,
/// written by the `inkreel-narrate` helper. The book itself is never changed.
#[derive(Clone, Debug, serde::Deserialize)]
pub struct Narration {
    /// Page index in the book (0-based, as a string key) to its panels.
    pages: std::collections::HashMap<String, PageNarration>,
}

impl Narration {
    pub fn find(profile_dir: &Path, fingerprint: &str) -> Option<Self> {
        if fingerprint.is_empty() || !fingerprint.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let file = profile_dir.join("narrations").join(fingerprint).join("narration.json");
        let n: Self = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
        (!n.pages.is_empty()).then_some(n)
    }

    /// What to say for each panel of page `index`, in reading order. Empty when the page has no
    /// narration.
    pub fn spoken(&self, index: usize) -> Vec<String> {
        let Some(page) = self.pages.get(&index.to_string()) else { return Vec::new() };
        let total = page.panels.len();
        page.panels.iter().enumerate().map(|(i, p)| spoken_panel(i, total, p)).collect()
    }
}

fn spoken_panel(i: usize, total: usize, p: &Panel) -> String {
    let mut out = format!("Panel {} of {}.", i + 1, total);
    if !p.description.trim().is_empty() {
        out.push(' ');
        out.push_str(p.description.trim());
    }
    for l in &p.lines {
        let text = l.text.trim();
        if text.is_empty() {
            continue;
        }
        let who = l.speaker.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let lead = match (l.kind.as_str(), who) {
            ("caption", _) => "Caption:".to_owned(),
            ("sound", _) => "Sound:".to_owned(),
            ("sign", _) => "Written:".to_owned(),
            ("thought", Some(w)) => format!("{w} thinks:"),
            ("thought", None) => "A thought:".to_owned(),
            (_, Some(w)) => format!("{w} says:"),
            (_, None) => "Someone says:".to_owned(),
        };
        out.push(' ');
        out.push_str(&lead);
        out.push(' ');
        out.push_str(text);
        if !text.ends_with(['.', '!', '?', '…']) {
            out.push('.');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narration_is_read_in_panel_order_with_speakers() {
        let tmp = std::env::temp_dir().join(format!("inkreel-nar-{}", std::process::id()));
        let dir = tmp.join("narrations").join("00ff");
        std::fs::create_dir_all(&dir).unwrap();
        assert!(Narration::find(&tmp, "00ff").is_none());
        std::fs::write(
            dir.join("narration.json"),
            r#"{"format":"inkreel-narration","version":1,"pages":{"2":{"panels":[
                {"description":"A doctor runs down a corridor.","lines":[{"speaker":"Saito","kind":"speech","text":"Wait!"},{"kind":"sound","text":"Thud"}]},
                {"lines":[{"kind":"thought","speaker":"Saito","text":"Too late"},{"kind":"speech","text":"Who is it?"}]}]}}}"#,
        )
        .unwrap();
        let n = Narration::find(&tmp, "00ff").unwrap();
        assert!(n.spoken(0).is_empty());
        let s = n.spoken(2);
        assert_eq!(s[0], "Panel 1 of 2. A doctor runs down a corridor. Saito says: Wait! Sound: Thud.");
        assert_eq!(s[1], "Panel 2 of 2. Saito thinks: Too late. Someone says: Who is it?");
        assert!(Narration::find(&tmp, "../00ff").is_none());
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
