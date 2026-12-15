use super::*;
use crate::media::metadata::series_folder;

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
    Ok(Json(client.get_movie(id, None).await?))
}

#[cfg(feature = "media")]
pub(crate) async fn metadata_series(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<SeriesMetadata>, ApiError> {
    let client = tmdb(&state)?;
    Ok(Json(client.get_series(id, None).await?))
}

#[cfg(feature = "media")]
pub(crate) async fn metadata_season(
    State(state): State<AppState>,
    Path((id, season)): Path<(i64, i32)>,
) -> Result<Json<SeasonMetadata>, ApiError> {
    let client = tmdb(&state)?;
    Ok(Json(client.get_season(id, season, None).await?))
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
pub(crate) async fn fetch_image(url: &str) -> Result<Response, ApiError> {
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

/// The TMDB id of the same title, for an item TVDB matched. Empty when TMDB has
/// no confident candidate, so the item keeps its TVDB identity alone.
#[cfg(feature = "media")]
async fn tmdb_id_for_text(state: &AppState, series: bool, name: &str) -> Option<i64> {
    let query = MatchQuery::parse(name);
    let client = tmdb(state).ok()?;
    let candidates = if series {
        client.search_series(&query.title, query.year).await.ok()?
    } else {
        client.search_movie(&query.title, query.year).await.ok()?
    };
    let best = evaluate(query, &candidates).auto.into_iter().next()?;
    best.candidate.ids.tmdb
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
        let mut matched_year: Option<i32> = None;
        let match_status;

        if let Some(auto) = outcome.auto.into_iter().next() {
            let best = auto.candidate;
            meta["tmdb_id"] = json!(best.ids.tmdb);
            meta["tvdb_id"] = json!(best.ids.tvdb);
            meta["poster_url"] = json!(best.poster.clone().and_then(|p| p.url));
            meta["overview"] = json!(best.overview.clone());
            matched_year = best.year;
            display_title = Some(best.title.clone());
            meta["title"] = json!(display_title);
            meta["backdrop_url"] = json!(best.backdrop.clone().and_then(|p| p.url));
            match_status = "matched";

            // Localized titles cost one extra detail call, cached by the provider,
            // and only when the item is first displayed.
            // A TVDB match stores no TMDB id, but TMDB is what carries the synopsis,
            // the cast and the translations. Ask TMDB for the same title too.
            if use_tvdb && meta["tmdb_id"].is_null() {
                meta["tmdb_id"] = json!(tmdb_id_for_text(state, series, &name).await);
            }
            if let Some(tmdb_id) = meta["tmdb_id"].as_i64() {
                let client = tmdb(state)?;
                let translations = if series {
                    client
                        .get_series(tmdb_id, None)
                        .await
                        .map(|meta| meta.translations)
                } else {
                    client
                        .get_movie(tmdb_id, None)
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
        // The provider's year reaches the tiles without a second request; a year
        // already parsed from the file name wins, so the scan stays the source.
        sqlx::query(
            "UPDATE media_items SET metadata_json = ?, display_title = COALESCE(?, display_title), match_status = ?, year = COALESCE(NULLIF(year, 0), ?) WHERE id = ?",
        )
        .bind(meta.to_string())
        .bind(&display_title)
        .bind(match_status)
        .bind(matched_year)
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

#[cfg(feature = "media")]
#[derive(Debug, Deserialize)]
pub(crate) struct BackdropQuery {
    /// `w1280` for a full-width hero; anything else keeps the stored `w780`.
    size: Option<String>,
}

/// `GET /api/v1/items/{id}/backdrop[?size=w1280]`: the item's TMDB backdrop, for a
/// landscape card, or at `w1280` for the full-width hero.
#[cfg(feature = "media")]
pub(crate) async fn item_backdrop(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<BackdropQuery>,
) -> Result<Response, ApiError> {
    let meta = tmdb_match(&state, &id).await?;
    match meta["backdrop_url"].as_str() {
        Some(url) => fetch_image(&backdrop_at(url, q.size.as_deref())).await,
        None => Err(ApiError::not_found("no backdrop for this item")),
    }
}

/// `url` (a stored TMDB `w780` backdrop) at `size`, when `size` is one of the others this
/// server serves: `w1280` for a full-width hero, `w300` for a picture only averaged, such as
/// the ambient wash behind a page.
#[cfg(feature = "media")]
fn backdrop_at(url: &str, size: Option<&str>) -> String {
    match size {
        Some(size @ ("w300" | "w1280")) => url.replacen("/w780/", &format!("/{size}/"), 1),
        _ => url.to_string(),
    }
}

/// `GET /api/v1/items/{id}/logo`: the title's TMDB logo in the viewer's language, a
/// transparent PNG the streaming hero shows in place of its title text.
#[cfg(feature = "media")]
pub(crate) async fn item_logo(
    State(state): State<AppState>,
    Path(id): Path<String>,
    current: Option<Extension<CurrentUser>>,
) -> Result<Response, ApiError> {
    let series = item_facts(&state, &id).await?.series;
    let meta = tmdb_match(&state, &id).await?;
    let Some(tmdb_id) = meta["tmdb_id"].as_i64() else {
        return Err(ApiError::not_found("no logo for this item"));
    };
    let language = view_language(&state, current.as_deref()).await;
    let language = Some(language.as_str()).filter(|language| !language.is_empty());
    match tmdb(&state)?.get_logo(series, tmdb_id, language).await {
        Ok(Some(url)) => fetch_image(&url).await,
        _ => Err(ApiError::not_found("no logo for this item")),
    }
}

/// `GET /api/v1/items/{id}/details`: synopsis, genres, rating, cast and crew for the
/// detail and seasons pages. Matches the title once like the poster endpoint.
#[cfg(feature = "media")]
pub(crate) async fn item_details(
    State(state): State<AppState>,
    Path(id): Path<String>,
    current: Option<Extension<CurrentUser>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let facts = item_facts(&state, &id).await?;
    let series = facts.series;
    let meta = tmdb_match(&state, &id).await?;
    let language = view_language(&state, current.as_deref()).await;
    let language = Some(language.as_str()).filter(|language| !language.is_empty());
    let library = json!({
        "monitored": facts.monitored,
        "quality_profile": facts.quality_profile,
        "added_at": facts.added_at,
    });
    let Some(tmdb_id) = meta["tmdb_id"].as_i64() else {
        let mut out = json!({"tmdb_id": null, "cast": [], "crew": []});
        for (key, value) in library.as_object().expect("object") {
            out[key] = value.clone();
        }
        return Ok(Json(out));
    };
    let client = tmdb(&state)?;
    let credits = client
        .get_credits(series, tmdb_id)
        .await
        .unwrap_or_default();

    let mut out = json!({
        "tmdb_id": tmdb_id,
        "cast": credits.cast.iter().map(credit_json).collect::<Vec<_>>(),
        "crew": credits.crew.iter().map(credit_json).collect::<Vec<_>>(),
    });
    out["monitored"] = library["monitored"].clone();
    out["quality_profile"] = library["quality_profile"].clone();
    out["added_at"] = library["added_at"].clone();
    if series {
        let detail = client.get_series(tmdb_id, language).await?;
        out["title"] = json!(detail.name);
        out["overview"] = json!(detail.overview);
        out["genres"] = json!(detail.genres);
        out["vote_average"] = json!(detail.vote_average);
        out["release_date"] = json!(detail.first_air_date);
        out["status"] = json!(detail.status);
        remember_translations(&state, &id, &detail.translations).await;
        remember_year(&state, &id, detail.first_air_date.as_deref()).await;
    } else {
        let detail = client.get_movie(tmdb_id, language).await?;
        out["title"] = json!(detail.title);
        out["overview"] = json!(detail.overview);
        out["tagline"] = json!(detail.tagline);
        out["genres"] = json!(detail.genres);
        out["runtime_minutes"] = json!(detail.runtime_minutes);
        out["vote_average"] = json!(detail.vote_average);
        out["release_date"] = json!(detail.release_date);
        out["status"] = json!(detail.status);
        remember_translations(&state, &id, &detail.translations).await;
        remember_year(&state, &id, detail.release_date.as_deref()).await;
    }
    Ok(Json(out))
}

/// Keep the localized titles the provider just sent, so library tiles list the
/// item in the viewer's language without another call.
#[cfg(feature = "media")]
async fn remember_translations(
    state: &AppState,
    id: &str,
    translations: &std::collections::BTreeMap<String, crate::media::metadata::LocalizedText>,
) {
    if translations.is_empty() {
        return;
    }
    let Ok(pool) = db_pool(state) else {
        return;
    };
    let Ok(Some(raw)) =
        sqlx::query_scalar::<_, String>("SELECT metadata_json FROM media_items WHERE id = ?")
            .bind(id)
            .fetch_optional(pool)
            .await
    else {
        return;
    };
    let mut meta: serde_json::Value = serde_json::from_str(&raw)
        .ok()
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| json!({}));
    if meta.get("translations").is_some() {
        return;
    }
    meta["translations"] = json!(translations);
    let _ = sqlx::query("UPDATE media_items SET metadata_json = ? WHERE id = ?")
        .bind(meta.to_string())
        .bind(id)
        .execute(pool)
        .await;
}

/// Fill the localized titles of items the scan matched before the server stored
/// translations, so the library lists them in the viewer's language without
/// anyone opening each tile first. Runs once at boot, on cached answers after the
/// first pass.
#[cfg(feature = "media")]
pub(crate) async fn backfill_translations(state: &AppState) {
    let Ok(pool) = db_pool(state) else {
        return;
    };
    let language = display_language(pool, None).await;
    let language = Some(language.as_str()).filter(|language| !language.is_empty());
    let Ok(rows) = sqlx::query_as::<_, (String, String, Option<i64>)>(
        "SELECT id, kind, json_extract(metadata_json, '$.tmdb_id') FROM media_items \
         WHERE metadata_json LIKE '%\"tmdb_id\"%' \
           AND metadata_json NOT LIKE '%\"translations\"%' \
         LIMIT 500",
    )
    .fetch_all(pool)
    .await
    else {
        return;
    };
    for (id, kind, tmdb_id) in rows {
        let Some(tmdb_id) = tmdb_id else {
            continue;
        };
        let Ok(client) = tmdb(state) else {
            return;
        };
        if matches!(kind.as_str(), "series" | "anime") {
            let Ok(detail) = client.get_series(tmdb_id, language).await else {
                continue;
            };
            remember_translations(state, &id, &detail.translations).await;
            remember_year(state, &id, detail.first_air_date.as_deref()).await;
        } else {
            let Ok(detail) = client.get_movie(tmdb_id, language).await else {
                continue;
            };
            remember_translations(state, &id, &detail.translations).await;
            remember_year(state, &id, detail.release_date.as_deref()).await;
        }
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    }
}

/// Store a year the provider knows when the scan did not find one, so tiles and
/// filters get it on the next library load.
#[cfg(feature = "media")]
async fn remember_year(state: &AppState, id: &str, release_date: Option<&str>) {
    let Some(year) = release_date
        .and_then(|date| date.get(0..4))
        .and_then(|y| y.parse::<i32>().ok())
    else {
        return;
    };
    let Ok(pool) = db_pool(state) else {
        return;
    };
    let _ =
        sqlx::query("UPDATE media_items SET year = ? WHERE id = ? AND (year IS NULL OR year = 0)")
            .bind(year)
            .bind(id)
            .execute(pool)
            .await;
}

/// What a tile shows for one episode file, in the viewer's language.
#[cfg(feature = "media")]
fn episode_display_title(series: &str, season: i64, episode: i64, name: &str) -> String {
    let code = format!("S{season:02}E{episode:02}");
    let name = name.trim();
    if name.is_empty() {
        format!("{series} · {code}")
    } else {
        format!("{series} · {code} · {name}")
    }
}

/// Give one episode file the title the provider knows, once.
#[cfg(feature = "media")]
async fn remember_episode_title(pool: &SqlitePool, id: &str, title: &str) {
    let _ = sqlx::query(
        "UPDATE media_items SET display_title = ?
         WHERE id = ? AND (display_title IS NULL OR display_title = '')",
    )
    .bind(title)
    .bind(id)
    .execute(pool)
    .await;
}

/// One credit as the UI takes it: a name, a role, and a photo when TMDB has one.
#[cfg(feature = "media")]
fn credit_json(credit: &crate::media::metadata::Credit) -> serde_json::Value {
    json!({
        "name": credit.name,
        "role": credit.role,
        "photo_url": credit.photo.as_ref().and_then(|photo| photo.url.clone()),
    })
}

/// What the index says about one item, whether or not TMDB knows it.
#[cfg(feature = "media")]
struct ItemFacts {
    series: bool,
    monitored: bool,
    quality_profile: Option<String>,
    added_at: Option<String>,
}

#[cfg(feature = "media")]
async fn item_facts(state: &AppState, id: &str) -> Result<ItemFacts, ApiError> {
    let pool = db_pool(state)?;
    let row = sqlx::query(
        "SELECT kind, monitor_mode, quality_profile, datetime(mtime, 'unixepoch') AS added_at
         FROM media_items WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?
    .ok_or_else(|| ApiError::not_found(format!("item not found: {id}")))?;
    use sqlx::Row;
    let kind: String = row.try_get("kind").unwrap_or_default();
    let monitor_mode: String = row.try_get("monitor_mode").unwrap_or_default();
    Ok(ItemFacts {
        series: kind.eq_ignore_ascii_case("series") || kind.eq_ignore_ascii_case("anime"),
        monitored: monitor_mode != "none",
        quality_profile: row.try_get("quality_profile").ok().flatten(),
        added_at: row.try_get("added_at").ok().flatten(),
    })
}

/// The TVDB/TMDB id of the series an episode file belongs to. Reuses the row's cached
/// match, and searches TMDB once by folder name when the row has none.
#[cfg(feature = "media")]
async fn series_tmdb_id(
    state: &AppState,
    id: &str,
    series_name: &str,
    meta: &mut serde_json::Value,
) -> Result<Option<i64>, ApiError> {
    if let Some(tmdb_id) = meta["tmdb_id"].as_i64() {
        return Ok(Some(tmdb_id));
    }
    let client = tmdb(state)?;
    let query = MatchQuery::parse(series_name);
    let found = client.search_series(&query.title, query.year).await?;
    let best = evaluate(query, &found).auto.into_iter().next();
    meta["tmdb_id"] = json!(best.as_ref().and_then(|m| m.candidate.ids.tmdb));
    meta["poster_url"] = json!(best.and_then(|m| m.candidate.poster).and_then(|p| p.url));
    sqlx::query("UPDATE media_items SET metadata_json = ? WHERE id = ?")
        .bind(meta.to_string())
        .bind(id)
        .execute(db_pool(state)?)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(meta["tmdb_id"].as_i64())
}

/// Language the detail, seasons and episode pages ask TMDB for, so synopses,
/// episode names and genre labels come back in the viewer's language.
#[cfg(feature = "media")]
async fn view_language(state: &AppState, current: Option<&CurrentUser>) -> String {
    let stored = match db_pool(state) {
        Ok(pool) => display_language(pool, current).await,
        Err(_) => String::new(),
    };
    crate::domain::languages::tmdb_language(&stored).unwrap_or_default()
}

/// The language every viewer shares, with no personal override. A materialized
/// title is written once for the whole library, so only this language may fill it;
/// otherwise one viewer's private language freezes the tiles of the others.
#[cfg(feature = "media")]
async fn shared_language(state: &AppState) -> String {
    let Ok(pool) = db_pool(state) else {
        return String::new();
    };
    // The interface language only: a personal `metadata_language` belongs to one
    // viewer and must not decide what everyone else reads in the grid.
    let stored =
        sqlx::query_scalar::<_, String>("SELECT value FROM settings WHERE key = 'ui_language'")
            .fetch_optional(pool)
            .await
            .ok()
            .flatten()
            .unwrap_or_default();
    crate::domain::languages::tmdb_language(&stored).unwrap_or_default()
}

/// `GET /api/v1/items/{id}/episodes`: every episode TMDB lists for the item's series,
/// grouped by season, each marked `on_disk` when a file exists. Matches the series once
/// like the poster endpoint; returns an empty list when the item has no series match.
#[cfg(feature = "media")]
pub(crate) async fn series_episodes(
    State(state): State<AppState>,
    Path(id): Path<String>,
    current: Option<Extension<CurrentUser>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&state)?;
    let language = view_language(&state, current.as_deref()).await;
    let shared_titles = language == shared_language(&state).await;
    let language = Some(language.as_str()).filter(|language| !language.is_empty());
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
    let Some(tmdb_id) = series_tmdb_id(&state, &id, &series_name, &mut meta).await? else {
        return Ok(Json(json!({"tmdb_id": null, "seasons": []})));
    };
    let client = tmdb(&state)?;

    let rows = sqlx::query(
        "SELECT e.path, e.season, e.episode, m.id, m.size, m.display_title
         FROM episodes e LEFT JOIN media_items m ON m.path = e.path",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let rows: Vec<_> = rows
        .into_iter()
        .filter(|r| {
            series_folder(&r.get::<String, _>("path")).as_deref() == Some(series_name.as_str())
        })
        .collect();
    let on_disk: std::collections::HashSet<(i64, i64)> = rows
        .iter()
        .map(|r| (r.get::<i64, _>("season"), r.get::<i64, _>("episode")))
        .collect();
    let sizes: std::collections::HashMap<(i64, i64), i64> = rows
        .iter()
        .filter_map(|r| {
            let size: Option<i64> = r.try_get("size").ok();
            size.map(|size| ((r.get("season"), r.get("episode")), size))
        })
        .collect();

    // File rows whose tile still shows the release name, keyed by season and episode.
    let untitled: std::collections::HashMap<(i64, i64), String> = rows
        .iter()
        .filter(|r| {
            r.try_get::<Option<String>, _>("display_title")
                .ok()
                .flatten()
                .is_none()
        })
        .filter_map(|r| {
            let id: Option<String> = r.try_get("id").ok().flatten();
            id.map(|id| ((r.get("season"), r.get("episode")), id))
        })
        .collect();

    let series_meta = client.get_series(tmdb_id, language).await?;
    let mut seasons = Vec::new();
    for summary in &series_meta.seasons {
        if summary.season_number == 0 {
            continue; // specials are not tracked
        }
        let season_meta = client
            .get_season(tmdb_id, summary.season_number, language)
            .await?;
        let season_number = i64::from(summary.season_number);
        let episodes: Vec<serde_json::Value> = season_meta
            .episodes
            .iter()
            .map(|e| {
                json!({
                    "episode_number": e.episode_number,
                    "name": e.name,
                    "overview": e.overview,
                    "air_date": e.air_date,
                    "runtime_minutes": e.runtime_minutes,
                    "still_url": e.still.as_ref().and_then(|still| still.url.clone()),
                    "vote_average": e.vote_average,
                    "on_disk": on_disk.contains(&(season_number, i64::from(e.episode_number))),
                    "size": sizes.get(&(season_number, i64::from(e.episode_number))),
                })
            })
            .collect();
        // A tile reads "Attack on Titan · S04E01 · The Other Side of the Sea" instead
        // of the release name as soon as the season has been opened once.
        if shared_titles {
            for e in &season_meta.episodes {
                let key = (season_number, i64::from(e.episode_number));
                let Some(item_id) = untitled.get(&key) else {
                    continue;
                };
                let title = episode_display_title(&series_meta.name, key.0, key.1, &e.name);
                remember_episode_title(pool, item_id, &title).await;
            }
        }
        if !episodes.is_empty() {
            seasons.push(json!({
                "season_number": summary.season_number,
                "name": season_meta.name,
                "overview": season_meta.overview,
                "episodes": episodes,
            }));
        }
    }
    Ok(Json(
        json!({"tmdb_id": tmdb_id, "title": series_meta.name, "seasons": seasons}),
    ))
}

/// `GET /api/v1/items/{id}/episode-details`: one episode file with its own TMDB
/// description, still and guest cast, for the episode page.
#[cfg(feature = "media")]
pub(crate) async fn episode_details(
    State(state): State<AppState>,
    Path(id): Path<String>,
    current: Option<Extension<CurrentUser>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&state)?;
    let language = view_language(&state, current.as_deref()).await;
    let shared_titles = language == shared_language(&state).await;
    let language = Some(language.as_str()).filter(|language| !language.is_empty());
    let row = sqlx::query(
        "SELECT m.path, m.size, m.metadata_json, \
         (SELECT e.season FROM episodes e WHERE e.path = m.path ORDER BY e.episode LIMIT 1) AS season, \
         (SELECT e.episode FROM episodes e WHERE e.path = m.path ORDER BY e.episode LIMIT 1) AS episode \
         FROM media_items m WHERE m.id = ?",
    )
    .bind(&id)
    .fetch_optional(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?
    .ok_or_else(|| ApiError::not_found(format!("item not found: {id}")))?;
    let path: String = row.try_get("path").unwrap_or_default();
    let season: Option<i64> = row.try_get("season").ok().flatten();
    let episode: Option<i64> = row.try_get("episode").ok().flatten();
    let size: Option<i64> = row.try_get("size").ok().flatten();
    let (Some(season), Some(episode)) = (season, episode) else {
        return Err(ApiError::not_found(format!("item is not an episode: {id}")));
    };
    let mut meta: serde_json::Value = row
        .try_get::<String, _>("metadata_json")
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| json!({}));
    let series_name = series_folder(&path).unwrap_or_default();
    let mut out = json!({"season": season, "episode": episode, "size": size});
    let Some(tmdb_id) = series_tmdb_id(&state, &id, &series_name, &mut meta).await? else {
        out["tmdb_id"] = json!(null);
        out["cast"] = json!([]);
        out["crew"] = json!([]);
        return Ok(Json(out));
    };
    let client = tmdb(&state)?;
    let series = client.get_series(tmdb_id, language).await?;
    let season_meta = client.get_season(tmdb_id, season as i32, language).await?;
    let found = season_meta
        .episodes
        .iter()
        .find(|e| i64::from(e.episode_number) == episode);
    let credits = client
        .get_episode_credits(tmdb_id, season, episode)
        .await
        .unwrap_or_default();
    out["tmdb_id"] = json!(tmdb_id);
    out["series_title"] = json!(series.name);
    out["season_name"] = json!(season_meta.name);
    if let Some(found) = found {
        out["name"] = json!(found.name);
        out["overview"] = json!(found.overview);
        out["air_date"] = json!(found.air_date);
        out["runtime_minutes"] = json!(found.runtime_minutes);
        out["vote_average"] = json!(found.vote_average);
        out["still_url"] = json!(found.still.as_ref().and_then(|still| still.url.clone()));
        if shared_titles {
            let title = episode_display_title(&series.name, season, episode, &found.name);
            remember_episode_title(pool, &id, &title).await;
        }
    }
    out["cast"] = json!(credits.cast.iter().map(credit_json).collect::<Vec<_>>());
    out["crew"] = json!(credits.crew.iter().map(credit_json).collect::<Vec<_>>());
    Ok(Json(out))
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
    State(state): State<AppState>,
    Query(params): Query<MetadataSearchQuery>,
) -> Result<Json<Vec<SearchCandidate>>, ApiError> {
    let query = params.q.unwrap_or_default();
    let query = query.trim().to_string();
    if query.is_empty() {
        return Err(ApiError::bad_request("query parameter q is required"));
    }
    // The key saved from Settings, not just the environment.
    let provider = tvdb(&state)?;
    let results = provider
        .search(&query)
        .await
        .map_err(|e| ApiError::from(Error::Other(e.to_string())))?;
    Ok(Json(results))
}

/// Settings > General > Metadata: whether TMDB and TVDB are connected, where each key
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
    let source = match (
        saved,
        config_file_tmdb_key(s.config.as_ref()),
        env_tmdb_key(),
    ) {
        (true, ..) => "settings",
        (false, Some(_), _) => "config",
        (false, None, Some(_)) => "env",
        (false, None, None) => "none",
    };
    let tvdb_saved =
        sqlx::query_scalar::<_, String>("SELECT value FROM settings WHERE key = 'tvdb_api_key'")
            .fetch_optional(db_pool(&s)?)
            .await
            .map_err(|error| ApiError::from(db_error(error)))?
            .is_some();
    let tvdb_source = match (tvdb_saved, env_tvdb_key()) {
        (true, _) => "settings",
        (false, Some(_)) => "env",
        (false, None) => "none",
    };
    let subtitle_keys: Vec<String> = sqlx::query_scalar(
        "SELECT key FROM settings
         WHERE key IN ('subtitles_subdl_api_key', 'subtitles_opensubtitles_api_key')
           AND TRIM(value) <> ''",
    )
    .fetch_all(db_pool(&s)?)
    .await
    .map_err(|error| ApiError::from(db_error(error)))?;
    Ok(Json(json!({
        "tmdb_configured": s.tmdb_configured(),
        "source": source,
        "tvdb_configured": s.tvdb_configured(),
        "tvdb_source": tvdb_source,
        "anime_metadata_source": anime_metadata_source(&s).await,
        "subdl_configured": subtitle_keys.iter().any(|k| k == "subtitles_subdl_api_key"),
        "opensubtitles_configured": subtitle_keys.iter().any(|k| k == "subtitles_opensubtitles_api_key"),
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
    /// Subdl key. Omitted leaves it as it is; `""` forgets it.
    #[serde(default)]
    subdl_api_key: Option<String>,
    /// OpenSubtitles.com key. Omitted leaves it as it is; `""` forgets it.
    #[serde(default)]
    opensubtitles_api_key: Option<String>,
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
/// forget a saved key (back to config.toml or the environment). A key the environment sets
/// is read-only: this refuses to replace or drop it. Applies at once.
pub(crate) async fn save_metadata_settings(
    State(s): State<AppState>,
    Json(body): Json<MetadataSettingsReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?.clone();

    if body.tmdb_api_key.is_some() && env_tmdb_key().is_some() {
        return Err(ApiError::conflict(
            "This deployment sets the TMDB key in its environment: change ONERARRT_TMDB_API_KEY \
             instead of saving one here.",
        ));
    }

    if body.tvdb_api_key.is_some() && env_tvdb_key().is_some() {
        return Err(ApiError::conflict(
            "This deployment sets the TVDB key in its environment: change ONERARRT_TVDB_API_KEY \
             instead of saving one here.",
        ));
    }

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

    // Subtitle providers need a key; an empty one forgets it, and the provider then
    // stops being offered.
    for (field, key) in [
        (&body.subdl_api_key, "subtitles_subdl_api_key"),
        (
            &body.opensubtitles_api_key,
            "subtitles_opensubtitles_api_key",
        ),
    ] {
        let Some(value) = field else { continue };
        let value = value.trim();
        if value.is_empty() {
            sqlx::query("DELETE FROM settings WHERE key = ?")
                .bind(key)
                .execute(&pool)
                .await
                .map_err(|error| ApiError::from(db_error(error)))?;
        } else {
            sqlx::query(
                "INSERT INTO settings (key, value, updated_at) VALUES (?, ?, datetime('now'))
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            )
            .bind(key)
            .bind(value)
            .execute(&pool)
            .await
            .map_err(|error| ApiError::from(db_error(error)))?;
        }
    }

    get_metadata_settings(State(s)).await
}

#[cfg(all(test, feature = "media"))]
mod backdrop_size_tests {
    use super::backdrop_at;

    #[test]
    fn only_w300_and_w1280_are_served_besides_the_stored_size() {
        let url = "https://image.tmdb.org/t/p/w780/abc.jpg";
        assert_eq!(
            backdrop_at(url, Some("w1280")),
            "https://image.tmdb.org/t/p/w1280/abc.jpg"
        );
        assert_eq!(
            backdrop_at(url, Some("w300")),
            "https://image.tmdb.org/t/p/w300/abc.jpg"
        );
        assert_eq!(backdrop_at(url, Some("original")), url);
        assert_eq!(backdrop_at(url, None), url);
    }
}
