//! Metadata types, the TMDB provider, and its read-through cache.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::RwLock;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::domain::MetadataProvider;

pub const TMDB_BASE_URL: &str = "https://api.themoviedb.org/3";
pub const DEFAULT_IMAGE_BASE: &str = "https://image.tmdb.org/t/p";
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

pub const SEARCH_TTL_SECONDS: i64 = 6 * 60 * 60;
pub const DETAIL_TTL_SECONDS: i64 = 24 * 60 * 60;
pub const CONFIG_TTL_SECONDS: i64 = 7 * 24 * 60 * 60;

const POSTER_SIZE: &str = "w342";
const BACKDROP_SIZE: &str = "w780";
const STILL_SIZE: &str = "w300";
const PROFILE_SIZE: &str = "w185";
const LOGO_SIZE: &str = "w500";

#[derive(Debug, Default, serde::Deserialize)]
struct TmdbTitleImages {
    #[serde(default)]
    logos: Vec<TmdbLogo>,
}

#[derive(Debug, serde::Deserialize)]
struct TmdbLogo {
    file_path: String,
    iso_639_1: Option<String>,
}

/// The logo to show for a viewer reading `lang`: theirs, else English, else one without
/// words. TMDB lists each language's logos best first.
fn pick_logo<'a>(logos: &'a [TmdbLogo], lang: &str) -> Option<&'a str> {
    [Some(lang), Some("en"), None].into_iter().find_map(|want| {
        logos
            .iter()
            .find(|logo| logo.iso_639_1.as_deref() == want)
            .map(|logo| logo.file_path.as_str())
    })
}

#[cfg(test)]
mod logo_tests {
    use super::{TmdbLogo, pick_logo};

    fn logo(path: &str, lang: Option<&str>) -> TmdbLogo {
        TmdbLogo {
            file_path: path.into(),
            iso_639_1: lang.map(Into::into),
        }
    }

    #[test]
    fn the_viewers_language_wins_then_english_then_wordless() {
        let all = [
            logo("/en.png", Some("en")),
            logo("/x.png", None),
            logo("/fr.png", Some("fr")),
        ];
        assert_eq!(pick_logo(&all, "fr"), Some("/fr.png"));
        assert_eq!(pick_logo(&all, "de"), Some("/en.png"));
        assert_eq!(pick_logo(&all[1..2], "de"), Some("/x.png"));
        assert_eq!(pick_logo(&[], "fr"), None);
    }
}

/// How many cast members a detail page names.
const CAST_LIMIT: usize = 12;

/// The crew jobs a detail page names, in the order it shows them.
const KEY_CREW_JOBS: [&str; 6] = [
    "Creator",
    "Director",
    "Screenplay",
    "Writer",
    "Producer",
    "Executive Producer",
];

/// External identifiers a provider may know about an item.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalIds {
    pub tmdb: Option<i64>,
    pub imdb: Option<String>,
    pub tvdb: Option<i64>,
}

/// A remote image together with the resolved URL for the requested size.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageRef {
    pub path: Option<String>,
    pub url: Option<String>,
    pub language: Option<String>,
}

/// Image paths returned by the TMDB configuration endpoint.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageConfig {
    pub base_url: String,
    pub poster_sizes: Vec<String>,
    pub backdrop_sizes: Vec<String>,
    pub still_sizes: Vec<String>,
}

/// One localized title and synopsis, keyed by language code in
/// [`MovieMetadata::translations`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalizedText {
    pub title: Option<String>,
    pub overview: Option<String>,
    pub tagline: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MovieMetadata {
    pub ids: ExternalIds,
    pub title: String,
    pub original_title: Option<String>,
    pub year: Option<i32>,
    pub release_date: Option<String>,
    pub overview: Option<String>,
    pub runtime_minutes: Option<u32>,
    pub genres: Vec<String>,
    pub poster: Option<ImageRef>,
    pub backdrop: Option<ImageRef>,
    pub vote_average: Option<f32>,
    pub status: Option<String>,
    pub tagline: Option<String>,
    /// Localized titles and synopses keyed by language code, so a library can
    /// show an item in the viewer's language without asking TMDB again.
    #[serde(default)]
    pub translations: BTreeMap<String, LocalizedText>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeriesMetadata {
    pub ids: ExternalIds,
    pub name: String,
    pub original_name: Option<String>,
    pub year: Option<i32>,
    pub first_air_date: Option<String>,
    pub overview: Option<String>,
    pub genres: Vec<String>,
    pub poster: Option<ImageRef>,
    pub backdrop: Option<ImageRef>,
    pub vote_average: Option<f32>,
    pub status: Option<String>,
    pub number_of_seasons: Option<u32>,
    pub number_of_episodes: Option<u32>,
    pub seasons: Vec<SeasonSummary>,
    #[serde(default)]
    pub translations: BTreeMap<String, LocalizedText>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeasonSummary {
    pub season_number: i32,
    pub name: Option<String>,
    pub episode_count: Option<u32>,
    pub air_date: Option<String>,
    pub poster: Option<ImageRef>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EpisodeMetadata {
    pub ids: ExternalIds,
    pub series_tmdb_id: i64,
    pub season_number: i32,
    pub episode_number: i32,
    pub name: String,
    pub overview: Option<String>,
    pub air_date: Option<String>,
    pub runtime_minutes: Option<u32>,
    pub still: Option<ImageRef>,
    pub vote_average: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeasonMetadata {
    pub season_number: i32,
    pub name: Option<String>,
    pub overview: Option<String>,
    pub air_date: Option<String>,
    pub poster: Option<ImageRef>,
    pub episodes: Vec<EpisodeMetadata>,
}

/// One cast or crew member from TMDB credits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Credit {
    pub name: String,
    /// The character for a cast member, the job for a crew member.
    pub role: Option<String>,
    pub photo: Option<ImageRef>,
}

/// The cast and the key crew of a movie or a series.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Credits {
    pub cast: Vec<Credit>,
    pub crew: Vec<Credit>,
}

/// A candidate returned by a provider search.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchCandidate {
    pub ids: ExternalIds,
    pub title: String,
    pub original_title: Option<String>,
    pub year: Option<i32>,
    pub overview: Option<String>,
    pub poster: Option<ImageRef>,
    pub backdrop: Option<ImageRef>,
    pub vote_average: Option<f32>,
}

#[derive(Debug, thiserror::Error)]
pub enum MetadataError {
    #[error("missing TMDB API key: set ONERARRT_TMDB_API_KEY")]
    MissingApiKey,
    #[error("invalid TMDB base URL {url}: {reason}")]
    InvalidBaseUrl { url: String, reason: String },
    #[error("failed to build the HTTP client: {0}")]
    ClientBuild(#[source] reqwest::Error),
    #[error("request to {url} failed: {source}")]
    Http {
        url: String,
        #[source]
        source: reqwest::Error,
    },
    #[error("TMDB returned HTTP {status} for {url}")]
    Status { status: u16, url: String },
    #[error("could not decode the TMDB response from {url}: {source}")]
    Decode {
        url: String,
        #[source]
        source: serde_json::Error,
    },
    #[error("metadata cache error: {0}")]
    Cache(String),
}

/// SQLite-backed cache shared by metadata providers.
///
/// A row is fresh while `now - fetched_at < ttl_seconds`. Expired rows are
/// deleted on read so a later write can replace them.
#[derive(Debug, Clone)]
pub struct MetadataCache {
    pool: SqlitePool,
}

impl MetadataCache {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn get(&self, key: &str) -> Result<Option<String>, MetadataError> {
        let row: Option<(String, i64, String)> = sqlx::query_as(
            "SELECT fetched_at, ttl_seconds, body FROM metadata_cache WHERE key = ?",
        )
        .bind(key)
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| MetadataError::Cache(error.to_string()))?;

        let Some((fetched_at, ttl_seconds, body)) = row else {
            return Ok(None);
        };
        if is_fresh(&fetched_at, ttl_seconds) {
            return Ok(Some(body));
        }

        self.delete(key).await?;
        Ok(None)
    }

    pub async fn put(
        &self,
        key: &str,
        provider: &str,
        ttl_seconds: i64,
        body: &str,
    ) -> Result<(), MetadataError> {
        sqlx::query(
            "INSERT INTO metadata_cache (key, provider, fetched_at, ttl_seconds, body)
             VALUES (?, ?, ?, ?, ?)
             ON CONFLICT(key) DO UPDATE SET
               provider = excluded.provider,
               fetched_at = excluded.fetched_at,
               ttl_seconds = excluded.ttl_seconds,
               body = excluded.body",
        )
        .bind(key)
        .bind(provider)
        .bind(Utc::now().to_rfc3339())
        .bind(ttl_seconds)
        .bind(body)
        .execute(&self.pool)
        .await
        .map_err(|error| MetadataError::Cache(error.to_string()))?;
        Ok(())
    }

    pub async fn delete(&self, key: &str) -> Result<(), MetadataError> {
        sqlx::query("DELETE FROM metadata_cache WHERE key = ?")
            .bind(key)
            .execute(&self.pool)
            .await
            .map_err(|error| MetadataError::Cache(error.to_string()))?;
        Ok(())
    }
}

fn is_fresh(fetched_at: &str, ttl_seconds: i64) -> bool {
    DateTime::parse_from_rfc3339(fetched_at)
        .map(|time| (Utc::now() - time.with_timezone(&Utc)).num_seconds() < ttl_seconds)
        .unwrap_or(false)
}

/// Whether a crew job is one a detail page names.
fn is_key_crew_job(job: &str) -> bool {
    KEY_CREW_JOBS
        .iter()
        .any(|key| key.eq_ignore_ascii_case(job))
}

/// Where a crew job sorts; unknown jobs go last.
fn crew_rank(job: &str) -> usize {
    KEY_CREW_JOBS
        .iter()
        .position(|key| key.eq_ignore_ascii_case(job))
        .unwrap_or(KEY_CREW_JOBS.len())
}

/// The async operations every metadata provider exposes.
///
/// `MetadataProvider` in `crate::domain` only carries the provider name, so the
/// network methods live on this trait and are also available as inherent
/// methods on [`TmdbProvider`].
#[async_trait::async_trait]
pub trait MetadataApi: Send + Sync {
    async fn search_movie(
        &self,
        query: &str,
        year: Option<i32>,
    ) -> Result<Vec<SearchCandidate>, MetadataError>;
    async fn search_series(
        &self,
        query: &str,
        year: Option<i32>,
    ) -> Result<Vec<SearchCandidate>, MetadataError>;
    async fn get_movie(
        &self,
        id: i64,
        language: Option<&str>,
    ) -> Result<MovieMetadata, MetadataError>;
    async fn get_series(
        &self,
        id: i64,
        language: Option<&str>,
    ) -> Result<SeriesMetadata, MetadataError>;
    async fn get_season(
        &self,
        series_id: i64,
        season_number: i32,
        language: Option<&str>,
    ) -> Result<SeasonMetadata, MetadataError>;
}

/// TMDB v3 client authenticated with a Bearer token.
#[derive(Debug)]
pub struct TmdbProvider {
    client: reqwest::Client,
    api_key: String,
    base_url: String,
    image_base: RwLock<String>,
    cache: Option<MetadataCache>,
}

impl TmdbProvider {
    /// Build a client from the `ONERARRT_TMDB_API_KEY` environment variable.
    pub fn from_env() -> Result<Self, MetadataError> {
        let api_key =
            std::env::var("ONERARRT_TMDB_API_KEY").map_err(|_| MetadataError::MissingApiKey)?;
        Self::new(api_key)
    }

    /// A client for the TMDB API, or for `ONERARRT_TMDB_BASE_URL` when set (a mirror or a
    /// test double). `ONERARRT_TMDB_IMAGE_BASE` moves the posters the same way, for a double
    /// that serves its own images.
    pub fn new(api_key: impl Into<String>) -> Result<Self, MetadataError> {
        let base = std::env::var("ONERARRT_TMDB_BASE_URL").unwrap_or_else(|_| TMDB_BASE_URL.into());
        let provider = Self::with_base_url(api_key, base)?;
        if let Ok(images) = std::env::var("ONERARRT_TMDB_IMAGE_BASE") {
            provider.set_image_base(images.trim_end_matches('/'));
        }
        Ok(provider)
    }

    pub fn with_base_url(
        api_key: impl Into<String>,
        base_url: impl Into<String>,
    ) -> Result<Self, MetadataError> {
        let api_key = api_key.into();
        if api_key.trim().is_empty() {
            return Err(MetadataError::MissingApiKey);
        }

        let base_url = base_url.into().trim_end_matches('/').to_string();
        reqwest::Url::parse(&base_url).map_err(|error| MetadataError::InvalidBaseUrl {
            url: base_url.clone(),
            reason: error.to_string(),
        })?;

        let client = reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .build()
            .map_err(MetadataError::ClientBuild)?;

        Ok(Self {
            client,
            api_key,
            base_url,
            image_base: RwLock::new(DEFAULT_IMAGE_BASE.to_string()),
            cache: None,
        })
    }

    pub fn with_cache(mut self, cache: MetadataCache) -> Self {
        self.cache = Some(cache);
        self
    }

    pub fn with_image_base(self, base: impl Into<String>) -> Self {
        let base: String = base.into();
        self.set_image_base(&base);
        self
    }

    pub fn name(&self) -> &'static str {
        "tmdb"
    }

    /// Fetch `/configuration` and switch image URLs to the returned base.
    pub async fn load_configuration(&self) -> Result<ImageConfig, MetadataError> {
        let url = self.build_url("/configuration", &[])?;
        let body = self
            .get_text_cached("tmdb:configuration", CONFIG_TTL_SECONDS, &url)
            .await?;
        let response: TmdbConfiguration = decode(&url, &body)?;

        let base_url = response
            .images
            .secure_base_url
            .or(response.images.base_url)
            .unwrap_or_else(|| DEFAULT_IMAGE_BASE.to_string());
        self.set_image_base(&base_url);

        Ok(ImageConfig {
            base_url: base_url.trim_end_matches('/').to_string(),
            poster_sizes: response.images.poster_sizes,
            backdrop_sizes: response.images.backdrop_sizes,
            still_sizes: response.images.still_sizes,
        })
    }

    /// `year`, when given, only disambiguates the cache key: it is not sent
    /// to TMDB as a filter. TMDB's `year` param matches the primary release
    /// date exactly, which can exclude a real match over a re-release, a
    /// regional date, or a parsed year that is off by one — `evaluate()`
    /// already scores a year match/mismatch, so filtering here only risks
    /// turning a correct match into zero results.
    pub async fn search_movie(
        &self,
        query: &str,
        year: Option<i32>,
    ) -> Result<Vec<SearchCandidate>, MetadataError> {
        let params = search_params(query);
        let url = self.build_url("/search/movie", &params)?;
        let key = format!(
            "tmdb:search:movie:{}:{}",
            query.to_ascii_lowercase(),
            year.map_or_else(String::new, |value| value.to_string())
        );
        let body = self.get_text_cached(&key, SEARCH_TTL_SECONDS, &url).await?;
        let response: TmdbMovieSearchResponse = decode(&url, &body)?;
        Ok(response
            .results
            .into_iter()
            .map(|result| self.movie_candidate(result))
            .collect())
    }

    /// See [`Self::search_movie`] on why `year` is not sent to TMDB as a filter.
    pub async fn search_series(
        &self,
        query: &str,
        year: Option<i32>,
    ) -> Result<Vec<SearchCandidate>, MetadataError> {
        let params = search_params(query);
        let url = self.build_url("/search/tv", &params)?;
        let key = format!(
            "tmdb:search:tv:{}:{}",
            query.to_ascii_lowercase(),
            year.map_or_else(String::new, |value| value.to_string())
        );
        let body = self.get_text_cached(&key, SEARCH_TTL_SECONDS, &url).await?;
        let response: TmdbSeriesSearchResponse = decode(&url, &body)?;
        Ok(response
            .results
            .into_iter()
            .map(|result| self.series_candidate(result))
            .collect())
    }

    /// Trending or popular movies/series from TMDB.
    pub async fn discover(
        &self,
        kind: &str,
        list: &str,
    ) -> Result<Vec<SearchCandidate>, MetadataError> {
        let kind = if kind.eq_ignore_ascii_case("tv") {
            "tv"
        } else {
            "movie"
        };
        let list = match list.trim().to_ascii_lowercase().as_str() {
            "popular" => "popular",
            "top_rated" | "top-rated" => "top_rated",
            "upcoming" => "upcoming",
            _ => "week",
        };
        let path = if list == "week" || list == "day" {
            format!("/trending/{kind}/{list}")
        } else {
            format!("/{kind}/{list}")
        };
        let url = self.build_url(&path, &[])?;
        let key = format!("tmdb:discover:{kind}:{list}");
        let body = self.get_text_cached(&key, SEARCH_TTL_SECONDS, &url).await?;
        if kind == "tv" {
            let response: TmdbSeriesSearchResponse = decode(&url, &body)?;
            Ok(response
                .results
                .into_iter()
                .map(|result| self.series_candidate(result))
                .collect())
        } else {
            let response: TmdbMovieSearchResponse = decode(&url, &body)?;
            Ok(response
                .results
                .into_iter()
                .map(|result| self.movie_candidate(result))
                .collect())
        }
    }

    /// Resolve an external id (IMDb, TVDB) through `/find`.
    pub async fn find_by_external_id(
        &self,
        external_id: &str,
        source: &str,
    ) -> Result<Vec<SearchCandidate>, MetadataError> {
        let url = self.build_url(
            &format!("/find/{external_id}"),
            &[("external_source", source.to_string())],
        )?;
        let key = format!("tmdb:find:{source}:{external_id}");
        let body = self.get_text_cached(&key, SEARCH_TTL_SECONDS, &url).await?;
        let response: TmdbFindResponse = decode(&url, &body)?;
        let mut out: Vec<SearchCandidate> = response
            .movie_results
            .into_iter()
            .map(|result| self.movie_candidate(result))
            .collect();
        out.extend(
            response
                .tv_results
                .into_iter()
                .map(|result| self.series_candidate(result)),
        );
        Ok(out)
    }

    pub async fn get_movie(
        &self,
        id: i64,
        language: Option<&str>,
    ) -> Result<MovieMetadata, MetadataError> {
        let language = language.filter(|language| !language.trim().is_empty());
        let mut params = vec![("append_to_response", "translations".to_string())];
        if let Some(language) = language {
            params.push(("language", language.to_string()));
        }
        let url = self.build_url(&format!("/movie/{id}"), &params)?;
        let key = format!("tmdb:movie:{id}:{}", language.unwrap_or(""));
        let body = self.get_text_cached(&key, DETAIL_TTL_SECONDS, &url).await?;
        let detail: TmdbMovieDetail = decode(&url, &body)?;

        let ids = ExternalIds {
            tmdb: Some(detail.id),
            imdb: detail.imdb_id.clone().or_else(|| {
                detail
                    .external_ids
                    .as_ref()
                    .and_then(|ids| ids.imdb_id.clone())
            }),
            tvdb: detail.external_ids.as_ref().and_then(|ids| ids.tvdb_id),
        };
        let year = detail.release_date.as_deref().and_then(year_from_date);

        Ok(MovieMetadata {
            ids,
            title: detail.title,
            original_title: detail.original_title,
            year,
            release_date: detail.release_date,
            overview: detail.overview,
            runtime_minutes: detail.runtime,
            genres: detail.genres.into_iter().map(|genre| genre.name).collect(),
            poster: self.image_ref(detail.poster_path, POSTER_SIZE),
            backdrop: self.image_ref(detail.backdrop_path, BACKDROP_SIZE),
            vote_average: detail.vote_average,
            status: detail.status,
            tagline: detail.tagline,
            translations: detail
                .translations
                .map(TmdbTranslations::into_map)
                .unwrap_or_default(),
        })
    }

    pub async fn get_series(
        &self,
        id: i64,
        language: Option<&str>,
    ) -> Result<SeriesMetadata, MetadataError> {
        let language = language.filter(|language| !language.trim().is_empty());
        let mut params = vec![("append_to_response", "translations".to_string())];
        if let Some(language) = language {
            params.push(("language", language.to_string()));
        }
        let url = self.build_url(&format!("/tv/{id}"), &params)?;
        let key = format!("tmdb:tv:{id}:{}", language.unwrap_or(""));
        let body = self.get_text_cached(&key, DETAIL_TTL_SECONDS, &url).await?;
        let detail: TmdbSeriesDetail = decode(&url, &body)?;

        let ids = ExternalIds {
            tmdb: Some(detail.id),
            imdb: detail
                .external_ids
                .as_ref()
                .and_then(|ids| ids.imdb_id.clone()),
            tvdb: detail.external_ids.as_ref().and_then(|ids| ids.tvdb_id),
        };
        let year = detail.first_air_date.as_deref().and_then(year_from_date);
        let seasons = detail
            .seasons
            .into_iter()
            .map(|season| SeasonSummary {
                season_number: season.season_number,
                name: season.name,
                episode_count: season.episode_count,
                air_date: season.air_date,
                poster: self.image_ref(season.poster_path, POSTER_SIZE),
            })
            .collect();

        Ok(SeriesMetadata {
            ids,
            name: detail.name,
            original_name: detail.original_name,
            year,
            first_air_date: detail.first_air_date,
            overview: detail.overview,
            genres: detail.genres.into_iter().map(|genre| genre.name).collect(),
            poster: self.image_ref(detail.poster_path, POSTER_SIZE),
            backdrop: self.image_ref(detail.backdrop_path, BACKDROP_SIZE),
            vote_average: detail.vote_average,
            status: detail.status,
            number_of_seasons: detail.number_of_seasons,
            number_of_episodes: detail.number_of_episodes,
            seasons,
            translations: detail
                .translations
                .map(TmdbTranslations::into_map)
                .unwrap_or_default(),
        })
    }

    pub async fn get_season(
        &self,
        series_id: i64,
        season_number: i32,
        language: Option<&str>,
    ) -> Result<SeasonMetadata, MetadataError> {
        let language = language.filter(|language| !language.trim().is_empty());
        let mut params = Vec::new();
        if let Some(language) = language {
            params.push(("language", language.to_string()));
        }
        let url = self.build_url(&format!("/tv/{series_id}/season/{season_number}"), &params)?;
        let key = format!(
            "tmdb:tv:{series_id}:season:{season_number}:{}",
            language.unwrap_or("")
        );
        let body = self.get_text_cached(&key, DETAIL_TTL_SECONDS, &url).await?;
        let detail: TmdbSeasonDetail = decode(&url, &body)?;

        let TmdbSeasonDetail {
            season_number,
            name,
            overview,
            air_date,
            poster_path,
            episodes,
        } = detail;

        Ok(SeasonMetadata {
            season_number,
            name,
            overview,
            air_date,
            poster: self.image_ref(poster_path, POSTER_SIZE),
            episodes: episodes
                .into_iter()
                .map(|episode| EpisodeMetadata {
                    ids: ExternalIds {
                        tmdb: Some(episode.id),
                        imdb: None,
                        tvdb: None,
                    },
                    series_tmdb_id: series_id,
                    season_number,
                    episode_number: episode.episode_number,
                    name: episode.name,
                    overview: episode.overview,
                    air_date: episode.air_date,
                    runtime_minutes: episode.runtime,
                    still: self.image_ref(episode.still_path, STILL_SIZE),
                    vote_average: episode.vote_average,
                })
                .collect(),
        })
    }

    /// The title's logo (its title treatment, a transparent PNG) from `/movie/{id}/images` or
    /// `/tv/{id}/images`, in `language` when TMDB has one, else English, else a wordless one.
    pub async fn get_logo(
        &self,
        series: bool,
        id: i64,
        language: Option<&str>,
    ) -> Result<Option<String>, MetadataError> {
        let kind = if series { "tv" } else { "movie" };
        let lang = language.and_then(|l| l.get(..2)).unwrap_or("en");
        let url = self.build_url(
            &format!("/{kind}/{id}/images"),
            &[("include_image_language", format!("{lang},en,null"))],
        )?;
        let body = self
            .get_text_cached(
                &format!("tmdb:logos:{kind}:{id}:{lang}"),
                DETAIL_TTL_SECONDS,
                &url,
            )
            .await?;
        let images: TmdbTitleImages = decode(&url, &body)?;
        let path = pick_logo(&images.logos, lang).map(str::to_string);
        Ok(self.image_ref(path, LOGO_SIZE).and_then(|image| image.url))
    }

    /// Cast and key crew from `/movie/{id}/credits` or `/tv/{id}/credits`.
    pub async fn get_credits(&self, series: bool, id: i64) -> Result<Credits, MetadataError> {
        let kind = if series { "tv" } else { "movie" };
        self.credits_for(
            &format!("/{kind}/{id}/credits"),
            &format!("tmdb:credits:{kind}:{id}"),
        )
        .await
    }

    /// Guest cast and key crew of one episode, for the episode page.
    pub async fn get_episode_credits(
        &self,
        series_id: i64,
        season: i64,
        episode: i64,
    ) -> Result<Credits, MetadataError> {
        self.credits_for(
            &format!("/tv/{series_id}/season/{season}/episode/{episode}/credits"),
            &format!("tmdb:credits:tv:{series_id}:{season}:{episode}"),
        )
        .await
    }

    async fn credits_for(&self, path: &str, key: &str) -> Result<Credits, MetadataError> {
        let url = self.build_url(path, &[])?;
        let body = self.get_text_cached(key, DETAIL_TTL_SECONDS, &url).await?;
        let response: TmdbCredits = decode(&url, &body)?;

        let mut cast: Vec<(Option<u32>, Credit)> = response
            .cast
            .into_iter()
            .map(|member| {
                (
                    member.order,
                    Credit {
                        name: member.name,
                        role: member.character.filter(|role| !role.is_empty()),
                        photo: self.image_ref(member.profile_path, PROFILE_SIZE),
                    },
                )
            })
            .collect();
        cast.sort_by_key(|(order, _)| order.unwrap_or(u32::MAX));
        let cast = cast
            .into_iter()
            .take(CAST_LIMIT)
            .map(|(_, credit)| credit)
            .collect();

        // A person can hold several jobs on the same title; name each one once.
        let mut seen: Vec<String> = Vec::new();
        let mut crew: Vec<Credit> = Vec::new();
        for member in response.crew {
            let Some(job) = member.job.clone() else {
                continue;
            };
            if !is_key_crew_job(&job) || seen.contains(&member.name) {
                continue;
            }
            seen.push(member.name.clone());
            crew.push(Credit {
                name: member.name,
                role: Some(job),
                photo: self.image_ref(member.profile_path, PROFILE_SIZE),
            });
        }
        crew.sort_by_key(|credit| {
            credit
                .role
                .as_deref()
                .map_or(KEY_CREW_JOBS.len(), crew_rank)
        });

        Ok(Credits { cast, crew })
    }

    fn movie_candidate(&self, result: TmdbMovieResult) -> SearchCandidate {
        SearchCandidate {
            ids: ExternalIds {
                tmdb: Some(result.id),
                imdb: None,
                tvdb: None,
            },
            title: result.title,
            original_title: result.original_title,
            year: result.release_date.as_deref().and_then(year_from_date),
            overview: result.overview,
            poster: self.image_ref(result.poster_path, POSTER_SIZE),
            backdrop: self.image_ref(result.backdrop_path, BACKDROP_SIZE),
            vote_average: result.vote_average,
        }
    }

    fn series_candidate(&self, result: TmdbSeriesResult) -> SearchCandidate {
        SearchCandidate {
            ids: ExternalIds {
                tmdb: Some(result.id),
                imdb: None,
                tvdb: None,
            },
            title: result.name,
            original_title: result.original_name,
            year: result.first_air_date.as_deref().and_then(year_from_date),
            overview: result.overview,
            poster: self.image_ref(result.poster_path, POSTER_SIZE),
            backdrop: self.image_ref(result.backdrop_path, BACKDROP_SIZE),
            vote_average: result.vote_average,
        }
    }

    fn image_ref(&self, path: Option<String>, size: &str) -> Option<ImageRef> {
        let path = path.filter(|value| !value.is_empty())?;
        let base = self.image_base();
        Some(ImageRef {
            url: Some(format!("{base}/{size}{path}")),
            path: Some(path),
            language: None,
        })
    }

    fn image_base(&self) -> String {
        match self.image_base.read() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    fn set_image_base(&self, base: &str) {
        let mut guard = match self.image_base.write() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        *guard = base.trim_end_matches('/').to_string();
    }

    fn build_url(&self, path: &str, params: &[(&str, String)]) -> Result<String, MetadataError> {
        let raw = format!("{}{}", self.base_url, path);
        let mut url = reqwest::Url::parse(&raw).map_err(|error| MetadataError::InvalidBaseUrl {
            url: raw.clone(),
            reason: error.to_string(),
        })?;
        if !params.is_empty() {
            let mut pairs = url.query_pairs_mut();
            for (key, value) in params {
                pairs.append_pair(key, value);
            }
        }
        Ok(url.to_string())
    }

    async fn get_text(&self, url: &str) -> Result<String, MetadataError> {
        let separator = if url.contains('?') { '&' } else { '?' };
        let target = if self.api_key.starts_with("eyJ") {
            url.to_string()
        } else {
            format!("{url}{separator}api_key={}", self.api_key)
        };
        let mut request = self.client.get(&target);
        if self.api_key.starts_with("eyJ") {
            request = request.bearer_auth(&self.api_key);
        }
        let response = request.send().await.map_err(|source| MetadataError::Http {
            url: url.to_string(),
            source,
        })?;

        let status = response.status();
        if !status.is_success() {
            return Err(MetadataError::Status {
                status: status.as_u16(),
                url: url.to_string(),
            });
        }

        response.text().await.map_err(|source| MetadataError::Http {
            url: url.to_string(),
            source,
        })
    }

    async fn get_text_cached(
        &self,
        key: &str,
        ttl_seconds: i64,
        url: &str,
    ) -> Result<String, MetadataError> {
        if let Some(cache) = &self.cache
            && let Some(body) = cache.get(key).await?
        {
            return Ok(body);
        }

        let body = self.get_text(url).await?;
        if let Some(cache) = &self.cache {
            cache.put(key, "tmdb", ttl_seconds, &body).await?;
        }
        Ok(body)
    }
}

impl MetadataProvider for TmdbProvider {
    fn name(&self) -> &'static str {
        "tmdb"
    }
}

#[async_trait::async_trait]
impl MetadataApi for TmdbProvider {
    async fn search_movie(
        &self,
        query: &str,
        year: Option<i32>,
    ) -> Result<Vec<SearchCandidate>, MetadataError> {
        TmdbProvider::search_movie(self, query, year).await
    }

    async fn search_series(
        &self,
        query: &str,
        year: Option<i32>,
    ) -> Result<Vec<SearchCandidate>, MetadataError> {
        TmdbProvider::search_series(self, query, year).await
    }

    async fn get_movie(
        &self,
        id: i64,
        language: Option<&str>,
    ) -> Result<MovieMetadata, MetadataError> {
        TmdbProvider::get_movie(self, id, language).await
    }

    async fn get_series(
        &self,
        id: i64,
        language: Option<&str>,
    ) -> Result<SeriesMetadata, MetadataError> {
        TmdbProvider::get_series(self, id, language).await
    }

    async fn get_season(
        &self,
        series_id: i64,
        season_number: i32,
        language: Option<&str>,
    ) -> Result<SeasonMetadata, MetadataError> {
        TmdbProvider::get_season(self, series_id, season_number, language).await
    }
}

/// Deterministic directory used to cache downloaded images.
pub fn image_cache_path(kind: ImageKind, size: ImageSize) -> PathBuf {
    Path::new("cache")
        .join("images")
        .join(kind.as_str())
        .join(size.as_str())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageKind {
    Poster,
    Backdrop,
    Still,
    Logo,
    Profile,
}

impl ImageKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Poster => "poster",
            Self::Backdrop => "backdrop",
            Self::Still => "still",
            Self::Logo => "logo",
            Self::Profile => "profile",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageSize {
    Original,
    W92,
    W154,
    W185,
    W300,
    W342,
    W500,
    W780,
    W1280,
}

impl ImageSize {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::W92 => "w92",
            Self::W154 => "w154",
            Self::W185 => "w185",
            Self::W300 => "w300",
            Self::W342 => "w342",
            Self::W500 => "w500",
            Self::W780 => "w780",
            Self::W1280 => "w1280",
        }
    }
}

fn search_params(query: &str) -> Vec<(&'static str, String)> {
    vec![
        ("query", query.to_string()),
        ("include_adult", "false".to_string()),
        ("language", "en-US".to_string()),
    ]
}

fn year_from_date(date: &str) -> Option<i32> {
    date.get(0..4)?.parse().ok()
}

fn decode<T: serde::de::DeserializeOwned>(url: &str, body: &str) -> Result<T, MetadataError> {
    serde_json::from_str(body).map_err(|source| MetadataError::Decode {
        url: url.to_string(),
        source,
    })
}

#[derive(Debug, Deserialize)]
struct TmdbConfiguration {
    #[serde(default)]
    images: TmdbImages,
}

#[derive(Debug, Default, Deserialize)]
struct TmdbImages {
    #[serde(default)]
    base_url: Option<String>,
    #[serde(default)]
    secure_base_url: Option<String>,
    #[serde(default)]
    poster_sizes: Vec<String>,
    #[serde(default)]
    backdrop_sizes: Vec<String>,
    #[serde(default)]
    still_sizes: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct TmdbMovieSearchResponse {
    #[serde(default)]
    results: Vec<TmdbMovieResult>,
}

#[derive(Debug, Deserialize)]
struct TmdbMovieResult {
    id: i64,
    #[serde(default)]
    title: String,
    #[serde(default)]
    original_title: Option<String>,
    #[serde(default)]
    release_date: Option<String>,
    #[serde(default)]
    overview: Option<String>,
    #[serde(default)]
    poster_path: Option<String>,
    #[serde(default)]
    backdrop_path: Option<String>,
    #[serde(default)]
    vote_average: Option<f32>,
}

#[derive(Debug, Deserialize)]
struct TmdbSeriesSearchResponse {
    #[serde(default)]
    results: Vec<TmdbSeriesResult>,
}

#[derive(Debug, Deserialize)]
struct TmdbFindResponse {
    #[serde(default)]
    movie_results: Vec<TmdbMovieResult>,
    #[serde(default)]
    tv_results: Vec<TmdbSeriesResult>,
}

#[derive(Debug, Deserialize)]
struct TmdbSeriesResult {
    id: i64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    original_name: Option<String>,
    #[serde(default)]
    first_air_date: Option<String>,
    #[serde(default)]
    overview: Option<String>,
    #[serde(default)]
    poster_path: Option<String>,
    #[serde(default)]
    backdrop_path: Option<String>,
    #[serde(default)]
    vote_average: Option<f32>,
}

#[derive(Debug, Deserialize)]
struct TmdbMovieDetail {
    id: i64,
    #[serde(default)]
    title: String,
    #[serde(default)]
    original_title: Option<String>,
    #[serde(default)]
    release_date: Option<String>,
    #[serde(default)]
    overview: Option<String>,
    #[serde(default)]
    runtime: Option<u32>,
    #[serde(default)]
    genres: Vec<TmdbGenre>,
    #[serde(default)]
    poster_path: Option<String>,
    #[serde(default)]
    backdrop_path: Option<String>,
    #[serde(default)]
    vote_average: Option<f32>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    tagline: Option<String>,
    #[serde(default)]
    imdb_id: Option<String>,
    #[serde(default)]
    external_ids: Option<TmdbExternalIds>,
    #[serde(default)]
    translations: Option<TmdbTranslations>,
}

#[derive(Debug, Deserialize)]
struct TmdbSeriesDetail {
    id: i64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    original_name: Option<String>,
    #[serde(default)]
    first_air_date: Option<String>,
    #[serde(default)]
    overview: Option<String>,
    #[serde(default)]
    genres: Vec<TmdbGenre>,
    #[serde(default)]
    poster_path: Option<String>,
    #[serde(default)]
    backdrop_path: Option<String>,
    #[serde(default)]
    vote_average: Option<f32>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    number_of_seasons: Option<u32>,
    #[serde(default)]
    number_of_episodes: Option<u32>,
    #[serde(default)]
    seasons: Vec<TmdbSeasonSummary>,
    #[serde(default)]
    external_ids: Option<TmdbExternalIds>,
    #[serde(default)]
    translations: Option<TmdbTranslations>,
}

#[derive(Debug, Default, Deserialize)]
struct TmdbTranslations {
    #[serde(default)]
    translations: Vec<TmdbTranslation>,
}

#[derive(Debug, Deserialize)]
struct TmdbTranslation {
    #[serde(default)]
    iso_639_1: String,
    #[serde(default)]
    data: Option<TmdbTranslationData>,
}

#[derive(Debug, Default, Deserialize)]
struct TmdbTranslationData {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    overview: Option<String>,
    #[serde(default)]
    tagline: Option<String>,
}

impl TmdbTranslations {
    fn into_map(self) -> BTreeMap<String, LocalizedText> {
        self.translations
            .into_iter()
            .filter(|entry| !entry.iso_639_1.is_empty())
            .filter_map(|entry| {
                let data = entry.data?;
                let title = data.title.or(data.name);
                let text = LocalizedText {
                    title,
                    overview: data.overview,
                    tagline: data.tagline,
                };
                (text.title.is_some() || text.overview.is_some()).then_some((entry.iso_639_1, text))
            })
            .collect()
    }
}

#[derive(Debug, Deserialize)]
struct TmdbSeasonSummary {
    #[serde(default)]
    season_number: i32,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    episode_count: Option<u32>,
    #[serde(default)]
    air_date: Option<String>,
    #[serde(default)]
    poster_path: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TmdbSeasonDetail {
    #[serde(default)]
    season_number: i32,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    overview: Option<String>,
    #[serde(default)]
    air_date: Option<String>,
    #[serde(default)]
    poster_path: Option<String>,
    #[serde(default)]
    episodes: Vec<TmdbEpisode>,
}

#[derive(Debug, Deserialize)]
struct TmdbEpisode {
    id: i64,
    #[serde(default)]
    episode_number: i32,
    #[serde(default)]
    name: String,
    #[serde(default)]
    overview: Option<String>,
    #[serde(default)]
    air_date: Option<String>,
    #[serde(default)]
    runtime: Option<u32>,
    #[serde(default)]
    still_path: Option<String>,
    #[serde(default)]
    vote_average: Option<f32>,
}

#[derive(Debug, Default, Deserialize)]
struct TmdbCredits {
    #[serde(default)]
    cast: Vec<TmdbCastMember>,
    #[serde(default)]
    crew: Vec<TmdbCrewMember>,
}

#[derive(Debug, Deserialize)]
struct TmdbCastMember {
    #[serde(default)]
    name: String,
    #[serde(default)]
    character: Option<String>,
    #[serde(default)]
    order: Option<u32>,
    #[serde(default)]
    profile_path: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TmdbCrewMember {
    #[serde(default)]
    name: String,
    #[serde(default)]
    job: Option<String>,
    #[serde(default)]
    profile_path: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TmdbGenre {
    #[serde(default)]
    name: String,
}

#[derive(Debug, Default, Deserialize)]
struct TmdbExternalIds {
    #[serde(default)]
    imdb_id: Option<String>,
    #[serde(default)]
    tvdb_id: Option<i64>,
}

/// The series folder of an episode file: its parent, or the one above a `Season 01`,
/// `S01` or `Specials` folder. Same rule as the web UI's grouping.
pub fn series_folder(path: &str) -> Option<String> {
    static SEASON_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    // Not anchored: a season folder's name often repeats the series title and
    // release tags around the season marker (`Psycho-Pass Saison 1 Multi
    // Bluray 1080p - Monkey D.Lulu`), not just `Saison 1` on its own.
    let season_re =
        SEASON_RE.get_or_init(|| regex::Regex::new(r"\b(season|saison)\s*\d+\b").unwrap());
    let mut folders = std::path::Path::new(path)
        .ancestors()
        .skip(1)
        .filter_map(|dir| dir.file_name())
        .map(|name| name.to_string_lossy().to_string());
    let parent = folders.next()?;
    let lower = parent.to_lowercase();
    let season = season_re.is_match(&lower)
        || lower == "specials"
        || (lower.starts_with('s') && lower[1..].chars().all(|c| c.is_ascii_digit()));
    if season { folders.next() } else { Some(parent) }
}

#[cfg(test)]
mod tests {
    use super::{crew_rank, is_key_crew_job};
    #[test]
    fn key_crew_jobs_match_any_case() {
        assert!(is_key_crew_job("Director"));
        assert!(is_key_crew_job("director"));
        assert!(!is_key_crew_job("Best Boy"));
    }

    #[test]
    fn a_director_ranks_before_a_producer() {
        assert!(crew_rank("Director") < crew_rank("Producer"));
        assert!(crew_rank("Producer") < crew_rank("Something Else"));
    }
}
