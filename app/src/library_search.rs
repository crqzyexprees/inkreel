//! The Library's search box: words, "phrases", -exclusions and fields like `tag:`.

use inkreel_core::LibraryEntry;

/// What the "?" beside the search box lists.
pub const HELP: [(&str, &str); 6] = [
    ("sword spring", "both words, in any order: in the title, author, artist, tags, description or Source name"),
    ("\"made of spring\"", "that exact phrase"),
    ("-comedy", "leaves out anything mentioning it"),
    ("tag:romance", "only looks at tags; also title: author: artist: source:"),
    ("tag:\"slice of life\"", "a tag of several words"),
    ("-tag:horror", "leaves out manga with that tag"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Title,
    Author,
    Artist,
    Tag,
    Source,
}

const FIELDS: [(&str, Field); 6] = [
    ("title:", Field::Title),
    ("author:", Field::Author),
    ("artist:", Field::Artist),
    ("tag:", Field::Tag),
    ("tags:", Field::Tag),
    ("source:", Field::Source),
];

#[derive(Clone, Debug, PartialEq, Eq)]
struct Term {
    field: Option<Field>,
    exclude: bool,
    text: String,
}

/// A search as typed, taken apart. An empty one matches everything.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    terms: Vec<Term>,
    /// All of it as one phrase: a title containing it matches, so a title that looks like
    /// search syntax ("Source: Unknown") can still be typed or pasted.
    whole: String,
}

/// A manga's searchable text, lowercased once per Library load rather than on every redraw.
#[derive(Clone, Debug, Default)]
pub struct SearchText {
    /// As shown, and as the Source has it.
    titles: [String; 2],
    author: String,
    artist: String,
    tags: Vec<String>,
    description: String,
    source: String,
}

impl SearchText {
    pub fn new(m: &LibraryEntry, source_name: &str) -> Self {
        let lower = |s: &Option<String>| s.as_deref().unwrap_or_default().to_lowercase();
        Self {
            titles: [m.title.to_lowercase(), m.source_title.to_lowercase()],
            author: lower(&m.author),
            artist: lower(&m.artist),
            tags: m.genre.iter().map(|g| g.to_lowercase()).collect(),
            description: lower(&m.description),
            source: source_name.to_lowercase(),
        }
    }

    fn has(&self, field: Option<Field>, text: &str) -> bool {
        match field {
            Some(Field::Title) => self.titles.iter().any(|t| t.contains(text)),
            Some(Field::Author) => self.author.contains(text),
            Some(Field::Artist) => self.artist.contains(text),
            Some(Field::Tag) => self.tags.iter().any(|t| t.contains(text)),
            Some(Field::Source) => self.source.contains(text),
            None => FIELDS.iter().any(|(_, f)| self.has(Some(*f), text)) || self.description.contains(text),
        }
    }
}

fn is_gap(c: char) -> bool {
    c.is_whitespace() || c == ','
}

impl Query {
    pub fn parse(typed: &str) -> Self {
        let whole = typed.trim().to_lowercase();
        let mut terms = Vec::new();
        let mut rest = whole.as_str();
        loop {
            rest = rest.trim_start_matches(is_gap);
            if rest.is_empty() {
                break;
            }
            let mut exclude = false;
            if let Some(r) = rest.strip_prefix('-') {
                rest = r;
                // Standing alone, as between the halves of a title, it means nothing.
                if r.is_empty() || r.starts_with(is_gap) {
                    continue;
                }
                exclude = true;
            }
            let mut field = None;
            if let Some((r, f)) = FIELDS.iter().find_map(|(name, f)| Some((rest.strip_prefix(name)?, *f))) {
                rest = r.trim_start();
                // "tag: romance" means the same as "tag:romance". But when another term follows the
                // space, the field is only half typed and that term stands on its own.
                if rest.len() != r.len() && (rest.starts_with('-') || FIELDS.iter().any(|(name, _)| rest.starts_with(name))) {
                    continue;
                }
                field = Some(f);
                if let Some(r) = rest.strip_prefix('-') {
                    rest = r;
                    if r.is_empty() || r.starts_with(is_gap) {
                        continue;
                    }
                    exclude = true;
                }
            }
            let text = match rest.strip_prefix('"') {
                // Still being typed when there's no closing quote: the phrase runs to the end.
                Some(r) => {
                    let (phrase, after) = r.split_once('"').unwrap_or((r, ""));
                    rest = after;
                    phrase.trim()
                }
                None => {
                    let (word, after) = rest.split_at(rest.find(is_gap).unwrap_or(rest.len()));
                    rest = after;
                    word
                }
            };
            if !text.is_empty() {
                terms.push(Term { field, exclude, text: text.to_owned() });
            }
        }
        Self { terms, whole }
    }

    pub fn is_empty(&self) -> bool {
        self.whole.is_empty()
    }

    pub fn matches(&self, m: &SearchText) -> bool {
        self.terms.iter().all(|t| m.has(t.field, &t.text) != t.exclude) || self.whole_in_title(m)
    }

    fn whole_in_title(&self, m: &SearchText) -> bool {
        // "-hero" is there to leave out "Anti-Hero", so a leading dash only counts where a word starts.
        let starts_word = |t: &str, at: usize| t[..at].chars().next_back().is_none_or(char::is_whitespace);
        m.titles.iter().any(|t| {
            if self.whole.starts_with('-') { t.match_indices(&self.whole).any(|(at, _)| starts_word(t, at)) } else { t.contains(&self.whole) }
        })
    }

    /// Whether the title alone has every plain word: these are listed first, as descriptions
    /// match a lot.
    pub fn in_title(&self, m: &SearchText) -> bool {
        self.terms.iter().filter(|t| t.field.is_none() && !t.exclude).all(|t| m.has(Some(Field::Title), &t.text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text() -> SearchText {
        let m = LibraryEntry {
            title: "A Sword Made of Spring".into(),
            source_title: "Haru no Ken".into(),
            author: Some("Mori Kaoru".into()),
            artist: Some("Someone Else".into()),
            description: Some("Not a comedy, whatever they say.".into()),
            genre: vec!["Romance".into(), "Slice of Life".into(), "Sci-Fi".into()],
            ..Default::default()
        };
        SearchText::new(&m, "MangaDex")
    }

    fn found(q: &str) -> bool {
        Query::parse(q).matches(&text())
    }

    #[test]
    fn words_phrases_exclusions_and_fields() {
        for q in [
            "", "  ", "spring", "SPRING sword", "sword, spring", "haru", "sword haru", "\"made of spring\"", "kaoru", "mangadex",
            "comedy", "romance", "-horror", "sword -horror", "tag:romance", "tags:romance", "Tag:\"slice of life\"", "-tag:comedy",
            "author:mori", "author:\"mori kaoru\" -artist:mori", "artist:else", "source:mangadex", "title:ken", "sci-fi",
        ] {
            assert!(found(q), "{q}");
        }
        for q in [
            "autumn", "sword autumn", "\"spring sword\"", "-comedy", "sword -spring", "-\"made of spring\"", "tag:comedy", "tag:sword",
            "-tag:romance", "-tag:\"slice of life\"", "author:else", "-source:mangadex", "title:romance", "tag:romance -tag:sci-fi",
        ] {
            assert!(!found(q), "{q}");
        }
    }

    #[test]
    fn half_typed_searches_dont_empty_the_library() {
        for q in ["-", "sword -", "\"", "\"made of", "tag:", "-tag:", "-tag:\"", "tag:\"slice o", "\"\"", ",", "sword,"] {
            assert!(found(q), "{q}");
        }
        // The space after the colon doesn't turn it round into asking for romance.
        assert!(found("tag: romance") && !found("-tag: romance"));
    }

    #[test]
    fn a_title_that_looks_like_a_search_is_found() {
        for title in [
            "Re:Zero - Starting Life", "Fate - Zero", "Sci-Fi Harry", "Source: Unknown", "Tag: You're It", "-SINS-", "1,000 Nights", "\"Quoted\" Hero",
            "6\" Under", "Artist:", "- A -", "ÉTÉ",
        ] {
            let t = SearchText::new(&LibraryEntry { title: title.into(), ..Default::default() }, "");
            // Also at every step of typing it, as today.
            for end in title.char_indices().map(|(i, c)| i + c.len_utf8()) {
                assert!(Query::parse(&title[..end]).matches(&t), "{title}: {}", &title[..end]);
            }
        }
    }

    #[test]
    fn an_exclusion_reaches_into_hyphenated_titles() {
        let found = |title: &str, q: &str| {
            Query::parse(q).matches(&SearchText::new(&LibraryEntry { title: title.into(), ..Default::default() }, ""))
        };
        assert!(!found("Anti-Hero Academy", "-hero") && !found("Rom-Comedy Days", "days -comedy"));
        assert!(found("Anti-Hero Academy", "anti-hero") && found("Anti-Hero Academy", "\"-hero\""));
        // A title that has the dash itself is still found by typing it.
        assert!(found("-SINS-", "-sins") && found("Case -Zero-", "-zero-"));
    }

    #[test]
    fn a_field_in_front_of_an_exclusion_keeps_it_one() {
        for q in ["tag:-horror", "tag: -horror", "-tag:-horror", "author: -tag:horror", "-author: -tag:horror", "author: tag:romance", "tag:-", "tag:- sword"] {
            assert!(found(q), "{q}");
        }
        for q in ["tag:-romance", "tag: -romance", "-author: -tag:romance", "author: tag:horror", "tag:-\"slice of life\""] {
            assert!(!found(q), "{q}");
        }
    }

    #[test]
    fn title_matches_are_told_apart() {
        let q = |q: &str| Query::parse(q).in_title(&text());
        assert!(q("spring sword") && q("haru") && q("spring tag:romance -horror"));
        assert!(!q("comedy") && !q("spring kaoru"));
    }
}
