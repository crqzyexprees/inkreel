//! Reading Modes, stored exactly like Mihon (`viewer_flags & 0x7`) so a manga's mode carries
//! between the phone and the desktop through Backups.

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReadingMode {
    LeftToRight = 1,
    RightToLeft = 2,
    Vertical = 3,
    Webtoon = 4,
    ContinuousVertical = 5,
}

pub const MASK: i32 = 0x7;

impl ReadingMode {
    pub const ALL: [ReadingMode; 5] = [
        ReadingMode::RightToLeft,
        ReadingMode::LeftToRight,
        ReadingMode::Vertical,
        ReadingMode::Webtoon,
        ReadingMode::ContinuousVertical,
    ];

    pub fn from_flags(flags: i32) -> Option<Self> {
        Some(match flags & MASK {
            1 => Self::LeftToRight,
            2 => Self::RightToLeft,
            3 => Self::Vertical,
            4 => Self::Webtoon,
            5 => Self::ContinuousVertical,
            _ => return None,
        })
    }

    /// Replace the mode bits of existing flags (other bits, e.g. orientation, are kept).
    pub fn apply(self, flags: Option<i32>) -> i32 {
        (flags.unwrap_or(0) & !MASK) | self as i32
    }

    pub fn is_paged(self) -> bool {
        matches!(self, Self::LeftToRight | Self::RightToLeft | Self::Vertical)
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::LeftToRight => "ltr",
            Self::RightToLeft => "rtl",
            Self::Vertical => "vertical",
            Self::Webtoon => "webtoon",
            Self::ContinuousVertical => "continuous",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.key() == key)
    }
}

impl fmt::Display for ReadingMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::LeftToRight => "Paged (left to right)",
            Self::RightToLeft => "Paged (right to left)",
            Self::Vertical => "Paged (vertical)",
            Self::Webtoon => "Webtoon",
            Self::ContinuousVertical => "Continuous vertical",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_other_bits() {
        let flags = 0x18 | 2; // orientation bits + RTL
        let new = ReadingMode::Webtoon.apply(Some(flags));
        assert_eq!(new, 0x18 | 4);
        assert_eq!(ReadingMode::from_flags(new), Some(ReadingMode::Webtoon));
        assert_eq!(ReadingMode::from_flags(0), None);
    }
}
