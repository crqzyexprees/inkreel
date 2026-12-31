//! Similar titles on a manga's page: what else its own Source has under the words of its
//! title (Komikku's "related by search"), and what AniList's readers also liked.
//!
//! Nothing here is stored. Nothing is asked for until the section is opened (or the person
//! chose automatic loading), and nothing goes to AniList when its switch is off.

use inkreel_runner::RunnerManga;
use serde::Deserialize;

/// Searches by keyword on top of the whole-title one. Komikku searches every keyword; this
/// spares the Source.
pub const MAX_KEYWORDS: usize = 4;
pub const MAX_RESULTS: usize = 30;

/// Words that say nothing about a title.
const FILLER: [&str; 14] = ["the", "of", "and", "to", "in", "a", "an", "no", "wa", "ni", "ga", "wo", "de", "na"];

/// Punctuation that separates words (Komikku's `stripKeywordForRelatedMangas`).
const PUNCTUATION: &str = "!~#$%^&*+_|/\\,?:;'\"<>(){}[]。、！？「」『』（）・：；～";

/// The words of a title worth searching for: lowercased, without punctuation, numbers, single
/// characters and filler words; the longest first (then in the title's order), at most four.
pub fn keywords(title: &str) -> Vec<String> {
    let spaced: String = title.chars().map(|c| if PUNCTUATION.contains(c) { ' ' } else { c }).collect();
    // A dash or a full stop only separates words when it stands apart from them.
    let spaced = spaced.replace(" - ", " ").replace(" .", " ").replace(". ", " ");
    let mut words: Vec<String> = Vec::new();
    for w in spaced.split_whitespace() {
        let w = w.to_lowercase();
        let number = w.chars().all(|c| c.is_ascii_digit());
        if w.chars().count() > 1 && !number && !FILLER.contains(&w.as_str()) && !words.contains(&w) {
            words.push(w);
        }
    }
    // Stable: equally long words stay in the title's order.
    words.sort_by_key(|w| std::cmp::Reverse(w.chars().count()));
    words.truncate(MAX_KEYWORDS);
    words
}

/// The searches to run on the manga's Source: its whole title, then each keyword that isn't
/// the whole title again.
pub fn queries(title: &str) -> Vec<String> {
    let title = title.trim();
    if title.is_empty() {
        return Vec::new();
    }
    let mut out = vec![title.to_owned()];
    out.extend(keywords(title).into_iter().filter(|k| *k != title.to_lowercase()));
    out
}

/// One list from every search's results (`found[i]` answers `queries[i]`): without the manga
/// itself and repeats; what the most searches found first, then what the whole title found,
/// then in the order seen. At most [`MAX_RESULTS`].
pub fn rank(found: Vec<Vec<RunnerManga>>, own_url: &str) -> Vec<RunnerManga> {
    struct Hit {
        manga: RunnerManga,
        searches: usize,
        whole_title: bool,
    }
    let mut hits: Vec<Hit> = Vec::new();
    for (i, list) in found.into_iter().enumerate() {
        let mut in_this_search = std::collections::HashSet::new();
        for m in list {
            if m.url == own_url || !in_this_search.insert(m.url.clone()) {
                continue;
            }
            match hits.iter_mut().find(|h| h.manga.url == m.url) {
                Some(h) => h.searches += 1,
                None => hits.push(Hit { manga: m, searches: 1, whole_title: i == 0 }),
            }
        }
    }
    hits.sort_by_key(|h| (std::cmp::Reverse(h.searches), !h.whole_title));
    hits.truncate(MAX_RESULTS);
    hits.into_iter().map(|h| h.manga).collect()
}

// ---- AniList ----------------------------------------------------------------------------

const ANILIST_URL: &str = "https://graphql.anilist.co";
const ANILIST_QUERY: &str = "query($s: String) { Media(search: $s, type: MANGA) { id isAdult siteUrl title { romaji english native } \
recommendations(sort: RATING_DESC, perPage: 20) { nodes { rating mediaRecommendation { \
id isAdult format siteUrl title { romaji english native } coverImage { large } } } } } }";

/// A title AniList's readers also liked: a name and a picture, not yet a manga on a Source.
#[derive(Clone, Debug, PartialEq)]
pub struct Recommended {
    pub title: String,
    pub cover: Option<String>,
    pub site_url: String,
    pub adult: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AniList {
    /// The entry AniList matched to the title asked for: shown, so a wrong match is plain.
    pub matched: String,
    pub list: Vec<Recommended>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AniListError {
    /// AniList has no manga by that title.
    Unknown,
    /// Its limit (30 requests a minute) was reached.
    TooMany,
    Other(String),
}

impl AniListError {
    /// Whether asking again could help.
    pub fn can_retry(&self) -> bool {
        !matches!(self, AniListError::Unknown)
    }
}

impl std::fmt::Display for AniListError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AniListError::Unknown => f.write_str("AniList doesn't know this title."),
            AniListError::TooMany => f.write_str("AniList is taking a breather (too many requests). Try again in a minute."),
            AniListError::Other(e) => write!(f, "Couldn't ask AniList: {e}"),
        }
    }
}

#[derive(Deserialize)]
struct Titles {
    romaji: Option<String>,
    english: Option<String>,
    native: Option<String>,
}

impl Titles {
    fn shown(self) -> Option<String> {
        [self.english, self.romaji, self.native].into_iter().flatten().map(|t| t.trim().to_owned()).find(|t| !t.is_empty())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Media {
    id: i64,
    #[serde(default)]
    is_adult: bool,
    #[serde(default)]
    site_url: Option<String>,
    title: Titles,
    #[serde(default)]
    cover_image: Option<Cover>,
    #[serde(default)]
    recommendations: Option<Nodes>,
}

#[derive(Deserialize)]
struct Cover {
    large: Option<String>,
}

#[derive(Deserialize)]
struct Nodes {
    #[serde(default)]
    nodes: Vec<Node>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Node {
    #[serde(default)]
    rating: i64,
    media_recommendation: Option<Media>,
}

#[derive(Deserialize)]
struct Answer {
    data: Option<Data>,
    #[serde(default)]
    errors: Vec<ApiError>,
}

#[derive(Deserialize)]
struct Data {
    #[serde(rename = "Media")]
    media: Option<Media>,
}

#[derive(Deserialize)]
struct ApiError {
    #[serde(default)]
    message: String,
    #[serde(default)]
    status: i64,
}

/// AniList's answer as the row shows it. Entries that were removed (null), that nobody rated
/// up, the matched manga itself, repeats, and (with 18+ hidden) adult ones are left out.
pub fn parse_anilist(body: &str, show_adult: bool) -> Result<AniList, AniListError> {
    let answer: Answer = serde_json::from_str(body).map_err(|e| AniListError::Other(format!("unexpected answer ({e})")))?;
    let Some(media) = answer.data.and_then(|d| d.media) else {
        return Err(match answer.errors.first() {
            Some(e) if e.status == 404 => AniListError::Unknown,
            Some(e) if e.status == 429 => AniListError::TooMany,
            Some(e) if !e.message.is_empty() => AniListError::Other(e.message.clone()),
            _ => AniListError::Unknown,
        });
    };
    let own = media.id;
    let matched = media.title.shown().unwrap_or_default();
    let mut seen = std::collections::HashSet::new();
    let list = media
        .recommendations
        .map(|r| r.nodes)
        .unwrap_or_default()
        .into_iter()
        .filter(|n| n.rating >= 1)
        .filter_map(|n| n.media_recommendation)
        .filter(|m| m.id != own && (show_adult || !m.is_adult) && seen.insert(m.id))
        .filter_map(|m| {
            Some(Recommended {
                adult: m.is_adult,
                site_url: m.site_url.unwrap_or_default(),
                cover: m.cover_image.and_then(|c| c.large).filter(|u| u.starts_with("http")),
                title: m.title.shown()?,
            })
        })
        .collect();
    Ok(AniList { matched, list })
}

static ANILIST_HTTP: std::sync::LazyLock<reqwest::Client> = std::sync::LazyLock::new(|| {
    reqwest::Client::builder()
        // The app and its version: nothing about the person.
        .user_agent(concat!("Inkreel/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(20))
        .connect_timeout(std::time::Duration::from_secs(10))
        .build()
        .unwrap_or_default()
});

/// Ask AniList what readers of the manga called `title` also liked. One request; the title is
/// all that's sent.
pub async fn anilist(title: String, show_adult: bool) -> Result<AniList, AniListError> {
    let body = serde_json::json!({ "query": ANILIST_QUERY, "variables": { "s": title } }).to_string();
    let resp = ANILIST_HTTP
        .post(ANILIST_URL)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .body(body)
        .send()
        .await
        .map_err(|e| AniListError::Other(if e.is_timeout() { "it took too long".to_owned() } else { "no connection".to_owned() }))?;
    let status = resp.status().as_u16();
    match status {
        404 => return Err(AniListError::Unknown),
        429 => return Err(AniListError::TooMany),
        _ => {}
    }
    let text = resp.text().await.map_err(|e| AniListError::Other(e.to_string()))?;
    match parse_anilist(&text, show_adult) {
        Err(AniListError::Other(_)) if !(200..300).contains(&status) => Err(AniListError::Other(format!("HTTP {status}"))),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manga(id: i64, url: &str) -> RunnerManga {
        serde_json::from_value(serde_json::json!({ "id": id, "sourceId": "1", "url": url, "title": url })).unwrap()
    }

    fn urls(list: &[RunnerManga]) -> Vec<&str> {
        list.iter().map(|m| m.url.as_str()).collect()
    }

    #[test]
    fn keywords_drop_punctuation_numbers_and_filler() {
        // A hyphen inside a word stays, as in Komikku.
        assert_eq!(keywords("The Rising of the Shield Hero 2: Re-Start!"), ["re-start", "rising", "shield", "hero"]);
        assert_eq!(keywords("Kaguya-sama wa Kokurasetai - Tensai-tachi no Renai Zunousen"), ["tensai-tachi", "kaguya-sama", "kokurasetai", "zunousen"]);
        assert_eq!(keywords("A [B] (c) \"x\" 100"), Vec::<String>::new());
        assert_eq!(keywords("Dr. Stone"), ["stone", "dr"]);
        assert_eq!(keywords("Spy × Family: Spy"), ["family", "spy"], "a repeated word once");
    }

    #[test]
    fn keywords_are_capped_at_four_longest_first() {
        let k = keywords("One Two Three Four Fives Sixes Sevens");
        assert_eq!(k, ["sevens", "three", "fives", "sixes"]);
    }

    #[test]
    fn a_one_word_title_searches_once() {
        assert_eq!(queries("Bleach"), ["Bleach"]);
        assert_eq!(queries(" Solo Leveling "), ["Solo Leveling", "leveling", "solo"]);
    }

    #[test]
    fn a_title_of_numbers_or_japanese_is_one_search() {
        assert_eq!(queries("20"), ["20"]);
        assert_eq!(queries("進撃の巨人"), ["進撃の巨人"]);
        assert_eq!(queries("  "), Vec::<String>::new());
        assert!(queries("薬屋のひとりごと 〜猫猫の後宮謎解き手帳〜").len() <= 1 + MAX_KEYWORDS);
    }

    #[test]
    fn rank_puts_the_most_found_first_and_leaves_itself_out() {
        let found = vec![
            vec![manga(1, "/self"), manga(2, "/sequel"), manga(3, "/whole-only")],
            vec![manga(4, "/word-only"), manga(5, "/twice"), manga(5, "/twice")],
            vec![manga(5, "/twice"), manga(2, "/sequel"), manga(1, "/self")],
            vec![manga(2, "/sequel")],
        ];
        let out = rank(found, "/self");
        assert_eq!(urls(&out), ["/sequel", "/twice", "/whole-only", "/word-only"]);
        assert_eq!(out[0].id, 2);
    }

    #[test]
    fn rank_stops_at_thirty() {
        let found = vec![(0..50).map(|i| manga(i, &format!("/m/{i}"))).collect()];
        assert_eq!(rank(found, "/none").len(), MAX_RESULTS);
        assert!(rank(Vec::new(), "/none").is_empty());
    }

    const SAMPLE: &str = include_str!("similar_anilist_sample.json");

    #[test]
    fn anilist_sample_is_read() {
        let a = parse_anilist(SAMPLE, true).unwrap();
        assert_eq!(a.matched, "One Piece");
        let titles: Vec<_> = a.list.iter().map(|r| r.title.as_str()).collect();
        // In AniList's order; the removed entry, the unrated one, One Piece itself and the
        // repeat are gone. Without an English title the romaji one is shown.
        assert_eq!(titles, ["Hunter x Hunter", "Dragon Ball", "Adults Only", "FAIRY TAIL"]);
        assert_eq!(a.list[0].cover.as_deref(), Some("https://s4.anilist.co/file/anilistcdn/media/manga/cover/medium/bx30026-uCvXMudMzmwI.jpg"));
        assert_eq!(a.list[0].site_url, "https://anilist.co/manga/30026");
        assert_eq!(a.list[3].cover, None);
    }

    #[test]
    fn adult_entries_follow_the_18_plus_switch() {
        let a = parse_anilist(SAMPLE, false).unwrap();
        assert!(a.list.iter().all(|r| !r.adult));
        assert_eq!(a.list.len(), 3);
    }

    #[test]
    fn an_error_body_is_unknown_or_other() {
        let unknown = r#"{"errors":[{"message":"Not Found.","status":404,"locations":[{"line":1,"column":20}]}],"data":{"Media":null}}"#;
        assert_eq!(parse_anilist(unknown, true), Err(AniListError::Unknown));
        let busy = r#"{"errors":[{"message":"Too Many Requests.","status":429}],"data":null}"#;
        assert_eq!(parse_anilist(busy, true), Err(AniListError::TooMany));
        let other = r#"{"errors":[{"message":"Internal Server Error","status":500}],"data":null}"#;
        assert_eq!(parse_anilist(other, true), Err(AniListError::Other("Internal Server Error".into())));
        assert!(matches!(parse_anilist("<html>", true), Err(AniListError::Other(_))));
        // A manga nobody recommended anything for: matched, with an empty list.
        let none = r#"{"data":{"Media":{"id":1,"title":{"romaji":"X"},"recommendations":{"nodes":[]}}}}"#;
        assert_eq!(parse_anilist(none, true), Ok(AniList { matched: "X".into(), list: vec![] }));
        assert!(!AniListError::Unknown.can_retry() && AniListError::TooMany.can_retry());
    }

    #[tokio::test]
    #[ignore = "network"]
    async fn live_anilist() {
        let a = anilist("One Piece".into(), false).await.unwrap();
        assert!(a.matched.to_lowercase().contains("one piece"), "{}", a.matched);
        assert!(!a.list.is_empty());
        assert_eq!(anilist("zzqqxxnotatitle12345".into(), false).await, Err(AniListError::Unknown));
    }
}
