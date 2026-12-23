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
