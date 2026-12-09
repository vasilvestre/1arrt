use super::*;

pub(crate) async fn metadata_movie_search(
    State(state): State<AppState>,
    Query(params): Query<MetadataSearchQuery>,
) -> Result<Json<Vec<SearchCandidate>>, ApiError> {
    let client = tmdb(&state)?;
    let query = params.q.unwrap_or_default();
    let query = query.trim();
    if query.is_empty() {
        return Err(ApiError::bad_request("query parameter q is required"));
    }
    Ok(Json(client.search_movie(query, None).await?))
}

#[cfg(feature = "media")]
pub(crate) async fn metadata_series_search(
    State(state): State<AppState>,
    Query(params): Query<MetadataSearchQuery>,
) -> Result<Json<Vec<SearchCandidate>>, ApiError> {
    let client = tmdb(&state)?;
    let query = params.q.unwrap_or_default();
    let query = query.trim();
    if query.is_empty() {
        return Err(ApiError::bad_request("query parameter q is required"));
    }
    Ok(Json(client.search_series(query, None).await?))
}

#[cfg(feature = "media")]
pub(crate) async fn metadata_movie(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<MovieMetadata>, ApiError> {
    let client = tmdb(&state)?;
    Ok(Json(client.get_movie(id).await?))
}

#[cfg(feature = "media")]
pub(crate) async fn metadata_series(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<SeriesMetadata>, ApiError> {
    let client = tmdb(&state)?;
    Ok(Json(client.get_series(id).await?))
}

#[cfg(feature = "media")]
pub(crate) async fn metadata_season(
    State(state): State<AppState>,
    Path((id, season)): Path<(i64, i32)>,
) -> Result<Json<SeasonMetadata>, ApiError> {
    let client = tmdb(&state)?;
    Ok(Json(client.get_season(id, season).await?))
}

/// Match a filename against movie and series search results.
///
/// The best candidate decides the outcome. Confident matches are returned as `auto`.
/// Mid-confidence matches are stored in `confirmations` and returned with their row id.
#[cfg(feature = "media")]
pub(crate) async fn metadata_match(
    State(state): State<AppState>,
    Json(request): Json<MatchRequest>,
) -> Result<Json<MatchResponse>, ApiError> {
    let client = tmdb(&state)?;
    let filename = request.filename.trim().to_string();
    if filename.is_empty() {
        return Err(ApiError::bad_request("filename is required"));
    }

    let query = MatchQuery::parse(&filename);
    if query.title.is_empty() {
        return Err(ApiError::bad_request("filename does not contain a title"));
    }

    let movies = search_or_empty(client.search_movie(&query.title, query.year).await, "movie");
    let series = search_or_empty(
        client.search_series(&query.title, query.year).await,
        "series",
    );

    let mut combined = Vec::with_capacity(movies.len() + series.len());
    combined.extend(movies.iter().cloned());
    combined.extend(series.iter().cloned());

    let Some(best) = best_match(&query, &combined) else {
        return Ok(Json(MatchResponse {
            auto: Vec::new(),
            needs_confirmation: Vec::new(),
            unmatched: vec![query],
        }));
    };

    match best.class() {
        MatchClass::Auto => Ok(Json(MatchResponse {
            auto: vec![ScoredMatch::from(&best)],
            needs_confirmation: Vec::new(),
            unmatched: Vec::new(),
        })),
        MatchClass::NoMatch => Ok(Json(MatchResponse {
            auto: Vec::new(),
            needs_confirmation: Vec::new(),
            unmatched: vec![query],
        })),
        MatchClass::NeedsConfirmation => {
            let kind = if movies.iter().any(|item| item == &best.candidate) {
                "movie"
            } else {
                "series"
            };

            let mut alternatives: Vec<Match> = combined
                .iter()
                .filter(|candidate| *candidate != &best.candidate)
                .map(|candidate| Match {
                    confidence: score(&query, candidate),
                    candidate: candidate.clone(),
                })
                .filter(|scored| scored.confidence >= CONFIRMATION_THRESHOLD)
                .collect();
            alternatives.sort_by(|left, right| {
                right
                    .confidence
                    .partial_cmp(&left.confidence)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            alternatives.truncate(5);

            let candidate_json = serde_json::to_string(&best.candidate)
                .map_err(|error| ApiError::from(Error::Other(error.to_string())))?;
            let id = insert_confirmation(
                db_pool(&state)?,
                &filename,
                kind,
                &candidate_json,
                best.confidence,
            )
            .await?;

            Ok(Json(MatchResponse {
                auto: Vec::new(),
                needs_confirmation: vec![ConfirmationMatch {
                    id,
                    filename,
                    kind: kind.to_string(),
                    confidence: best.confidence,
                    query: query.clone(),
                    best: ScoredMatch::from(&best),
                    alternatives: alternatives.iter().map(ScoredMatch::from).collect(),
                }],
                unmatched: Vec::new(),
            }))
        }
    }
}

#[cfg(feature = "media")]
pub(crate) fn search_or_empty(
    result: Result<Vec<SearchCandidate>, MetadataError>,
    label: &str,
) -> Vec<SearchCandidate> {
    match result {
        Ok(results) => results,
        Err(error) => {
            tracing::warn!(kind = label, error = %error, "TMDB search failed while matching");
            Vec::new()
        }
    }
}

#[cfg(feature = "media")]
pub(crate) async fn insert_confirmation(
    pool: &SqlitePool,
    filename: &str,
    kind: &str,
    candidate_json: &str,
    confidence: f32,
) -> Result<i64, ApiError> {
    let result = sqlx::query(
        "INSERT INTO confirmations (filename, kind, candidate_json, confidence)
         VALUES (?, ?, ?, ?)",
    )
    .bind(filename)
    .bind(kind)
    .bind(candidate_json)
    .bind(f64::from(confidence))
    .execute(pool)
    .await
    .map_err(|error| ApiError::from(db_error(error)))?;
    Ok(result.last_insert_rowid())
}

#[cfg(feature = "media")]
pub(crate) async fn list_confirmations(
    State(state): State<AppState>,
) -> Result<Json<Vec<ConfirmationRow>>, ApiError> {
    let pool = db_pool(&state)?;
    let rows = sqlx::query(
        "SELECT id, filename, kind, candidate_json, confidence, created_at
         FROM confirmations ORDER BY id",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| ApiError::from(db_error(error)))?;

    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        items.push(confirmation_from_row(&row)?);
    }
    Ok(Json(items))
}

#[cfg(feature = "media")]
pub(crate) async fn accept_confirmation(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<ConfirmationRow>, ApiError> {
    let pool = db_pool(&state)?;
    let row = sqlx::query(
        "SELECT id, filename, kind, candidate_json, confidence, created_at
         FROM confirmations WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(|error| ApiError::from(db_error(error)))?
    .ok_or_else(|| ApiError::not_found(format!("confirmation not found: {id}")))?;

    let item = confirmation_from_row(&row)?;
    delete_confirmation_row(pool, id).await?;
    tracing::info!(id, filename = %item.filename, "confirmation accepted");
    Ok(Json(item))
}

#[cfg(feature = "media")]
pub(crate) async fn dismiss_confirmation(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&state)?;
    delete_confirmation_row(pool, id).await?;
    Ok(Json(json!({ "ok": true, "id": id })))
}

#[cfg(feature = "media")]
pub(crate) async fn delete_confirmation(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let pool = db_pool(&state)?;
    delete_confirmation_row(pool, id).await?;
    Ok(StatusCode::OK)
}

#[cfg(feature = "media")]
pub(crate) async fn delete_confirmation_row(pool: &SqlitePool, id: i64) -> Result<(), ApiError> {
    let result = sqlx::query("DELETE FROM confirmations WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map_err(|error| ApiError::from(db_error(error)))?;
    if result.rows_affected() == 0 {
        return Err(ApiError::not_found(format!("confirmation not found: {id}")));
    }
    Ok(())
}

#[cfg(feature = "media")]
pub(crate) fn confirmation_from_row(
    row: &sqlx::sqlite::SqliteRow,
) -> Result<ConfirmationRow, ApiError> {
    let confidence: f64 = row
        .try_get("confidence")
        .map_err(|error| ApiError::from(db_error(error)))?;
    Ok(ConfirmationRow {
        id: row
            .try_get("id")
            .map_err(|error| ApiError::from(db_error(error)))?,
        filename: row
            .try_get("filename")
            .map_err(|error| ApiError::from(db_error(error)))?,
        kind: row
            .try_get("kind")
            .map_err(|error| ApiError::from(db_error(error)))?,
        candidate_json: row
            .try_get("candidate_json")
            .map_err(|error| ApiError::from(db_error(error)))?,
        confidence: confidence as f32,
        created_at: row
            .try_get("created_at")
            .map_err(|error| ApiError::from(db_error(error)))?,
    })
}

#[derive(Deserialize)]
pub(crate) struct FindQuery {
    #[serde(default)]
    imdb: Option<String>,
    #[serde(default)]
    tvdb: Option<String>,
}

pub(crate) async fn metadata_find(
    State(s): State<AppState>,
    Query(q): Query<FindQuery>,
) -> Result<Json<Vec<SearchCandidate>>, ApiError> {
    let client = tmdb(&s)?;
    let (id, source) = if let Some(imdb) = q.imdb.filter(|v| !v.trim().is_empty()) {
        (imdb, "imdb_id")
    } else if let Some(tvdb) = q.tvdb.filter(|v| !v.trim().is_empty()) {
        (tvdb, "tvdb_id")
    } else {
        return Err(ApiError::bad_request("imdb or tvdb parameter is required"));
    };
    Ok(Json(client.find_by_external_id(&id, source).await?))
}

#[derive(Deserialize)]
pub(crate) struct ImageProxyQuery {
    url: String,
}

pub(crate) async fn image_proxy(
    Query(params): Query<ImageProxyQuery>,
) -> Result<Response, ApiError> {
    let url = params.url.trim();
    let allowed = std::env::var("ONERARRT_IMAGE_PROXY_ALLOW")
        .unwrap_or_else(|_| "https://image.tmdb.org/".to_string());
    let allowed = allowed
        .split(',')
        .map(str::trim)
        .filter(|prefix| !prefix.is_empty());
    if !allowed.clone().any(|prefix| url.starts_with(prefix)) {
        return Err(ApiError::bad_request("image url is not allowed"));
    }
    fetch_image(url).await
}

/// One client for every proxied image, so connections are reused and a slow TMDB
/// edge cannot pin a handler forever.
fn image_client() -> &'static reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

/// Fetch an image and serve it with a long cache lifetime: TMDB image URLs never change.
async fn fetch_image(url: &str) -> Result<Response, ApiError> {
    let parsed = reqwest::Url::parse(url)
        .map_err(|e| ApiError::bad_request(format!("invalid image url: {e}")))?;
    let resp = image_client()
        .get(parsed)
        .send()
        .await
        .map_err(|e| ApiError::from(Error::Other(format!("image fetch failed: {e}"))))?;
    if !resp.status().is_success() {
        return Err(ApiError::not_found(format!(
            "image fetch returned {}",
            resp.status()
        )));
    }
    let content_type = resp
        .headers()
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("image/jpeg")
        .to_string();
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| ApiError::from(Error::Other(format!("image body failed: {e}"))))?;
    Ok((
        [
            (axum::http::header::CONTENT_TYPE, content_type),
            (
                axum::http::header::CACHE_CONTROL,
                "public, max-age=31536000, immutable".to_string(),
            ),
        ],
        bytes,
    )
        .into_response())
}

/// The series folder of an episode file: its parent, or the one above a `Season 01`,
/// `S01` or `Specials` folder. Same rule as the web UI's grouping.
#[cfg(feature = "media")]
fn series_folder(path: &str) -> Option<String> {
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

/// Looks `id`'s title up on TMDB (the series folder for an episode) the first time
/// either image is asked for, and remembers the match (poster and backdrop, including
/// "no poster"/"no backdrop") in `metadata_json`, so TMDB is asked once per item.
#[cfg(feature = "media")]
async fn tmdb_match(state: &AppState, id: &str) -> Result<serde_json::Value, ApiError> {
    let pool = db_pool(state)?;
    let row = sqlx::query("SELECT kind, title, path, metadata_json FROM media_items WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?
        .ok_or_else(|| ApiError::not_found(format!("item not found: {id}")))?;
    let mut meta: serde_json::Value = row
        .try_get::<String, _>("metadata_json")
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| json!({}));
    // `match_status` records the last attempt's outcome, so a failed or ambiguous
    // match is not retried on every page view; also re-matches metadata cached
    // before this column existed, so a provider's clean title gets backfilled.
    if meta.get("match_status").is_none() {
        let kind: String = row.get("kind");
        let series = kind.eq_ignore_ascii_case("series") || kind.eq_ignore_ascii_case("anime");
        let name = if series {
            series_folder(&row.get::<String, _>("path"))
        } else {
            None
        }
        .unwrap_or_else(|| row.get("title"));
        let query = MatchQuery::parse(&name);

        let use_tvdb =
            kind.eq_ignore_ascii_case("anime") && anime_metadata_source(state).await == "tvdb";
        let candidates = if use_tvdb {
            tvdb(state)?
                .search(&query.title)
                .await
                .map_err(|e| ApiError::from(Error::Other(e.to_string())))?
        } else {
            let client = tmdb(state)?;
            if series {
                client.search_series(&query.title, query.year).await?
            } else {
                client.search_movie(&query.title, query.year).await?
            }
        };

        let outcome = evaluate(query, &candidates);
        let mut display_title = None;
        let match_status;

        if let Some(auto) = outcome.auto.into_iter().next() {
            let best = auto.candidate;
            meta["tmdb_id"] = json!(best.ids.tmdb);
            meta["tvdb_id"] = json!(best.ids.tvdb);
            meta["poster_url"] = json!(best.poster.clone().and_then(|p| p.url));
            meta["overview"] = json!(best.overview.clone());
            display_title = Some(best.title.clone());
            meta["title"] = json!(display_title);
            meta["backdrop_url"] = json!(best.backdrop.clone().and_then(|p| p.url));
            match_status = "matched";

            // Localized titles cost one extra detail call, cached by the provider,
            // and only when the item is first displayed.
            if !use_tvdb && let Some(tmdb_id) = meta["tmdb_id"].as_i64() {
                let client = tmdb(state)?;
                let translations = if series {
                    client
                        .get_series(tmdb_id)
                        .await
                        .map(|meta| meta.translations)
                } else {
                    client
                        .get_movie(tmdb_id)
                        .await
                        .map(|meta| meta.translations)
                };
                if let Ok(translations) = translations
                    && !translations.is_empty()
                    && let Ok(value) = serde_json::to_value(&translations)
                {
                    meta["translations"] = value;
                }
            }
        } else if let Some(pending) = outcome.needs_confirmation.items.into_iter().next() {
            match_status = "needs_confirmation";
            let mut candidates = vec![match_candidate_json(&pending.best)];
            candidates.extend(pending.alternatives.iter().map(match_candidate_json));
            meta["match_candidates"] = json!(candidates);
        } else {
            match_status = "unmatched";
        }

        meta["match_status"] = json!(match_status);
        sqlx::query(
            "UPDATE media_items SET metadata_json = ?, display_title = COALESCE(?, display_title), match_status = ? WHERE id = ?",
        )
        .bind(meta.to_string())
        .bind(&display_title)
        .bind(match_status)
        .bind(id)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    }
    Ok(meta)
}

/// A candidate's essential fields, cheap to cache since the search call already
/// fetched them: picking one later needs no extra provider request.
fn match_candidate_json(m: &Match) -> serde_json::Value {
    let c = &m.candidate;
    json!({
        "tmdb_id": c.ids.tmdb,
        "tvdb_id": c.ids.tvdb,
        "title": c.title,
        "year": c.year,
        "poster_url": c.poster.as_ref().and_then(|p| p.url.clone()),
        "backdrop_url": c.backdrop.as_ref().and_then(|p| p.url.clone()),
        "overview": c.overview,
        "confidence": m.confidence,
    })
}

/// `GET /api/v1/items/{id}/poster`: the item's TMDB poster.
#[cfg(feature = "media")]
pub(crate) async fn item_poster(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let meta = tmdb_match(&state, &id).await?;
    match meta["poster_url"].as_str() {
        Some(url) => fetch_image(url).await,
        None => Err(ApiError::not_found("no poster for this item")),
    }
}

/// `GET /api/v1/items/{id}/backdrop`: the item's TMDB backdrop, for a hero banner.
#[cfg(feature = "media")]
pub(crate) async fn item_backdrop(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let meta = tmdb_match(&state, &id).await?;
    match meta["backdrop_url"].as_str() {
        Some(url) => fetch_image(url).await,
        None => Err(ApiError::not_found("no backdrop for this item")),
    }
}

/// `GET /api/v1/items/{id}/overview`: the item's TMDB synopsis, for the detail pages.
#[cfg(feature = "media")]
pub(crate) async fn item_overview(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let meta = tmdb_match(&state, &id).await?;
    Ok(Json(json!({ "overview": meta["overview"].as_str() })))
}

/// `GET /api/v1/items/{id}/missing-episodes`: episodes TMDB lists for `id`'s series that
/// have no file on disk, grouped by season. Matches the series once like the poster
/// endpoint; returns an empty list when the item is not an episode or TMDB has no match.
#[cfg(feature = "media")]
pub(crate) async fn missing_episodes(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&state)?;
    let row = sqlx::query("SELECT kind, title, path, metadata_json FROM media_items WHERE id = ?")
        .bind(&id)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?
        .ok_or_else(|| ApiError::not_found(format!("item not found: {id}")))?;
    let kind: String = row.get("kind");
    let series = kind.eq_ignore_ascii_case("series") || kind.eq_ignore_ascii_case("anime");
    let Some(series_name) = series
        .then(|| series_folder(&row.get::<String, _>("path")))
        .flatten()
    else {
        return Ok(Json(json!({"tmdb_id": null, "seasons": []})));
    };

    let mut meta: serde_json::Value = row
        .try_get::<String, _>("metadata_json")
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| json!({}));
    let client = tmdb(&state)?;
    if meta.get("tmdb_id").is_none() {
        let query = MatchQuery::parse(&series_name);
        let found = client.search_series(&query.title, query.year).await?;
        let best = found.into_iter().next();
        meta["tmdb_id"] = json!(best.as_ref().and_then(|c| c.ids.tmdb));
        meta["poster_url"] = json!(best.and_then(|c| c.poster).and_then(|p| p.url));
        sqlx::query("UPDATE media_items SET metadata_json = ? WHERE id = ?")
            .bind(meta.to_string())
            .bind(&id)
            .execute(pool)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    }
    let Some(tmdb_id) = meta["tmdb_id"].as_i64() else {
        return Ok(Json(json!({"tmdb_id": null, "seasons": []})));
    };

    let rows = sqlx::query("SELECT path, season, episode FROM episodes")
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let on_disk: std::collections::HashSet<(i64, i64)> = rows
        .iter()
        .filter(|r| {
            series_folder(&r.get::<String, _>("path")).as_deref() == Some(series_name.as_str())
        })
        .map(|r| (r.get::<i64, _>("season"), r.get::<i64, _>("episode")))
        .collect();

    let series_meta = client.get_series(tmdb_id).await?;
    let mut seasons = Vec::new();
    for summary in &series_meta.seasons {
        if summary.season_number == 0 {
            continue; // specials are not tracked as missing
        }
        let season_meta = client.get_season(tmdb_id, summary.season_number).await?;
        let missing: Vec<serde_json::Value> = season_meta
            .episodes
            .iter()
            .filter(|e| {
                !on_disk.contains(&(
                    i64::from(summary.season_number),
                    i64::from(e.episode_number),
                ))
            })
            .map(|e| {
                json!({
                    "episode_number": e.episode_number,
                    "title": e.name,
                    "air_date": e.air_date,
                })
            })
            .collect();
        if !missing.is_empty() {
            seasons.push(json!({"season_number": summary.season_number, "missing": missing}));
        }
    }
    Ok(Json(json!({"tmdb_id": tmdb_id, "seasons": seasons})))
}

#[derive(Deserialize)]
pub(crate) struct DiscoverQuery {
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    list: Option<String>,
}

pub(crate) async fn metadata_discover(
    State(s): State<AppState>,
    Query(q): Query<DiscoverQuery>,
) -> Result<Json<Vec<SearchCandidate>>, ApiError> {
    let client = tmdb(&s)?;
    let kind = q.kind.unwrap_or_else(|| "movie".to_string());
    let list = q.list.unwrap_or_else(|| "trending".to_string());
    Ok(Json(client.discover(&kind, &list).await?))
}

pub(crate) async fn tvdb_search(
    State(_s): State<AppState>,
    Query(params): Query<MetadataSearchQuery>,
) -> Result<Json<Vec<SearchCandidate>>, ApiError> {
    let query = params.q.unwrap_or_default();
    let query = query.trim().to_string();
    if query.is_empty() {
        return Err(ApiError::bad_request("query parameter q is required"));
    }
    let provider = crate::media::tvdb::TvdbProvider::from_env().ok_or_else(|| {
        ApiError::service_unavailable("TVDB API key is not configured; set ONERARRT_TVDB_API_KEY")
    })?;
    let results = provider
        .search(&query)
        .await
        .map_err(|e| ApiError::from(Error::Other(e.to_string())))?;
    Ok(Json(results))
}

/// Settings > General > Metadata: whether TMDB and TVDB are connected, where TMDB's key
/// comes from, and which one matches anime. The keys themselves never leave the server.
pub(crate) async fn get_metadata_settings(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let saved =
        sqlx::query_scalar::<_, String>("SELECT value FROM settings WHERE key = 'tmdb_api_key'")
            .fetch_optional(db_pool(&s)?)
            .await
            .map_err(|error| ApiError::from(db_error(error)))?
            .is_some();
    let source = match (saved, s.tmdb_configured()) {
        (true, _) => "settings",
        (false, true) => "config",
        (false, false) => "none",
    };
    Ok(Json(json!({
        "tmdb_configured": s.tmdb_configured(),
        "source": source,
        "tvdb_configured": s.tvdb_configured(),
        "anime_metadata_source": anime_metadata_source(&s).await,
    })))
}

#[derive(Deserialize)]
pub(crate) struct MetadataSettingsReq {
    /// Omitted leaves TMDB as it is; `""` disconnects it.
    #[serde(default)]
    tmdb_api_key: Option<String>,
    /// Omitted leaves TVDB as it is; `""` disconnects it.
    #[serde(default)]
    tvdb_api_key: Option<String>,
    /// "tmdb" or "tvdb": which one matches anime. Omitted keeps the saved value.
    #[serde(default)]
    anime_metadata_source: Option<String>,
}

/// The saved choice of provider for anime, "tmdb" by default.
async fn anime_metadata_source(state: &AppState) -> String {
    let Ok(pool) = db_pool(state) else {
        return "tmdb".to_string();
    };
    sqlx::query_scalar::<_, String>(
        "SELECT value FROM settings WHERE key = 'anime_metadata_source'",
    )
    .fetch_optional(pool)
    .await
    .ok()
    .flatten()
    .unwrap_or_else(|| "tmdb".to_string())
}

/// Connect TMDB and/or TVDB with a key, each checked with its own provider first, or
/// forget a saved key (back to config.toml or the environment). Applies at once.
pub(crate) async fn save_metadata_settings(
    State(s): State<AppState>,
    Json(body): Json<MetadataSettingsReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?.clone();

    if let Some(key) = &body.tmdb_api_key {
        let key = key.trim();
        if key.is_empty() {
            sqlx::query("DELETE FROM settings WHERE key = 'tmdb_api_key'")
                .execute(&pool)
                .await
                .map_err(|error| ApiError::from(db_error(error)))?;
            s.set_tmdb(
                tmdb_from_key(pool.clone(), config_tmdb_key(s.config.as_ref()))
                    .map_err(ApiError::from)?,
            );
        } else {
            // Ask TMDB before saving, so a mistyped key is refused here and not on every poster.
            TmdbProvider::new(key)
                .map_err(|error| ApiError::bad_request(error.to_string()))?
                .load_configuration()
                .await
                .map_err(|error| {
                    ApiError::bad_request(format!("TMDB refused this key: {error}"))
                })?;
            sqlx::query(
                "INSERT INTO settings (key, value, updated_at) VALUES ('tmdb_api_key', ?, datetime('now'))
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            )
            .bind(key)
            .execute(&pool)
            .await
            .map_err(|error| ApiError::from(db_error(error)))?;
            s.set_tmdb(tmdb_from_key(pool.clone(), Some(key.to_string())).map_err(ApiError::from)?);
            tracing::info!("TMDB key saved from settings");
        }
    }

    if let Some(key) = &body.tvdb_api_key {
        let key = key.trim();
        if key.is_empty() {
            sqlx::query("DELETE FROM settings WHERE key = 'tvdb_api_key'")
                .execute(&pool)
                .await
                .map_err(|error| ApiError::from(db_error(error)))?;
            s.set_tvdb(None);
        } else {
            let provider = crate::media::tvdb::TvdbProvider::new(key);
            provider.validate().await.map_err(|error| {
                ApiError::bad_request(format!("TVDB refused this key: {error}"))
            })?;
            sqlx::query(
                "INSERT INTO settings (key, value, updated_at) VALUES ('tvdb_api_key', ?, datetime('now'))
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            )
            .bind(key)
            .execute(&pool)
            .await
            .map_err(|error| ApiError::from(db_error(error)))?;
            s.set_tvdb(Some(std::sync::Arc::new(provider)));
            tracing::info!("TVDB key saved from settings");
        }
    }

    if let Some(source) = &body.anime_metadata_source {
        let source = source.trim();
        if !matches!(source, "tmdb" | "tvdb") {
            return Err(ApiError::bad_request(
                "anime_metadata_source must be \"tmdb\" or \"tvdb\"",
            ));
        }
        sqlx::query(
            "INSERT INTO settings (key, value, updated_at) VALUES ('anime_metadata_source', ?, datetime('now'))
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
        )
        .bind(source)
        .execute(&pool)
        .await
        .map_err(|error| ApiError::from(db_error(error)))?;
    }

    get_metadata_settings(State(s)).await
}
