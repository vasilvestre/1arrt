//! Playback endpoints backed by `PlaybackService`.

use super::*;
use crate::media::streaming::{HLS_SEGMENT_SECONDS, PlaybackMode, Quality, Speed};

#[derive(Debug, Default, Deserialize)]
pub(crate) struct PlaybackOptions {
    mode: Option<String>,
    quality: Option<String>,
    speed: Option<String>,
    /// Per-player cache buster. It also tags every segment URL so a new transcode session
    /// cannot reuse byte ranges cached for the previous one.
    #[serde(rename = "_")]
    nonce: Option<String>,
    /// Start the transcode at this source position. The new playlist starts at zero and the
    /// API reports `base_seconds` so the UI can show absolute time.
    start: Option<f64>,
    /// Select an audio stream index (as listed in MediaStreams).
    audio: Option<u32>,
    /// `burn` (or `1`) burns an external subtitle sidecar into the video.
    subtitle: Option<String>,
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

    fn audio_index(&self) -> Option<u32> {
        self.audio
    }

    fn wants_burn(&self) -> bool {
        self.subtitle
            .as_deref()
            .map(|value| matches!(value.trim(), "burn" | "1" | "true"))
            .unwrap_or(false)
    }

    fn start(&self) -> f64 {
        self.start
            .filter(|value| value.is_finite() && *value > 0.0)
            .unwrap_or(0.0)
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
    let base_seconds = if plan.mode == PlaybackMode::Direct {
        0.0
    } else {
        options.start()
    };
    let hls_url = format!(
        "/api/v1/items/{id}/master.m3u8?quality={}&speed={}&start={base_seconds}",
        plan.quality.as_str(),
        plan.speed.as_str()
    );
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
        "encoded_seconds": s.playback.encoded_seconds_at(&id, base_seconds),
        "base_seconds": base_seconds,
        "resume_seconds": resume_seconds,
        "watched": watched,
        "stream_url": format!("/api/v1/items/{id}/stream"),
        "hls_url": hls_url,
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
        .hls_playlist(
            &id,
            &path,
            options.quality(),
            options.speed(),
            options.start(),
            options.audio_index(),
            burn_sidecar(&path, options.wants_burn()),
        )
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

#[derive(Debug, Deserialize)]
pub(crate) struct SessionRequest {
    quality: Option<String>,
    speed: Option<String>,
    start_seconds: Option<f64>,
    mode: Option<String>,
}

pub(crate) async fn create_playback_session(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<SessionRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let (path, title) = item_path(pool, &id).await?;
    if !std::path::Path::new(&path).is_file() {
        return Err(ApiError::not_found(format!(
            "media file is missing: {path}"
        )));
    }
    let quality = request
        .quality
        .as_deref()
        .map(Quality::parse)
        .unwrap_or_default();
    let speed = request
        .speed
        .as_deref()
        .map(Speed::parse)
        .unwrap_or_default();
    let mode = request.mode.clone();
    let service = s.playback.clone();
    let probe_path = path.clone();
    let plan = tokio::task::spawn_blocking(move || {
        service.plan(&probe_path, mode.as_deref(), quality, speed)
    })
    .await
    .map_err(|e| ApiError::service_unavailable(e.to_string()))?;
    let (resume_seconds, watched) = resume_state(&s, &id).await;
    let duration = plan.summary.duration_seconds;
    let direct = plan.mode == PlaybackMode::Direct;
    let requested = request.start_seconds.unwrap_or(0.0).max(0.0);
    let start = if direct {
        0.0
    } else {
        (requested - 2.0 * f64::from(HLS_SEGMENT_SECONDS)).max(0.0)
    };
    let session_id = if direct {
        None
    } else {
        Some(
            s.playback
                .create_session(&id, &path, quality, speed, start)
                .map_err(|e| ApiError::service_unavailable(e.to_string()))?,
        )
    };
    let playlist_url = session_id
        .as_ref()
        .map(|session| format!("/api/v1/playback/{session}/master.m3u8"))
        .unwrap_or_else(|| format!("/api/v1/items/{id}/stream"));
    let base = session_id
        .as_ref()
        .and_then(|session| s.playback.session_start(session))
        .unwrap_or(0.0);
    let encoded = session_id
        .as_ref()
        .map(|session| s.playback.session_encoded_seconds(session))
        .unwrap_or(0.0);
    Ok(Json(json!({
        "id": id,
        "title": title,
        "session_id": session_id,
        "playlist_url": playlist_url,
        "hls_url": playlist_url,
        "stream_url": format!("/api/v1/items/{id}/stream"),
        "start_seconds": base,
        "encoded_seconds": encoded,
        "duration_seconds": duration,
        "mode": plan.mode.as_str(),
        "direct_play": direct,
        "direct_capable": plan.direct_capable(),
        "quality": plan.quality.as_str(),
        "speed": plan.speed.as_str(),
        "container": plan.summary.container,
        "video_codec": plan.summary.video_codec,
        "audio_codec": plan.summary.audio_codec,
        "resume_seconds": resume_seconds,
        "watched": watched,
    })))
}

pub(crate) async fn session_master(
    State(s): State<AppState>,
    Path(session_id): Path<String>,
    Query(options): Query<PlaybackOptions>,
) -> Result<Response, ApiError> {
    s.playback.wait_playlist(&session_id).await.map_err(|e| {
        tracing::warn!(session = %session_id, error = %e, "HLS session playlist failed");
        ApiError::service_unavailable(e.to_string())
    })?;
    let body = s
        .playback
        .session_ready_playlist(&session_id, options.nonce.as_deref())
        .ok_or_else(|| ApiError::not_found(format!("session not found: {session_id}")))?;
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

pub(crate) async fn session_segment(
    State(s): State<AppState>,
    Path((session_id, segment)): Path<(String, String)>,
    headers: axum::http::HeaderMap,
) -> Result<Response, ApiError> {
    let path = s
        .playback
        .session_segment_path(&session_id, &segment)
        .ok_or_else(|| ApiError::not_found(format!("session not found: {session_id}")))?;
    s.playback.note_session_segment(&session_id);
    let range = headers
        .get(axum::http::header::RANGE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let mut response = crate::media::streaming::serve_file(&path, range.as_deref()).await;
    s.playback.remove_session_after_read(&session_id, &segment);
    response.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    Ok(response)
}

#[derive(Debug, Deserialize)]
pub(crate) struct SessionPosition {
    position_seconds: f64,
}

pub(crate) async fn session_position(
    State(s): State<AppState>,
    Path(session_id): Path<String>,
    Json(body): Json<SessionPosition>,
) -> Json<serde_json::Value> {
    if body.position_seconds.is_finite() {
        s.playback
            .note_session_position(&session_id, body.position_seconds);
    }
    Json(json!({"ok": true, "session_id": session_id}))
}

pub(crate) async fn session_status(
    State(s): State<AppState>,
    Path(session_id): Path<String>,
    Query(query): Query<TranscodeStatusQuery>,
) -> Json<serde_json::Value> {
    if let Some(position) = query.position.filter(|position| position.is_finite()) {
        s.playback.note_session_position(&session_id, position);
    }
    Json(json!({
        "session_id": session_id,
        "start_seconds": s.playback.session_start(&session_id).unwrap_or(0.0),
        "encoded_seconds": s.playback.session_encoded_seconds(&session_id),
    }))
}

pub(crate) async fn session_stop(
    State(s): State<AppState>,
    Path(session_id): Path<String>,
) -> Json<serde_json::Value> {
    s.playback.session_stop(&session_id);
    Json(json!({"ok": true, "session_id": session_id}))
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

pub(crate) async fn media_info(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let (path, _title) = item_path(pool, &id).await?;
    let summary = s.playback.probe(&path);
    let embedded = crate::media::ffprobe::subtitle_streams(&path);
    Ok(Json(json!({
        "id": id,
        "path": path,
        "container": summary.container,
        "video_codec": summary.video_codec,
        "audio_codec": summary.audio_codec,
        "duration_seconds": summary.duration_seconds,
        "width": summary.width,
        "height": summary.height,
        "embedded_subtitles": embedded.iter().map(|s| json!({
            "index": s.index,
            "codec": s.codec,
            "language": s.language,
            "title": s.title,
        })).collect::<Vec<_>>(),
    })))
}

/// Find an external `.srt` sidecar next to the media file when burn-in is requested.
fn burn_sidecar(path: &str, wanted: bool) -> Option<String> {
    if !wanted {
        return None;
    }
    let media = std::path::Path::new(path);
    let parent = media.parent()?;
    let stem = media.file_stem()?.to_string_lossy().to_string();
    for entry in std::fs::read_dir(parent).ok()? {
        let entry = entry.ok()?;
        let candidate = entry.path();
        let name = candidate.file_name()?.to_string_lossy().to_string();
        if name.starts_with(&stem) && name.to_ascii_lowercase().ends_with(".srt") {
            return Some(candidate.to_string_lossy().to_string());
        }
    }
    None
}
