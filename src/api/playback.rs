//! Playback endpoints backed by `PlaybackService`.

use super::*;
use crate::media::streaming::{PlaybackMode, Quality, Speed};

#[derive(Debug, Default, Deserialize)]
pub(crate) struct PlaybackOptions {
    mode: Option<String>,
    quality: Option<String>,
    speed: Option<String>,
    /// Per-player cache buster. It also tags every segment URL so a new transcode session
    /// cannot reuse byte ranges cached for the previous one.
    #[serde(rename = "_")]
    nonce: Option<String>,
}

impl PlaybackOptions {
    fn quality(&self) -> Quality {
        self.quality
            .as_deref()
            .map(Quality::parse)
            .unwrap_or_default()
    }

    fn speed(&self) -> Speed {
        self.speed.as_deref().map(Speed::parse).unwrap_or_default()
    }
}

async fn item_path(pool: &SqlitePool, id: &str) -> Result<(String, String), ApiError> {
    let row = sqlx::query("SELECT path, title FROM media_items WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?
        .ok_or_else(|| ApiError::not_found(format!("item not found: {id}")))?;
    Ok((row.get("path"), row.get("title")))
}

async fn resume_state(state: &AppState, id: &str) -> (f64, bool) {
    let Some(db) = &state.db else {
        return (0.0, false);
    };
    let row = sqlx::query("SELECT position_seconds, watched FROM playback_state WHERE item_id = ?")
        .bind(id)
        .fetch_optional(db)
        .await
        .ok()
        .flatten();
    match row {
        Some(row) => (
            row.get::<f64, _>("position_seconds"),
            row.get::<i64, _>("watched") != 0,
        ),
        None => (0.0, false),
    }
}

pub(crate) async fn playback_info(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(options): Query<PlaybackOptions>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let (path, title) = item_path(pool, &id).await?;
    if !std::path::Path::new(&path).is_file() {
        return Err(ApiError::not_found(format!(
            "media file is missing: {path}"
        )));
    }
    let quality = options.quality();
    let speed = options.speed();
    let mode = options.mode.clone();
    let service = s.playback.clone();
    let probe_path = path.clone();
    let plan = tokio::task::spawn_blocking(move || {
        service.plan(&probe_path, mode.as_deref(), quality, speed)
    })
    .await
    .map_err(|e| ApiError::service_unavailable(e.to_string()))?;
    let (resume_seconds, watched) = resume_state(&s, &id).await;
    Ok(Json(json!({
        "id": id,
        "title": title,
        "path": path,
        "mode": plan.mode.as_str(),
        "direct_play": plan.mode == PlaybackMode::Direct,
        "direct_capable": plan.direct_capable(),
        "quality": plan.quality.as_str(),
        "speed": plan.speed.as_str(),
        "container": plan.summary.container,
        "video_codec": plan.summary.video_codec,
        "audio_codec": plan.summary.audio_codec,
        "width": plan.summary.width,
        "height": plan.summary.height,
        "duration_seconds": plan.summary.duration_seconds,
        "encoded_seconds": s.playback.encoded_seconds(&id),
        "resume_seconds": resume_seconds,
        "watched": watched,
        "stream_url": format!("/api/v1/items/{id}/stream"),
        "hls_url": format!(
            "/api/v1/items/{id}/master.m3u8?quality={}&speed={}",
            plan.quality.as_str(),
            plan.speed.as_str()
        ),
        "qualities": ["auto", "source", "1080p", "720p", "480p", "360p"],
        "speeds": ["fast", "balanced", "quality"],
    })))
}

pub(crate) async fn playback_stream(
    State(s): State<AppState>,
    Path(id): Path<String>,
    headers: axum::http::HeaderMap,
) -> Result<Response, ApiError> {
    let pool = db_pool(&s)?;
    let (path, _) = item_path(pool, &id).await?;
    let range = headers
        .get(axum::http::header::RANGE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    Ok(crate::media::streaming::serve_file(std::path::Path::new(&path), range.as_deref()).await)
}

#[derive(Debug, Deserialize)]
pub(crate) struct TranscodeStatusQuery {
    position: Option<f64>,
}

pub(crate) async fn playback_status(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<TranscodeStatusQuery>,
) -> Json<serde_json::Value> {
    if let Some(position) = query.position.filter(|position| position.is_finite()) {
        s.playback.note_position(&id, position);
    }
    Json(json!({"encoded_seconds": s.playback.encoded_seconds(&id)}))
}

pub(crate) async fn playback_master(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(options): Query<PlaybackOptions>,
) -> Result<Response, ApiError> {
    let pool = db_pool(&s)?;
    let (path, _) = item_path(pool, &id).await?;
    if !std::path::Path::new(&path).is_file() {
        return Err(ApiError::not_found(format!(
            "media file is missing: {path}"
        )));
    }
    s.playback
        .hls_playlist(&id, &path, options.quality(), options.speed())
        .await
        .map_err(|e| {
            tracing::warn!(item = %id, error = %e, "HLS playlist failed");
            ApiError::service_unavailable(e.to_string())
        })?;
    let body = s
        .playback
        .ready_playlist(&id, options.nonce.as_deref())
        .ok_or_else(|| {
            ApiError::service_unavailable(format!("transcode for '{id}' has no complete segment"))
        })?;
    Ok((
        [
            (
                axum::http::header::CONTENT_TYPE,
                "application/vnd.apple.mpegurl",
            ),
            (axum::http::header::CACHE_CONTROL, "no-store"),
        ],
        body,
    )
        .into_response())
}

pub(crate) async fn stop_transcode(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Json<serde_json::Value> {
    s.playback.stop(&id);
    Json(json!({"ok": true, "id": id}))
}

pub(crate) async fn playback_segment(
    State(s): State<AppState>,
    Path((id, segment)): Path<(String, String)>,
    headers: axum::http::HeaderMap,
) -> Result<Response, ApiError> {
    let path = s
        .playback
        .segment_path(&id, &segment)
        .ok_or_else(|| ApiError::not_found(format!("segment not found: {segment}")))?;
    s.playback.note_segment(&id, &segment);
    let range = headers
        .get(axum::http::header::RANGE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let mut response = crate::media::streaming::serve_file(&path, range.as_deref()).await;
    s.playback.remove_after_read(&id, &segment);
    // The session's files change whenever ffmpeg restarts for a new quality. A cached segment
    // from the previous session belongs to a different init segment and cannot parse.
    response.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    Ok(response)
}
