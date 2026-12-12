#![cfg(feature = "media")]
use std::path::PathBuf;

use onerarrt::config::{Config, Database, Downloads, Roots};
use onerarrt::db::{self, SqlitePool};
use onerarrt::media::matching::{
    AUTO_MATCH_THRESHOLD, CONFIRMATION_THRESHOLD, MatchClass, MatchQuery, classify, evaluate,
    normalize_title, parse_embedded_ids,
};
use onerarrt::media::metadata::{
    ExternalIds, ImageKind, ImageSize, MetadataCache, MetadataError, SearchCandidate, TmdbProvider,
    image_cache_path,
};
use tempfile::TempDir;
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const SEARCH_MOVIE_JSON: &str = r#"{
    "page": 1,
    "results": [
        {
            "id": 603,
            "title": "The Matrix",
            "original_title": "The Matrix",
            "release_date": "1999-03-31",
            "overview": "A hacker learns the truth.",
            "poster_path": "/poster.jpg",
            "vote_average": 8.2
        }
    ],
    "total_results": 1,
    "total_pages": 1
}"#;

const SEARCH_SERIES_JSON: &str = r#"{
    "page": 1,
    "results": [
        {
            "id": 1399,
            "name": "Game of Thrones",
            "original_name": "Game of Thrones",
            "first_air_date": "2011-04-17",
            "overview": "Noble families fight for control.",
            "poster_path": "/series.jpg",
            "vote_average": 8.4
        }
    ],
    "total_results": 1,
    "total_pages": 1
}"#;

const MOVIE_DETAIL_JSON: &str = r#"{
    "id": 603,
    "imdb_id": "tt0133093",
    "title": "The Matrix",
    "original_title": "The Matrix",
    "release_date": "1999-03-31",
    "overview": "A hacker learns the truth.",
    "runtime": 136,
    "genres": [{"id": 28, "name": "Action"}],
    "poster_path": "/poster.jpg",
    "backdrop_path": "/backdrop.jpg",
    "vote_average": 8.2,
    "status": "Released",
    "tagline": "Welcome to the real world.",
    "external_ids": {"imdb_id": "tt0133093", "tvdb_id": null}
}"#;

const SERIES_DETAIL_JSON: &str = r#"{
    "id": 1399,
    "name": "Game of Thrones",
    "original_name": "Game of Thrones",
    "first_air_date": "2011-04-17",
    "overview": "Noble families fight for control.",
    "genres": [{"id": 18, "name": "Drama"}],
    "poster_path": "/series.jpg",
    "backdrop_path": "/series-backdrop.jpg",
    "vote_average": 8.4,
    "status": "Ended",
    "number_of_seasons": 8,
    "number_of_episodes": 73,
    "seasons": [
        {
            "season_number": 1,
            "name": "Season 1",
            "episode_count": 10,
            "air_date": "2011-04-17",
            "poster_path": "/season1.jpg"
        }
    ],
    "external_ids": {"imdb_id": "tt0944947", "tvdb_id": 121361}
}"#;

const SEASON_DETAIL_JSON: &str = r#"{
    "season_number": 1,
    "name": "Season 1",
    "overview": "The first season.",
    "air_date": "2011-04-17",
    "poster_path": "/season1.jpg",
    "episodes": [
        {
            "id": 63056,
            "episode_number": 1,
            "name": "Winter Is Coming",
            "overview": "The Starks host a royal visit.",
            "air_date": "2011-04-17",
            "runtime": 62,
            "still_path": "/episode1.jpg",
            "vote_average": 8.0
        }
    ]
}"#;

async fn test_pool() -> (TempDir, SqlitePool) {
    let directory = TempDir::new().unwrap();
    let config = Config {
        bind: "127.0.0.1:0".into(),
        roots: Roots::default(),
        database: Database {
            path: directory.path().join("metadata.db"),
        },
        downloads: Downloads::default(),
        tmdb_api_key: None,
        access: None,
        url_base: String::new(),
        completed_downloads: None,
    };
    db::migrate(&config).await.unwrap();
    let pool = db::connect(&config).await.unwrap();
    (directory, pool)
}

fn candidate(
    title: &str,
    year: Option<i32>,
    tmdb: Option<i64>,
    imdb: Option<&str>,
) -> SearchCandidate {
    SearchCandidate {
        ids: ExternalIds {
            tmdb,
            imdb: imdb.map(str::to_string),
            tvdb: None,
        },
        title: title.to_string(),
        original_title: None,
        year,
        overview: None,
        poster: None,
        backdrop: None,
        vote_average: None,
    }
}

#[tokio::test]
async fn search_movie_uses_cache_between_calls() {
    let (_directory, pool) = test_pool().await;
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/search/movie"))
        .and(header("Authorization", "Bearer eyJtest-key"))
        .respond_with(
            ResponseTemplate::new(200).set_body_raw(SEARCH_MOVIE_JSON, "application/json"),
        )
        .expect(1)
        .mount(&server)
        .await;

    let provider = TmdbProvider::with_base_url("eyJtest-key", server.uri())
        .unwrap()
        .with_cache(MetadataCache::new(pool));

    let first = provider
        .search_movie("The Matrix", Some(1999))
        .await
        .unwrap();
    let second = provider
        .search_movie("The Matrix", Some(1999))
        .await
        .unwrap();

    assert_eq!(first, second);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].ids.tmdb, Some(603));
    assert_eq!(first[0].title, "The Matrix");
    assert_eq!(first[0].year, Some(1999));
}

#[tokio::test]
async fn cache_get_honors_ttl() {
    let (_directory, pool) = test_pool().await;
    let cache = MetadataCache::new(pool.clone());

    cache
        .put("key", "tmdb", 3600, "{\"ok\":true}")
        .await
        .unwrap();
    assert_eq!(
        cache.get("key").await.unwrap().as_deref(),
        Some("{\"ok\":true}")
    );

    sqlx::query("UPDATE metadata_cache SET fetched_at = ? WHERE key = ?")
        .bind((chrono::Utc::now() - chrono::Duration::hours(2)).to_rfc3339())
        .bind("key")
        .execute(&pool)
        .await
        .unwrap();

    assert!(cache.get("key").await.unwrap().is_none());
}

#[tokio::test]
async fn search_series_maps_results() {
    let (_directory, pool) = test_pool().await;
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/search/tv"))
        .respond_with(
            ResponseTemplate::new(200).set_body_raw(SEARCH_SERIES_JSON, "application/json"),
        )
        .expect(1)
        .mount(&server)
        .await;

    let provider = TmdbProvider::with_base_url("eyJtest-key", server.uri())
        .unwrap()
        .with_cache(MetadataCache::new(pool));

    let results = provider
        .search_series("Game of Thrones", Some(2011))
        .await
        .unwrap();

    assert_eq!(results.len(), 1);
    assert_eq!(results[0].ids.tmdb, Some(1399));
    assert_eq!(results[0].title, "Game of Thrones");
    assert_eq!(results[0].year, Some(2011));
}

#[tokio::test]
async fn get_movie_maps_detail_and_images() {
    let (_directory, pool) = test_pool().await;
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/movie/603"))
        .respond_with(
            ResponseTemplate::new(200).set_body_raw(MOVIE_DETAIL_JSON, "application/json"),
        )
        .expect(1)
        .mount(&server)
        .await;

    let provider = TmdbProvider::with_base_url("eyJtest-key", server.uri())
        .unwrap()
        .with_cache(MetadataCache::new(pool));

    let movie = provider.get_movie(603, None).await.unwrap();

    assert_eq!(movie.title, "The Matrix");
    assert_eq!(movie.ids.tmdb, Some(603));
    assert_eq!(movie.ids.imdb.as_deref(), Some("tt0133093"));
    assert_eq!(movie.year, Some(1999));
    assert_eq!(movie.runtime_minutes, Some(136));
    assert_eq!(movie.genres, vec!["Action".to_string()]);
    assert!(
        movie
            .poster
            .as_ref()
            .and_then(|poster| poster.url.as_deref())
            .is_some_and(|url| url.ends_with("/w342/poster.jpg"))
    );
}

#[tokio::test]
async fn get_series_and_season_map_details() {
    let (_directory, pool) = test_pool().await;
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/tv/1399"))
        .respond_with(
            ResponseTemplate::new(200).set_body_raw(SERIES_DETAIL_JSON, "application/json"),
        )
        .expect(1)
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/tv/1399/season/1"))
        .respond_with(
            ResponseTemplate::new(200).set_body_raw(SEASON_DETAIL_JSON, "application/json"),
        )
        .expect(1)
        .mount(&server)
        .await;

    let provider = TmdbProvider::with_base_url("eyJtest-key", server.uri())
        .unwrap()
        .with_cache(MetadataCache::new(pool));

    let series = provider.get_series(1399, None).await.unwrap();
    assert_eq!(series.name, "Game of Thrones");
    assert_eq!(series.ids.tvdb, Some(121361));
    assert_eq!(series.year, Some(2011));
    assert_eq!(series.seasons.len(), 1);
    assert_eq!(series.seasons[0].episode_count, Some(10));

    let season = provider.get_season(1399, 1, None).await.unwrap();
    assert_eq!(season.season_number, 1);
    assert_eq!(season.episodes.len(), 1);
    assert_eq!(season.episodes[0].episode_number, 1);
    assert_eq!(season.episodes[0].series_tmdb_id, 1399);
    assert_eq!(season.episodes[0].name, "Winter Is Coming");
}

#[tokio::test]
async fn tmdb_server_error_is_typed() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/movie/999"))
        .respond_with(ResponseTemplate::new(500))
        .expect(1)
        .mount(&server)
        .await;

    let provider = TmdbProvider::with_base_url("eyJtest-key", server.uri()).unwrap();
    let error = provider.get_movie(999, None).await.unwrap_err();

    match error {
        MetadataError::Status { status, .. } => assert_eq!(status, 500),
        other => panic!("expected a status error, got {other:?}"),
    }
}

#[test]
fn missing_api_key_has_clear_error() {
    let error = TmdbProvider::new("   ").unwrap_err();
    assert!(matches!(error, MetadataError::MissingApiKey));
    assert!(error.to_string().contains("ONERARRT_TMDB_API_KEY"));
}

#[test]
fn exact_title_and_year_is_auto_match() {
    let query = MatchQuery::parse("The Matrix (1999)");
    let outcome = evaluate(
        query,
        &[candidate("The Matrix", Some(1999), Some(603), None)],
    );

    assert_eq!(outcome.auto.len(), 1);
    assert!(outcome.auto[0].confidence >= AUTO_MATCH_THRESHOLD);
    assert_eq!(outcome.auto[0].class(), MatchClass::Auto);
    assert_eq!(outcome.auto[0].candidate.ids.tmdb, Some(603));
}

#[test]
fn year_mismatch_needs_confirmation() {
    let query = MatchQuery::parse("The Matrix (1999)");
    let outcome = evaluate(
        query,
        &[candidate("The Matrix", Some(1998), Some(603), None)],
    );

    assert_eq!(outcome.needs_confirmation.len(), 1);
    let confidence = outcome.needs_confirmation.items[0].best.confidence;
    assert!((CONFIRMATION_THRESHOLD..AUTO_MATCH_THRESHOLD).contains(&confidence));
    assert_eq!(
        outcome.needs_confirmation.items[0].best.class(),
        MatchClass::NeedsConfirmation
    );
}

#[test]
fn embedded_imdb_id_wins() {
    let query = MatchQuery::parse("The.Matrix.1999.1080p.BluRay.x264-GRP [imdb-tt0133093]");
    let outcome = evaluate(
        query,
        &[candidate(
            "The Matrix",
            Some(1999),
            Some(603),
            Some("tt0133093"),
        )],
    );

    assert_eq!(outcome.auto.len(), 1);
    assert!(outcome.auto[0].confidence >= AUTO_MATCH_THRESHOLD);
}

#[test]
fn embedded_tmdb_id_wins() {
    let query = MatchQuery::parse("The Matrix {tmdb-603}");
    let outcome = evaluate(
        query,
        &[candidate("The Matrix", Some(1999), Some(603), None)],
    );

    assert_eq!(outcome.auto.len(), 1);
    assert!(outcome.auto[0].confidence >= AUTO_MATCH_THRESHOLD);
}

#[test]
fn unrelated_title_has_no_match() {
    let query = MatchQuery::parse("Completely Different (2020)");
    let outcome = evaluate(
        query,
        &[candidate("The Matrix", Some(1999), Some(603), None)],
    );

    assert!(outcome.auto.is_empty());
    assert!(outcome.needs_confirmation.is_empty());
    assert_eq!(outcome.unmatched.len(), 1);
}

#[test]
fn normalize_title_strips_quality_year_and_release_group() {
    assert_eq!(
        normalize_title("The.Matrix.1999.1080p.BluRay.x264-GRP"),
        "the matrix"
    );
    assert_eq!(normalize_title("The Matrix (1999)"), "the matrix");
}

#[test]
fn normalize_title_strips_channel_layout_before_release_group() {
    assert_eq!(
        normalize_title("Bugonia.2025.MULTi.VFF.1080p.BluRay.x265.TrueHD.7.1-NOTAG"),
        "bugonia"
    );
}

#[test]
fn normalize_title_strips_release_group_with_an_internal_hyphen() {
    assert_eq!(
        normalize_title("The.Matrix.1999.1080p.BluRay.DTS.x264-D-Z0N3"),
        "the matrix"
    );
}

#[test]
fn normalize_title_strips_release_group_after_an_underscore() {
    assert_eq!(
        normalize_title("Nobody.2021.MULTi.WEBrip.1080p.x264_JiHEFF"),
        "nobody"
    );
    assert_eq!(
        normalize_title("South.Park.S23.TRUEFRENCH.1080p.x265.HEVC-Len_T"),
        "south park"
    );
}

#[test]
fn normalize_title_drops_a_bare_season_marker() {
    assert_eq!(
        normalize_title("From.S01.MULTi.VFF.1080p.WEB.EAC3.5.1.H264-TFA"),
        "from"
    );
}

#[test]
fn normalize_title_recognizes_glued_dolby_digital_channel_tags() {
    assert_eq!(
        normalize_title("The.Rover.2014.1080p.BluRay.DD5.1.x264-SA89"),
        "the rover"
    );
    assert_eq!(
        normalize_title("Step.Up.Revolution.2012.1080p.MA.WEB-DL.DDP5.1.H264-FIEND"),
        "step up revolution"
    );
    assert_eq!(
        normalize_title("12.Hommes.En.Colere.1957.MULTi.VFF.1080p.WEB-DL.EAC3.2.0.x264-Darkjedi"),
        "12 hommes en colere"
    );
}

#[test]
fn normalize_title_drops_bare_quality_and_channel_count_tags() {
    assert_eq!(
        normalize_title("Fantastic Mr. Fox (2009) MULTi VFF 1080p BluRay DTS-HD MA 5.1 x265-k7"),
        "fantastic mr fox"
    );
    assert_eq!(
        normalize_title("Ghostland.2018.MULTi.1080p.BluRay.Light.x264.AC3-ACOOL"),
        "ghostland"
    );
    assert_eq!(
        normalize_title(
            "Beverly.Hills.Cop.Axel.F.2024.MULTI.VFI.1080p.10bit.WEBRip.6CH.x265.HEVC-SERQPH"
        ),
        "beverly hills cop axel f"
    );
}

#[test]
fn normalize_title_stops_at_the_first_metadata_token_and_drops_everything_after() {
    // A quoted episode title and an uploader credit after `S01E01`: no fixed
    // noise-token list enumerates these, so the title must stop at the
    // episode marker instead of trying to filter what follows it.
    assert_eq!(
        normalize_title(
            "Psycho-Pass S01E01 ''Facteur Criminel'' Multi 1080P Bluray - Monkey D.Lulu"
        ),
        "psycho pass"
    );
    assert_eq!(
        normalize_title("From.S01E02.MULTi.VFF.1080p.WEB.EAC3.5.1.H264-TFA"),
        "from"
    );
}

#[test]
fn parse_embedded_ids_reads_all_formats() {
    let ids = parse_embedded_ids("Movie.2020.{tmdb-123}.[imdb-tt456].{tvdb-789}.mkv");
    assert_eq!(ids.tmdb, Some(123));
    assert_eq!(ids.imdb.as_deref(), Some("tt456"));
    assert_eq!(ids.tvdb, Some(789));

    let bracket_ids = parse_embedded_ids("Movie [tmdbid-42].[imdbid-tt007]");
    assert_eq!(bracket_ids.tmdb, Some(42));
    assert_eq!(bracket_ids.imdb.as_deref(), Some("tt007"));
}

#[test]
fn confidence_thresholds_classify() {
    assert_eq!(classify(AUTO_MATCH_THRESHOLD), MatchClass::Auto);
    assert_eq!(
        classify((CONFIRMATION_THRESHOLD + AUTO_MATCH_THRESHOLD) / 2.0),
        MatchClass::NeedsConfirmation
    );
    assert_eq!(classify(CONFIRMATION_THRESHOLD - 0.01), MatchClass::NoMatch);
}

#[test]
fn image_cache_path_is_deterministic() {
    let first = image_cache_path(ImageKind::Poster, ImageSize::W500);
    let second = image_cache_path(ImageKind::Poster, ImageSize::W500);
    assert_eq!(first, second);
    assert_eq!(first, PathBuf::from("cache/images/poster/w500"));
}
