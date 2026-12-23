//! The JVM extension runner (ADR 0001, 0002, 0003).
//!
//! Mihon extensions are Android/JVM code, so they run inside Suwayomi-Server. Inkreel treats it
//! as a *stateless source runner*: it owns no user data, runs single-user on localhost, and each
//! Profile gets its own runner directory (its own Extensions and Source settings). Only one runner
//! runs at a time, for the open Profile.

mod api;
mod engine;
mod phone_settings;
mod process;
pub(crate) mod repo;
mod runtime;
mod saved_filters;
mod slim;
mod source_config;

pub use api::*;
pub use engine::{AnyEngine, AnyRunner, EngineKind, SourceEngine};
pub use slim::{SlimClient, SlimConfig, SlimRunner};
pub use phone_settings::{changed_source_settings, saved_setting_keys, source_settings_file, write_phone_source_settings};
pub use process::{Runner, RunnerConfig};
pub use repo::{RepoExtension, repo_extensions};
pub use runtime::{Runtime, SUWAYOMI_VERSION};
pub use source_config::*;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Java was not found. Install Java 21 or newer (on Fedora: `sudo dnf install java-21-openjdk`).")]
    JavaMissing,
    #[error("the extension runner did not start: {0}")]
    StartFailed(String),
    #[error("network error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("{0}")]
    Api(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("download checksum mismatch for {0}")]
    Checksum(String),
    #[error(transparent)]
    Backup(#[from] tachibk::Error),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
