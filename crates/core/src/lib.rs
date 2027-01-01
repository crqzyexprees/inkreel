//! Inkreel's own data: Profiles and everything each Profile owns (ADR 0002).
//!
//! Layout on disk (under the data dir, e.g. `~/.local/share/inkreel`):
//!
//! ```text
//! app.db                     Profiles (name, optional PIN hash)
//! profiles/<id>/profile.db   one Profile's Library, chapters, history, categories, trackers, repos
//! profiles/<id>/covers/      that Profile's cover cache
//! profiles/<id>/custom_covers/  covers the person picked (Edit info)
//! profiles/<id>/runner/      that Profile's extension runner data (Extensions + Source settings)
//! ```

pub mod backup;
pub mod chapter_view;
pub mod edit;
pub mod feed;
pub mod library;
pub mod local;
pub mod merge;
pub mod migrate;
pub mod novel;
pub mod profiles;
pub mod saved_search;
mod schema;
pub mod watch;

use std::path::{Path, PathBuf};

pub use chapter_view::{ChapterFilter, ChapterSort, ChapterView};
pub use edit::{CustomCover, MangaEdit};
pub use library::{Category, ChapterInfo, LibraryEntry, ProfileStore};
pub use merge::{Duplicates, Earlier, MERGED_SOURCE, MergeSource, Merged};
pub use profiles::{Profile, Profiles};
pub use watch::UpdateFailure;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Db(#[from] rusqlite::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Backup(#[from] tachibk::Error),
    #[error("a Profile named \"{0}\" already exists")]
    ProfileExists(String),
    #[error("Profile names can't be empty")]
    EmptyName,
    #[error("PIN must be 4–6 digits")]
    BadPin,
    #[error("wrong PIN")]
    WrongPin,
    #[error("{0}")]
    Sync(String),
    /// Why two manga couldn't be merged, in words for the person.
    #[error("{0}")]
    Merge(String),
    #[error("no such Profile")]
    NoSuchProfile,
    #[error("a hidden Profile needs a PIN")]
    HiddenNeedsPin,
    #[error("too many wrong tries; try again in {0} s")]
    TooManyTries(u64),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Root of all Inkreel data.
#[derive(Clone, Debug)]
pub struct DataDir(PathBuf);

impl DataDir {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self(path.into())
    }

    /// The platform default (`$XDG_DATA_HOME/inkreel` on Linux, `%APPDATA%\inkreel` on Windows).
    /// `INKREEL_DATA_DIR` overrides it.
    pub fn default_location() -> Self {
        if let Some(dir) = std::env::var_os("INKREEL_DATA_DIR") {
            return Self(dir.into());
        }
        let dirs = directories::ProjectDirs::from("", "", "inkreel").expect("no home directory");
        Self(dirs.data_dir().to_path_buf())
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn profile_dir(&self, id: i64) -> PathBuf {
        self.0.join("profiles").join(id.to_string())
    }
}

pub fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}
pub mod sync;
