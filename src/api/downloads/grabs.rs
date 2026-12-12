//! The API side of the grab pipeline ([`crate::download::pipeline`]): sending a
//! release to a download client, importing finished downloads, reacting to the
//! pipeline's events (request status, re-search), and the blocklist of releases
//! not to grab again, which failed grabs fill and searches read.

use super::*;
use crate::api::arr::requests;

pub(crate) async fn scan_imports(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let library = library(&s).ok_or_else(|| {
        ApiError::bad_request(
            "completed downloads folder is not set (Settings, or completed_downloads in config.toml)",
        )
    })?;
    if !library.completed.exists() {
        return Err(ApiError::not_found(format!(
            "completed_downloads path not found: {}",
            library.completed.display()
        )));
    }
    let pool = db_pool(&s)?;
    let reports = crate::download::pipeline::import_completed(pool, &library, None, &[]).await;
    fetch_subtitles(pool, &reports);
    Ok(Json(json!(
        reports
            .iter()
            .map(|r| json!({
                "source": r.source,
                "destination": r.destination,
                "status": format!("{:?}", r.status),
                "reason": r.reason,
            }))
            .collect::<Vec<_>>()
    )))
}

/// Inbound webhook: a download client (qBittorrent, etc.) POSTs here when a
/// download finishes, instead of waiting for [`spawn_pipeline`]'s poll. Scoped to
/// one configured client by `client_id` (the client's `name`) and authenticated
/// with that client's `webhook_token`, so one client's token cannot trigger a
/// scan on another client's behalf (not that it would matter here, since the
/// scan always covers the whole `completed_downloads` folder) and a stranger
/// cannot trigger import scans at all. Runs the exact same
/// [`crate::download::pipeline::import_completed`] path [`scan_imports`] does.
#[cfg(feature = "webhooks_in")]
pub(crate) async fn download_webhook(
    State(s): State<AppState>,
    Path(client_id): Path<String>,
    headers: axum::http::HeaderMap,
    Query(query): Query<std::collections::HashMap<String, String>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let token = headers
        .get("x-webhook-token")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .or_else(|| query.get("token").cloned())
        .unwrap_or_default();
    let pool = db_pool(&s)?;
    verify_webhook_token(pool, &client_id, &token).await?;
    let library = library(&s).ok_or_else(|| {
        ApiError::bad_request(
            "completed downloads folder is not set (Settings, or completed_downloads in config.toml)",
        )
    })?;
    if !library.completed.exists() {
        return Err(ApiError::not_found(format!(
            "completed_downloads path not found: {}",
            library.completed.display()
        )));
    }
    let only = query.get("name").cloned();
    let reports =
        crate::download::pipeline::import_completed(pool, &library, only.as_deref(), &[]).await;
    fetch_subtitles(pool, &reports);
    Ok(Json(json!(
        reports
            .iter()
            .map(|r| json!({
                "source": r.source,
                "destination": r.destination,
                "status": format!("{:?}", r.status),
                "reason": r.reason,
            }))
            .collect::<Vec<_>>()
    )))
}

/// Check a webhook's bearer token against the `webhook_token` stored for the
/// named download client. Rejects a missing token, an unknown client, a client
/// with no token issued yet, and a mismatched token identically, so the
/// response never reveals which of those was the case.
#[cfg(feature = "webhooks_in")]
async fn verify_webhook_token(
    pool: &SqlitePool,
    client_name: &str,
    token: &str,
) -> Result<(), ApiError> {
    if token.is_empty() {
        return Err(ApiError::unauthorized("missing webhook token"));
    }
    let stored: Option<String> =
        sqlx::query("SELECT webhook_token FROM download_clients WHERE name = ?")
            .bind(client_name)
            .fetch_optional(pool)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?
            .and_then(|row| {
                row.try_get::<Option<String>, _>("webhook_token")
                    .ok()
                    .flatten()
            });
    match stored {
        Some(expected) if !expected.is_empty() && expected == token => Ok(()),
        _ => Err(ApiError::unauthorized("invalid webhook token")),
    }
}

pub(crate) async fn list_grabs(
    State(s): State<AppState>,
) -> Result<Json<Vec<serde_json::Value>>, ApiError> {
    Ok(Json(
        crate::download::pipeline::recent(db_pool(&s)?, 100)
            .await
            .map_err(ApiError::from)?,
    ))
}

/// Where finished downloads are and where imports go: the configured roots, else a
/// `library` folder beside the downloads.
pub(crate) fn library(s: &AppState) -> Option<crate::download::pipeline::Library> {
    let completed = s.completed_downloads.lock().unwrap().clone()?;
    let roots = s.roots.lock().unwrap().clone();
    let fallback = completed
        .parent()
        .map(|p| p.join("library"))
        .unwrap_or_else(|| std::path::PathBuf::from("/tmp/onerarrt-library"));
    Some(crate::download::pipeline::Library {
        movies: roots.movies.unwrap_or_else(|| fallback.clone()),
        tv: roots.tv.unwrap_or(fallback),
        completed,
    })
}

/// Send a release to a download client, tracked by the pipeline when there is a
/// database. Returns the info hash when known.
pub(crate) async fn grab_release(
    s: &AppState,
    client: &dyn crate::download::DownloadClient,
    release: crate::download::pipeline::Release<'_>,
) -> Result<Option<String>, ApiError> {
    let url = release.url.to_string();
    let required = required_audio(s, &release).await;
    let hash = match &s.db {
        Some(pool) => {
            crate::download::pipeline::grab(
                pool,
                &s.pipeline,
                client,
                release,
                &required,
                chrono::Utc::now(),
            )
            .await
            .map_err(ApiError::from)?
            .1
        }
        None => {
            Some(client.add(release.url).await.map_err(ApiError::from)?).filter(|h| !h.is_empty())
        }
    };
    tracing::info!(url = %redact_url(&url), hash = ?hash, "grab sent to the download client");
    Ok(hash)
}

/// Audio languages the grabbed item must really carry, from its quality
/// profile. Library items read their own profile; request grabs read the
/// profile the request targets. A bare release search has no requirement.
async fn required_audio(
    s: &AppState,
    release: &crate::download::pipeline::Release<'_>,
) -> Vec<String> {
    let Some(pool) = &s.db else {
        return Vec::new();
    };
    let profile: Option<String> = match release.item_id {
        Some(item_id) => sqlx::query_scalar("SELECT quality_profile FROM media_items WHERE id = ?")
            .bind(item_id)
            .fetch_optional(pool)
            .await
            .ok()
            .flatten(),
        None => match release.request_id {
            Some(request_id) => {
                sqlx::query_scalar("SELECT quality_profile_id FROM requests WHERE id = ?")
                    .bind(request_id)
                    .fetch_optional(pool)
                    .await
                    .ok()
                    .flatten()
            }
            None => return Vec::new(),
        },
    };
    let Some(profile) = profile.filter(|name| !name.is_empty()) else {
        return Vec::new();
    };
    match crate::domain::quality::resolve_profile(pool, &profile).await {
        Ok(profile) => profile.required_audio_for(release.title),
        Err(_) => Vec::new(),
    }
}

/// The URL a release is fetched from: its download link, else its magnet.
pub(crate) fn release_url(release: &Release) -> String {
    if release.download_url.is_empty() {
        release.magnet.clone().unwrap_or_default()
    } else {
        release.download_url.clone()
    }
}

/// Run the pipeline every minute, and react to its events: a request becomes
/// available once imported, and a failed request searches again (three grabs at
/// most). Notifications are wired in `web::serve`.
pub fn spawn_pipeline(s: AppState) {
    let Some(pool) = s.db.clone() else { return };
    let ticker = s.clone();
    let ticker_pool = pool.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
            let client = ticker.download_client.lock().unwrap().clone();
            let Some(client) = client else { continue };
            let library = library(&ticker);
            let now = chrono::Utc::now();
            if let Err(e) = crate::download::pipeline::tick(
                &ticker_pool,
                &ticker.pipeline,
                client.as_ref(),
                library.as_ref(),
                now,
            )
            .await
            {
                tracing::warn!(error = %e, "pipeline tick failed");
            }
        }
    });
    let mut rx = s.pipeline.subscribe();
    tokio::spawn(async move {
        use crate::download::pipeline::Event;
        while let Ok(event) = rx.recv().await {
            match &event {
                Event::Grabbed { .. } => {}
                Event::Imported {
                    request_id, files, ..
                } => {
                    if let Some(id) = request_id {
                        let _ = requests::set_request_status(&s, *id, "available").await;
                    }
                    fetch_subtitles_for(&pool, files);
                }
                Event::Failed { request_id, .. } => {
                    if let Some(id) = request_id {
                        retry_request(&s, &pool, *id).await;
                    }
                }
            }
        }
    });
}

/// Fetch subtitles for freshly imported files, in the languages the server is
/// set to. Spawned so a slow provider never holds up the import or the poll.
fn fetch_subtitles(pool: &SqlitePool, reports: &[crate::importer::ImportReport]) {
    let files: Vec<std::path::PathBuf> = reports
        .iter()
        .filter(|report| report.status == crate::importer::ImportStatus::Imported)
        .filter_map(|report| report.destination.clone())
        .collect();
    fetch_subtitles_for(pool, &files);
}

fn fetch_subtitles_for(pool: &SqlitePool, files: &[std::path::PathBuf]) {
    for destination in files {
        let id = crate::domain::MediaItem::stable_id(&destination.to_string_lossy()).to_string();
        let pool = pool.clone();
        tokio::spawn(async move {
            crate::media::subtitles::auto_fetch(&pool, &id).await;
        });
    }
}

/// Grab the next best release for a request whose grab failed; the failed release
/// is blocklisted, so the search skips it.
async fn retry_request(s: &AppState, pool: &SqlitePool, id: i64) {
    const MAX_GRABS: i64 = 3;
    let grabs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM grabs WHERE request_id = ?")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap_or(MAX_GRABS);
    if grabs >= MAX_GRABS {
        tracing::warn!(request = id, grabs, "request gave up after failed grabs");
        return;
    }
    match requests::request_by_id(pool, id).await {
        Ok(item) => {
            if let Err(e) = fulfill_request(s, &item).await {
                tracing::warn!(request = id, error = %e.message, "request retry found nothing");
            }
        }
        Err(e) => tracing::warn!(request = id, error = %e.message, "request retry: request gone"),
    }
}

/// A grab URL with its credentials masked, for logs: indexers put the API key or
/// passkey in the query string. Delegates to the shared redaction used by the
/// debug endpoints and the log buffer; see `crate::redact`.
pub(crate) fn redact_url(url: &str) -> String {
    crate::redact::redact_url(url)
}

#[cfg(test)]
mod redact_tests {
    #[test]
    fn grab_urls_lose_their_keys() {
        let out = super::redact_url("https://c411.org/api?t=get&id=abc&apikey=SECRET");
        assert!(!out.contains("SECRET"), "{out}");
        assert!(out.contains("id=abc"));
        assert!(!super::redact_url("https://u:pw@x.test/a.torrent").contains("pw"));
        assert!(
            !super::redact_url("magnet:?xt=urn:btih:abc&tr=x&passkey=SECRET").contains("SECRET")
        );
    }
}

// ---- blocklist ----

pub(crate) async fn list_blacklist(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query("SELECT id, title, reason, created_at FROM blacklist ORDER BY id DESC")
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<i64,_>("id"),
                "title": r.get::<String,_>("title"),
                "reason": r.try_get::<String,_>("reason").ok(),
                "created_at": r.get::<String,_>("created_at"),
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

#[derive(Deserialize)]
pub(crate) struct BlacklistReq {
    title: String,
    #[serde(default)]
    reason: Option<String>,
}

pub(crate) async fn add_blacklist(
    State(s): State<AppState>,
    Json(req): Json<BlacklistReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    let title = req.title.trim().to_string();
    if title.is_empty() {
        return Err(ApiError::bad_request("title is required"));
    }
    let pool = db_pool(&s)?;
    sqlx::query("INSERT INTO blacklist (title, reason) VALUES (?, ?) ON CONFLICT(title) DO UPDATE SET reason=excluded.reason")
        .bind(&title)
        .bind(&req.reason)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"ok": true, "title": title})),
    ))
}

pub(crate) async fn delete_blacklist(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let pool = db_pool(&s)?;
    sqlx::query("DELETE FROM blacklist WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(StatusCode::OK)
}

/// Remove releases whose title is blacklisted.
pub(crate) async fn apply_blacklist(state: &AppState, releases: Vec<Release>) -> Vec<Release> {
    let Some(pool) = &state.db else {
        return releases;
    };
    let rows = match sqlx::query("SELECT title FROM blacklist")
        .fetch_all(pool)
        .await
    {
        Ok(rows) => rows,
        Err(_) => return releases,
    };
    let blocked: Vec<String> = rows
        .iter()
        .map(|r| r.get::<String, _>("title").to_lowercase())
        .collect();
    releases
        .into_iter()
        .filter(|release| !blocked.contains(&release.title.to_lowercase()))
        .collect()
}
