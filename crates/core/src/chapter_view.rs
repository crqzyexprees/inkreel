//! How a manga's chapter list is sorted and filtered: Mihon's per-manga `chapterFlags`, bit for
//! bit, so the choice round-trips through Backups with the phone.
//!
//! Bits (Mihon `Manga.CHAPTER_*`): 0x1 ascending; 0x2/0x4 only unread/read; 0x8/0x10 only
//! downloaded/not downloaded; 0x20/0x40 only bookmarked/not bookmarked; 0x300 sort key
//! (0 Source order, 0x100 chapter number, 0x200 upload date, 0x300 name). Anything else is kept.

use std::{cmp::Ordering, collections::HashSet};

use crate::ChapterInfo;

const ASC: i64 = 0x1;
const SORT_MASK: i64 = 0x300;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChapterSort {
    Source,
    Number,
    UploadDate,
    Name,
}

impl ChapterSort {
    pub const ALL: [ChapterSort; 4] = [ChapterSort::Source, ChapterSort::Number, ChapterSort::UploadDate, ChapterSort::Name];

    fn bits(self) -> i64 {
        match self {
            ChapterSort::Source => 0,
            ChapterSort::Number => 0x100,
            ChapterSort::UploadDate => 0x200,
            ChapterSort::Name => 0x300,
        }
    }
}

impl std::fmt::Display for ChapterSort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            ChapterSort::Source => "Source order",
            ChapterSort::Number => "Chapter number",
            ChapterSort::UploadDate => "Upload date",
            ChapterSort::Name => "Name",
        })
    }
}

/// The three include/exclude filters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChapterFilter {
    Unread,
    Downloaded,
    Bookmarked,
}

impl ChapterFilter {
    pub const ALL: [ChapterFilter; 3] = [ChapterFilter::Unread, ChapterFilter::Downloaded, ChapterFilter::Bookmarked];

    /// (only these, all but these)
    fn bits(self) -> (i64, i64) {
        match self {
            ChapterFilter::Unread => (0x2, 0x4),
            ChapterFilter::Downloaded => (0x8, 0x10),
            ChapterFilter::Bookmarked => (0x20, 0x40),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ChapterFilter::Unread => "Unread",
            ChapterFilter::Downloaded => "Downloaded",
            ChapterFilter::Bookmarked => "Bookmarked",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChapterView(pub i64);

impl ChapterView {
    pub fn sort(self) -> ChapterSort {
        ChapterSort::ALL.into_iter().find(|s| s.bits() == self.0 & SORT_MASK).unwrap_or(ChapterSort::Source)
    }

    pub fn with_sort(self, sort: ChapterSort) -> Self {
        Self(self.0 & !SORT_MASK | sort.bits())
    }

    /// Mihon's default, "descending": newest / highest / latest / Z first.
    pub fn descending(self) -> bool {
        self.0 & ASC == 0
    }

    pub fn flip(self) -> Self {
        Self(self.0 ^ ASC)
    }

    /// 1 = only chapters it holds for, -1 = only those it doesn't, 0 = ignored.
    pub fn filter(self, f: ChapterFilter) -> i8 {
        let (only, not) = f.bits();
        if self.0 & only != 0 {
            1
        } else if self.0 & not != 0 {
            -1
        } else {
            0
        }
    }

    /// Ignored → only → all but → ignored.
    pub fn cycle(self, f: ChapterFilter) -> Self {
        let (only, not) = f.bits();
        let rest = self.0 & !(only | not);
        Self(match self.filter(f) {
            0 => rest | only,
            1 => rest | not,
            _ => rest,
        })
    }

    pub fn filtered(self) -> bool {
        ChapterFilter::ALL.iter().any(|&f| self.filter(f) != 0)
    }

    pub fn clear_filters(self) -> Self {
        ChapterFilter::ALL.iter().fold(self, |v, f| {
            let (only, not) = f.bits();
            Self(v.0 & !(only | not))
        })
    }

    /// The chapters to show, in order. `chapters` come newest first (Source order).
    pub fn apply<'a>(self, chapters: &'a [ChapterInfo], downloaded: &HashSet<i64>) -> Vec<&'a ChapterInfo> {
        let holds = |f: ChapterFilter, c: &ChapterInfo| match f {
            ChapterFilter::Unread => !c.read,
            ChapterFilter::Downloaded => downloaded.contains(&c.id),
            ChapterFilter::Bookmarked => c.bookmark,
        };
        let mut list: Vec<&ChapterInfo> = chapters
            .iter()
            .filter(|c| {
                ChapterFilter::ALL.iter().all(|&f| match self.filter(f) {
                    1 => holds(f, c),
                    -1 => !holds(f, c),
                    _ => true,
                })
            })
            .collect();
        // Each comparison puts the "descending" order first (as Mihon does).
        let desc = |a: &ChapterInfo, b: &ChapterInfo| -> Ordering {
            match self.sort() {
                ChapterSort::Source => a.source_order.cmp(&b.source_order),
                ChapterSort::Number => b.chapter_number.total_cmp(&a.chapter_number),
                ChapterSort::UploadDate => b.date_upload.cmp(&a.date_upload),
                ChapterSort::Name => natural_cmp(&b.name, &a.name),
            }
        };
        if self.descending() {
            list.sort_by(|a, b| desc(a, b));
        } else {
            list.sort_by(|a, b| desc(b, a));
        }
        list
    }
}

/// Case-insensitive, with runs of digits compared as numbers ("Ch. 9" < "Ch. 10").
fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars<'_>>| {
                    let mut s = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        s.push(c);
                        it.next();
                    }
                    s
                };
                let (na, nb) = (take(&mut a), take(&mut b));
                let (ta, tb) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
                let o = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(x), Some(y)) => {
                let o = x.to_lowercase().cmp(y.to_lowercase());
                if o != Ordering::Equal {
                    return o;
                }
                a.next();
                b.next();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ch(id: i64, name: &str, order: i64, number: f64, date: i64, read: bool, bookmark: bool) -> ChapterInfo {
        ChapterInfo {
            id,
            manga_id: 1,
            url: name.into(),
            name: name.into(),
            scanlator: None,
            read,
            bookmark,
            last_page_read: 0,
            date_upload: date,
            chapter_number: number,
            source_order: order,
        }
    }

    #[test]
    fn mihon_bits_sort_and_filter() {
        // Source order: newest first. Upload dates deliberately disagree with it.
        let chapters = [
            ch(3, "Ch. 10", 0, 10.0, 100, false, false),
            ch(2, "Ch. 9", 1, 9.0, 300, false, true),
            ch(1, "Ch. 1", 2, 1.0, 200, true, false),
        ];
        let dl: HashSet<i64> = [2].into();
        let ids = |v: ChapterView| v.apply(&chapters, &dl).iter().map(|c| c.id).collect::<Vec<_>>();

        let v = ChapterView::default();
        assert_eq!((v.sort(), v.descending()), (ChapterSort::Source, true));
        assert_eq!(ids(v), [3, 2, 1]);
        assert_eq!(ids(v.flip()), [1, 2, 3]);
        assert_eq!(ids(v.with_sort(ChapterSort::UploadDate)), [2, 1, 3]);
        assert_eq!(ids(v.with_sort(ChapterSort::Name)), [3, 2, 1], "natural order: 10 > 9 > 1");
        assert_eq!(ids(v.with_sort(ChapterSort::Number).flip()), [1, 2, 3]);
        assert_eq!(v.with_sort(ChapterSort::Name).0, 0x300);

        let unread = v.cycle(ChapterFilter::Unread);
        assert_eq!((unread.0, ids(unread)), (0x2, vec![3, 2]));
        let read = unread.cycle(ChapterFilter::Unread);
        assert_eq!((read.0, ids(read)), (0x4, vec![1]));
        assert_eq!(read.cycle(ChapterFilter::Unread).0, 0);

        let v = v.cycle(ChapterFilter::Downloaded).cycle(ChapterFilter::Bookmarked).cycle(ChapterFilter::Bookmarked);
        assert_eq!(v.0, 0x8 | 0x40);
        assert!(ids(v).is_empty(), "the only downloaded chapter is bookmarked");
        assert!(v.filtered());
        assert_eq!(v.clear_filters().0, 0);
        // Bits we don't know about (e.g. Mihon's display-by-number) are kept.
        assert_eq!(ChapterView(0x100000).cycle(ChapterFilter::Unread).flip().0, 0x100000 | 0x2 | 0x1);
    }
}
