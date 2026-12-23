//! What Inkreel asks of an extension engine, so either engine can stand behind the app:
//! the bundled Suwayomi-Server ([`Client`], the default) or Inkreel's own small engine
//! ([`SlimClient`], used when `INKREEL_ENGINE=slim` until parity is shown).

use crate::{
    Client, FilterList, Listing, MangaPage, PrefChange, Result, RunnerChapter, RunnerManga, SlimClient, SourceInfo,
    SourcePreference,
};

/// Which engine to run. The old one stays the default.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum EngineKind {
    #[default]
    Suwayomi,
    Slim,
}

impl EngineKind {
    /// `INKREEL_ENGINE=slim` picks the small engine; anything else the bundled one.
    pub fn from_env() -> Self {
        match std::env::var("INKREEL_ENGINE").as_deref() {
            Ok("slim") => Self::Slim,
            _ => Self::Suwayomi,
        }
    }
}

/// Browse, search, details, chapters, pages, images, covers and Source settings.
#[allow(async_fn_in_trait)]
pub trait SourceEngine: Clone + Send + Sync + 'static {
    async fn sources(&self) -> Result<Vec<SourceInfo>>;
    async fn browse(&self, source: i64, listing: Listing, page: u32, query: Option<&str>) -> Result<MangaPage>;
    async fn source_filters(&self, source: i64) -> Result<FilterList>;
    async fn search_filtered(&self, source: i64, page: u32, query: &str, filters: &FilterList) -> Result<MangaPage>;
    /// The engine's manga for (source, url), making it known first if needed.
    async fn resolve_manga(&self, source: i64, url: &str, title: &str) -> Result<RunnerManga>;
    async fn fetch_manga(&self, id: i64, details: bool, chapters: bool) -> Result<(RunnerManga, Vec<RunnerChapter>)>;
    async fn manga_web_url(&self, id: i64) -> Result<Option<String>>;
    /// Page image paths for a chapter; fetch each with [`SourceEngine::get_bytes`].
    async fn chapter_pages(&self, chapter_id: i64) -> Result<Vec<String>>;
    async fn get_bytes(&self, path: &str) -> Result<Vec<u8>>;
    async fn thumbnail(&self, manga_id: i64) -> Result<Vec<u8>>;
    async fn source_preferences(&self, source: i64) -> Result<Vec<SourcePreference>>;
    async fn set_source_preference(&self, source: i64, position: usize, change: &PrefChange) -> Result<Vec<SourcePreference>>;
}

macro_rules! forward {
    ($ty:ty) => {
        impl SourceEngine for $ty {
            async fn sources(&self) -> Result<Vec<SourceInfo>> { <$ty>::sources(self).await }
            async fn browse(&self, source: i64, listing: Listing, page: u32, query: Option<&str>) -> Result<MangaPage> {
                <$ty>::browse(self, source, listing, page, query).await
            }
            async fn source_filters(&self, source: i64) -> Result<FilterList> { <$ty>::source_filters(self, source).await }
            async fn search_filtered(&self, source: i64, page: u32, query: &str, filters: &FilterList) -> Result<MangaPage> {
                <$ty>::search_filtered(self, source, page, query, filters).await
            }
            async fn resolve_manga(&self, source: i64, url: &str, title: &str) -> Result<RunnerManga> {
                <$ty>::resolve_manga(self, source, url, title).await
            }
            async fn fetch_manga(&self, id: i64, details: bool, chapters: bool) -> Result<(RunnerManga, Vec<RunnerChapter>)> {
                <$ty>::fetch_manga(self, id, details, chapters).await
            }
            async fn manga_web_url(&self, id: i64) -> Result<Option<String>> { <$ty>::manga_web_url(self, id).await }
            async fn chapter_pages(&self, chapter_id: i64) -> Result<Vec<String>> { <$ty>::chapter_pages(self, chapter_id).await }
            async fn get_bytes(&self, path: &str) -> Result<Vec<u8>> { <$ty>::get_bytes(self, path).await }
            async fn thumbnail(&self, manga_id: i64) -> Result<Vec<u8>> { <$ty>::thumbnail(self, manga_id).await }
            async fn source_preferences(&self, source: i64) -> Result<Vec<SourcePreference>> {
                <$ty>::source_preferences(self, source).await
            }
            async fn set_source_preference(&self, source: i64, position: usize, change: &PrefChange) -> Result<Vec<SourcePreference>> {
                <$ty>::set_source_preference(self, source, position, change).await
            }
        }
    };
}
forward!(Client);
forward!(SlimClient);

/// Either engine behind one type, for code that picks at run time.
#[derive(Clone)]
pub enum AnyEngine {
    Suwayomi(Client),
    Slim(SlimClient),
}

macro_rules! each {
    ($self:ident, $e:ident => $body:expr) => {
        match $self {
            AnyEngine::Suwayomi($e) => $body,
            AnyEngine::Slim($e) => $body,
        }
    };
}

impl SourceEngine for AnyEngine {
    async fn sources(&self) -> Result<Vec<SourceInfo>> { each!(self, e => e.sources().await) }
    async fn browse(&self, source: i64, listing: Listing, page: u32, query: Option<&str>) -> Result<MangaPage> {
        each!(self, e => e.browse(source, listing, page, query).await)
    }
    async fn source_filters(&self, source: i64) -> Result<FilterList> { each!(self, e => e.source_filters(source).await) }
    async fn search_filtered(&self, source: i64, page: u32, query: &str, filters: &FilterList) -> Result<MangaPage> {
        each!(self, e => e.search_filtered(source, page, query, filters).await)
    }
    async fn resolve_manga(&self, source: i64, url: &str, title: &str) -> Result<RunnerManga> {
        each!(self, e => e.resolve_manga(source, url, title).await)
    }
    async fn fetch_manga(&self, id: i64, details: bool, chapters: bool) -> Result<(RunnerManga, Vec<RunnerChapter>)> {
        each!(self, e => e.fetch_manga(id, details, chapters).await)
    }
    async fn manga_web_url(&self, id: i64) -> Result<Option<String>> { each!(self, e => e.manga_web_url(id).await) }
    async fn chapter_pages(&self, chapter_id: i64) -> Result<Vec<String>> { each!(self, e => e.chapter_pages(chapter_id).await) }
    async fn get_bytes(&self, path: &str) -> Result<Vec<u8>> { each!(self, e => e.get_bytes(path).await) }
    async fn thumbnail(&self, manga_id: i64) -> Result<Vec<u8>> { each!(self, e => e.thumbnail(manga_id).await) }
    async fn source_preferences(&self, source: i64) -> Result<Vec<SourcePreference>> {
        each!(self, e => e.source_preferences(source).await)
    }
    async fn set_source_preference(&self, source: i64, position: usize, change: &PrefChange) -> Result<Vec<SourcePreference>> {
        each!(self, e => e.set_source_preference(source, position, change).await)
    }
}

/// The same calls as inherent methods, so the app can hold an `AnyEngine` where it held a `Client`.
macro_rules! inherent {
    ($( fn $name:ident(&self $(, $a:ident : $t:ty)*) -> $r:ty; )*) => {
        impl AnyEngine {
            $( pub async fn $name(&self $(, $a: $t)*) -> $r { each!(self, e => e.$name($($a),*).await) } )*
        }
    };
}
inherent! {
    fn sources(&self) -> Result<Vec<SourceInfo>>;
    fn browse(&self, source: i64, listing: Listing, page: u32, query: Option<&str>) -> Result<MangaPage>;
    fn source_filters(&self, source: i64) -> Result<FilterList>;
    fn search_filtered(&self, source: i64, page: u32, query: &str, filters: &FilterList) -> Result<MangaPage>;
    fn resolve_manga(&self, source: i64, url: &str, title: &str) -> Result<RunnerManga>;
    fn find_manga(&self, source: i64, url: &str) -> Result<Option<RunnerManga>>;
    fn introduce(&self, manga: &[(i64, String, String)]) -> Result<()>;
    fn fetch_manga(&self, id: i64, details: bool, chapters: bool) -> Result<(RunnerManga, Vec<RunnerChapter>)>;
    fn manga_web_url(&self, id: i64) -> Result<Option<String>>;
    fn chapter_pages(&self, chapter_id: i64) -> Result<Vec<String>>;
    fn get_bytes(&self, path: &str) -> Result<Vec<u8>>;
    fn thumbnail(&self, manga_id: i64) -> Result<Vec<u8>>;
    fn source_preferences(&self, source: i64) -> Result<Vec<SourcePreference>>;
    fn set_source_preference(&self, source: i64, position: usize, change: &PrefChange) -> Result<Vec<SourcePreference>>;
    fn add_repo(&self, index_url: &str) -> Result<()>;
    fn refresh_extensions(&self) -> Result<Vec<crate::Extension>>;
    fn extensions(&self) -> Result<Vec<crate::Extension>>;
    fn install_extension(&self, pkg: &str) -> Result<()>;
    fn uninstall_extension(&self, pkg: &str) -> Result<()>;
    fn update_extensions(&self, pkgs: &[String]) -> Result<()>;
}

/// A running engine of either kind.
pub enum AnyRunner {
    Suwayomi(crate::Runner),
    Slim(crate::SlimRunner),
}

impl AnyRunner {
    /// Start the engine `INKREEL_ENGINE` asks for (the bundled Suwayomi unless it says `slim`).
    /// The small engine's jar is `INKREEL_ENGINE_JAR`, or `inkreel-engine.jar` beside the Suwayomi jar.
    pub async fn start(cfg: &crate::RunnerConfig) -> Result<Self> {
        match EngineKind::from_env() {
            EngineKind::Suwayomi => Ok(Self::Suwayomi(crate::Runner::start(cfg).await?)),
            EngineKind::Slim => {
                let jar = std::env::var_os("INKREEL_ENGINE_JAR")
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(|| cfg.runtime.jar.with_file_name("inkreel-engine.jar"));
                if !jar.is_file() {
                    return Err(crate::Error::StartFailed(format!("{} is missing", jar.display())));
                }
                let slim = crate::SlimConfig::new(cfg.runtime.java.clone(), jar, cfg.root_dir.clone());
                let r = crate::SlimRunner::start(&slim).await?;
                tracing::info!(ready_ms = r.ready_ms, "small extension engine ready");
                Ok(Self::Slim(r))
            }
        }
    }

    pub fn client(&self) -> AnyEngine {
        match self {
            Self::Suwayomi(r) => AnyEngine::Suwayomi(r.client().clone()),
            Self::Slim(r) => AnyEngine::Slim(r.client().clone()),
        }
    }

    pub fn is_alive(&mut self) -> bool {
        match self {
            Self::Suwayomi(r) => r.is_alive(),
            Self::Slim(r) => r.is_alive(),
        }
    }

    pub fn stop_in_background(self) {
        match self {
            Self::Suwayomi(r) => r.stop_in_background(),
            Self::Slim(_) => {} // dropping it ends it; it keeps nothing that needs a clean close
        }
    }

    pub async fn stop(self) {
        match self {
            Self::Suwayomi(r) => r.stop().await,
            Self::Slim(r) => r.stop().await,
        }
    }
}

impl std::fmt::Debug for AnyEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Suwayomi(_) => "AnyEngine::Suwayomi",
            Self::Slim(_) => "AnyEngine::Slim",
        })
    }
}
