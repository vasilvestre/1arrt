//! Playback endpoints backed by `PlaybackService`.

use super::*;
use crate::media::streaming::{
    ClientProfile, HLS_SEGMENT_SECONDS, PlaybackMode, Quality, SessionOptions, Speed,
    TrackSelection,
};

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

    fn start(&self) -> f64 {
        self.start
            .filter(|value| value.is_finite() && *value > 0.0)
            .unwrap_or(0.0)
    }
}

/// Start a session two segments before the target so the client can seek past the
/// margin and still land on a complete segment. Clamped to the start of the file.
pub(crate) fn session_start(target: f64) -> f64 {
    (target - 2.0 * f64::from(HLS_SEGMENT_SECONDS)).max(0.0)
}

async fn item_path(pool: &SqlitePool, id: &str) -> Result<(String, String), ApiError> {
    let row = sqlx::query("SELECT path, title FROM media_items WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?
        .ok_or_else(|| ApiError::not_found(format!("item not found: {id}")))?;
    let path: String = row.get("path");
    let title: String = row.get("title");
    let Ok(copies) = crate::media::copies::list(pool, id).await else {
        return Ok((path, title));
    };
    if copies.is_empty() {
        return Ok((path, title));
    }
    let mut files = vec![std::path::PathBuf::from(&path)];
    files.extend(copies.into_iter().map(|copy| copy.path));
    let preferred = preferred_audio_language(pool).await;
    let chosen = crate::media::copies::choose(&files, &preferred)
        .and_then(|index| files.get(index))
        .map(|path| path.to_string_lossy().to_string())
        .unwrap_or(path);
    Ok((chosen, title))
}

/// The playback language the built-in player starts with. The UI saves its
/// settings under the `default` user, so that row is the source of truth.
async fn preferred_audio_language(pool: &SqlitePool) -> String {
    sqlx::query_scalar::<_, String>(
        "SELECT audio_language FROM user_player_settings
         WHERE user_id = 'default' AND audio_language <> ''",
    )
    .fetch_optional(pool)
    .await
    .ok()
    .flatten()
    .unwrap_or_default()
}

async fn resume_state(
    state: &AppState,
    id: &str,
    guest: Option<&crate::guest::GuestContext>,
) -> (f64, bool) {
    let Some(db) = &state.db else {
        return (0.0, false);
    };
    if let Some(guest) = guest {
        return crate::guest::progress(db, &guest.session_id, id).await;
    }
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
    guest: Option<Extension<crate::guest::GuestContext>>,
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
    let (resume_seconds, watched) =
        resume_state(&s, &id, guest.as_ref().map(|Extension(guest)| guest)).await;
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
        "stream_url": s.url(&format!("/api/v1/items/{id}/stream")),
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

/// `GET /api/v1/items/{id}/preview`: a short silent clip of the item, for the tile the
/// pointer rests on. Cut once on first request (early, so it spoils nothing) and kept beside
/// the transcode dirs, then served with byte ranges like the file itself.
pub(crate) async fn item_preview(
    State(s): State<AppState>,
    Path(id): Path<String>,
    headers: axum::http::HeaderMap,
) -> Result<Response, ApiError> {
    // ponytail: one cut at a time server-wide, so a pointer sweeping across tiles queues
    // clips instead of starting an ffmpeg per tile; raise it if previews feel slow to come.
    static ONE_CUT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
    let pool = db_pool(&s)?;
    // The id must name an item, which also keeps it a plain file name below.
    let (path, _) = item_path(pool, &id).await?;
    let out = crate::media::streaming::transcode_base()
        .join(crate::media::streaming::PREVIEW_DIR)
        .join(format!("{id}.mp4"));
    if !out.exists() {
        let _turn = ONE_CUT
            .acquire()
            .await
            .map_err(|e| ApiError::service_unavailable(e.to_string()))?;
        if !out.exists() {
            let clip = out.clone();
            tokio::task::spawn_blocking(move || {
                if let Some(dir) = clip.parent() {
                    std::fs::create_dir_all(dir)
                        .map_err(|e| crate::domain::Error::Other(e.to_string()))?;
                }
                let start = crate::media::streaming::preview_start(
                    crate::media::ffprobe::duration_seconds(&path),
                );
                crate::media::streaming::cut_preview(&path, &clip, start)
            })
            .await
            .map_err(|e| ApiError::service_unavailable(e.to_string()))?
            .map_err(|e| ApiError::service_unavailable(e.to_string()))?;
        }
    }
    let range = headers
        .get(axum::http::header::RANGE)
        .and_then(|v| v.to_str().ok());
    Ok(crate::media::streaming::range::serve_file(&out, range).await)
}

#[derive(Debug, Deserialize)]
pub(crate) struct TranscodeStatusQuery {
    position: Option<f64>,
}

/// Guess a sidecar language from a name like `Movie.fr.srt`. Scan leaves the
/// language empty, so the extension tag is the only signal.
fn sidecar_language(path: &str) -> Option<String> {
    let stem = std::path::Path::new(path).file_stem()?.to_string_lossy();
    let tag = stem.rsplit('.').next()?;
    (tag.len() >= 2 && tag.len() <= 3 && tag.chars().all(|c| c.is_ascii_alphabetic()))
        .then(|| tag.to_ascii_lowercase())
}

/// Audio and subtitle streams the player can choose for one item.
pub(crate) async fn item_tracks(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let (path, _) = item_path(pool, &id).await?;
    let probe_path = path.clone();
    let (audio, embedded) =
        tokio::task::spawn_blocking(move || crate::media::ffprobe::tracks(&probe_path))
            .await
            .map_err(|e| ApiError::service_unavailable(e.to_string()))?
            .map_err(|e| ApiError::bad_request(format!("cannot probe streams: {e}")))?;
    let rows =
        sqlx::query("SELECT id, path, language FROM subtitles WHERE path LIKE ? ORDER BY id")
            .bind(format!(
                "{}%",
                std::path::Path::new(&path)
                    .parent()
                    .map(|parent| parent.to_string_lossy().to_string())
                    .unwrap_or_default()
            ))
            .fetch_all(pool)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let sidecars: Vec<serde_json::Value> = rows
        .iter()
        .map(|row| {
            let subtitle_id: i64 = row.get("id");
            let path: String = row.get("path");
            json!({
                "index": serde_json::Value::Null,
                "id": subtitle_id,
                "codec": "webvtt",
                "language": row
                    .try_get::<String, _>("language")
                    .ok()
                    .filter(|language| !language.is_empty())
                    .or_else(|| sidecar_language(&path)),
                "title": std::path::Path::new(&path)
                    .file_name()
                    .map(|name| name.to_string_lossy().to_string()),
                "default": false,
                "image": false,
                "source": "sidecar",
                "url": s.url(&format!("/api/v1/items/{id}/subtitles.vtt?sidecar={subtitle_id}")),
            })
        })
        .collect();
    let embedded: Vec<serde_json::Value> = embedded
        .iter()
        .map(|track| {
            json!({
                "index": track.index,
                "id": serde_json::Value::Null,
                "codec": track.codec,
                "language": track.language,
                "title": track.title,
                "default": track.default,
                "image": track.image,
                "source": "embedded",
                "url": if track.image {
                    serde_json::Value::Null
                } else {
                    json!(s.url(&format!(
                        "/api/v1/items/{id}/subtitles.vtt?embedded={}",
                        track.index
                    )))
                },
            })
        })
        .collect();
    Ok(Json(json!({
        "audio": audio,
        "subtitles": sidecars.into_iter().chain(embedded).collect::<Vec<_>>(),
    })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct SubtitleQuery {
    embedded: Option<u32>,
    sidecar: Option<i64>,
}

/// Convert one embedded text stream or sidecar file to WebVTT. Conversions are cached
/// next to the transcoder work dirs so a subtitle switch does not wait on ffmpeg twice.
pub(crate) async fn item_subtitles(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<SubtitleQuery>,
) -> Result<Response, ApiError> {
    let pool = db_pool(&s)?;
    let (media_path, _) = item_path(pool, &id).await?;
    let (input, map, key) = if let Some(index) = query.embedded {
        (media_path, Some(index), format!("{id}-e{index}"))
    } else if let Some(sidecar) = query.sidecar {
        let row = sqlx::query("SELECT path FROM subtitles WHERE id = ?")
            .bind(sidecar)
            .fetch_optional(pool)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?
            .ok_or_else(|| ApiError::not_found(format!("subtitle not found: {sidecar}")))?;
        (
            row.get::<String, _>("path"),
            None,
            format!("{id}-s{sidecar}"),
        )
    } else {
        return Err(ApiError::bad_request(
            "pass embedded=<stream index> or sidecar=<subtitle id>",
        ));
    };
    if !std::path::Path::new(&input).is_file() {
        return Err(ApiError::not_found(format!(
            "subtitle source is missing: {input}"
        )));
    }
    let cache = std::path::Path::new(crate::media::streaming::DEFAULT_TRANSCODE_BASE)
        .join("subtitles")
        .join(format!("{key}.vtt"));
    let body = tokio::task::spawn_blocking(move || -> Result<String, Error> {
        let stale = std::fs::metadata(&cache)
            .ok()
            .zip(std::fs::metadata(&input).ok())
            .is_none_or(|(cache_meta, input_meta)| {
                match (cache_meta.modified(), input_meta.modified()) {
                    (Ok(cache_time), Ok(input_time)) => cache_time < input_time,
                    _ => true,
                }
            });
        if stale {
            if let Some(parent) = cache.parent() {
                std::fs::create_dir_all(parent).map_err(|e| Error::Other(e.to_string()))?;
            }
            let mut command = std::process::Command::new(crate::ffmpeg::program());
            command.args(["-hide_banner", "-loglevel", "error", "-y", "-i", &input]);
            if let Some(index) = map {
                command.args(["-map", &format!("0:{index}")]);
            }
            let output = command
                .args(["-f", "webvtt"])
                .arg(&cache)
                .output()
                .map_err(|e| Error::Other(format!("subtitle conversion failed: {e}")))?;
            if !output.status.success() {
                return Err(Error::Other(format!(
                    "subtitle conversion failed: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                )));
            }
        }
        std::fs::read_to_string(&cache).map_err(|e| Error::Other(e.to_string()))
    })
    .await
    .map_err(|e| ApiError::service_unavailable(e.to_string()))?
    .map_err(|e| ApiError::bad_request(e.to_string()))?;
    Ok((
        [
            (axum::http::header::CONTENT_TYPE, "text/vtt; charset=utf-8"),
            (axum::http::header::CACHE_CONTROL, "no-cache"),
        ],
        body,
    )
        .into_response())
}

pub(crate) async fn play_queue(
    State(s): State<AppState>,
    Path(id): Path<String>,
    guest: Option<Extension<crate::guest::GuestContext>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let current = sqlx::query(
        "SELECT e.series_id
         FROM episodes e
         JOIN media_items m ON m.path = e.path
         WHERE m.id = ?",
    )
    .bind(&id)
    .fetch_optional(pool)
    .await
    .map_err(|error| ApiError::from(Error::Db(error.to_string())))?;
    let Some(current) = current else {
        return Ok(Json(
            json!({"current": null, "next": null, "previous": null, "queue": []}),
        ));
    };
    let series_id: String = current.get("series_id");
    let rows = sqlx::query(
        "SELECT e.id, e.season, e.episode, e.title, e.path,
                m.id AS item_id,
                COALESCE(p.position_seconds, 0.0) AS resume_seconds,
                COALESCE(p.watched, 0) AS watched
         FROM episodes e
         JOIN media_items m ON m.path = e.path
         LEFT JOIN playback_state p ON p.item_id = m.id
         WHERE e.series_id = ?
         ORDER BY e.season, e.episode",
    )
    .bind(&series_id)
    .fetch_all(pool)
    .await
    .map_err(|error| ApiError::from(Error::Db(error.to_string())))?;
    let mut episodes: Vec<serde_json::Value> = rows
        .iter()
        .map(|row| {
            json!({
                "id": row.get::<String, _>("item_id"),
                "episode_id": row.get::<String, _>("id"),
                "title": row.get::<String, _>("title"),
                "season": row.get::<i64, _>("season"),
                "episode": row.get::<i64, _>("episode"),
                "resume_seconds": row.get::<f64, _>("resume_seconds"),
                "watched": row.get::<i64, _>("watched") != 0,
            })
        })
        .collect();
    if let Some(Extension(guest)) = guest.as_ref() {
        for episode in &mut episodes {
            if let Some(item_id) = episode.get("id").and_then(|id| id.as_str()) {
                let (position, watched) =
                    crate::guest::progress(pool, &guest.session_id, item_id).await;
                episode["resume_seconds"] = json!(position);
                episode["watched"] = json!(watched);
            }
        }
    }
    let index = episodes
        .iter()
        .position(|episode| episode["id"].as_str() == Some(id.as_str()));
    let current = index.map(|index| episodes[index].clone());
    let next = index.and_then(|index| episodes.get(index + 1).cloned());
    let previous = index
        .and_then(|index| index.checked_sub(1))
        .and_then(|index| episodes.get(index).cloned());
    Ok(Json(json!({
        "current": current,
        "next": next,
        "previous": previous,
        "queue": episodes,
    })))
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
    // Render the session this request started or joined: the same item can run
    // in several qualities at once.
    let session_id = s
        .playback
        .hls_playlist(
            &id,
            &path,
            options.quality(),
            options.speed(),
            options.start(),
        )
        .await
        .map_err(|e| {
            tracing::warn!(item = %id, error = %e, "HLS playlist failed");
            ApiError::service_unavailable(e.to_string())
        })?;
    let body = s
        .playback
        .session_ready_playlist(&session_id, options.nonce.as_deref())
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
    /// When no explicit start is given, start at the item's saved resume position.
    resume: Option<bool>,
    /// Absolute ffmpeg audio stream index. Selecting one forces a transcode.
    audio_track: Option<u32>,
    /// Image subtitle stream to burn in. Text subtitles go through WebVTT instead.
    subtitle_track: Option<u32>,
    /// What the browser can decode. Omitted means the baseline H.264/AAC profile.
    client: Option<ClientProfile>,
}

pub(crate) async fn create_playback_session(
    State(s): State<AppState>,
    Path(id): Path<String>,
    guest: Option<Extension<crate::guest::GuestContext>>,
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
    let tracks = TrackSelection {
        audio: request.audio_track,
        subtitle: request.subtitle_track,
    };
    // The browser cannot pick a non-default audio stream from a direct file, and image
    // subtitles need the encoder. Both force a transcode.
    let mode = if tracks.audio.is_some() || tracks.subtitle.is_some() {
        Some("transcode".to_string())
    } else {
        request.mode.clone()
    };
    let client = request.client.unwrap_or_default();
    let service = s.playback.clone();
    let probe_path = path.clone();
    let plan = tokio::task::spawn_blocking(move || {
        service.plan_with_client(&probe_path, mode.as_deref(), quality, speed, &client)
    })
    .await
    .map_err(|e| ApiError::service_unavailable(e.to_string()))?;
    let (resume_seconds, watched) =
        resume_state(&s, &id, guest.as_ref().map(|Extension(guest)| guest)).await;
    let duration = plan.summary.duration_seconds;
    let direct = plan.mode == PlaybackMode::Direct;
    let mut strategy = plan.strategy;
    if tracks.subtitle.is_some() {
        // Burning subtitles in requires decoded frames.
        strategy.copy_video = false;
    }
    let requested = request
        .start_seconds
        .unwrap_or_else(|| {
            if request.resume == Some(true) {
                resume_seconds
            } else {
                0.0
            }
        })
        .max(0.0);
    let start = if direct {
        0.0
    } else {
        session_start(requested)
    };
    let session_id = if direct {
        None
    } else {
        Some(
            s.playback
                .create_session_with_tracks(
                    &id,
                    &path,
                    SessionOptions {
                        quality,
                        speed,
                        start,
                        tracks,
                        strategy,
                    },
                )
                .map_err(|e| ApiError::service_unavailable(e.to_string()))?,
        )
    };
    let playlist_url = session_id
        .as_ref()
        .map(|session| s.url(&format!("/api/v1/playback/{session}/master.m3u8")))
        .unwrap_or_else(|| s.url(&format!("/api/v1/items/{id}/stream")));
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
        "stream_url": s.url(&format!("/api/v1/items/{id}/stream")),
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
        "audio_track": tracks.audio,
        "subtitle_track": tracks.subtitle,
        "copy_video": strategy.copy_video,
        "copy_audio": strategy.copy_audio,
        "tone_map": strategy.tone_map,
    })))
}

pub(crate) async fn session_master(
    State(s): State<AppState>,
    Path(session_id): Path<String>,
    Query(options): Query<PlaybackOptions>,
) -> Result<Response, ApiError> {
    s.playback.session_touch(&session_id);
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

/// Probe summary plus the embedded subtitle streams, used by the media info panel.
pub(crate) async fn media_info(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let (path, _title) = item_path(pool, &id).await?;
    let summary = s.playback.probe(&path);
    let probe_path = path.clone();
    let (_, embedded) =
        tokio::task::spawn_blocking(move || crate::media::ffprobe::tracks(&probe_path))
            .await
            .map_err(|e| ApiError::service_unavailable(e.to_string()))?
            .map_err(|e| ApiError::bad_request(format!("cannot probe streams: {e}")))?;
    Ok(Json(json!({
        "id": id,
        "path": path,
        "container": summary.container,
        "video_codec": summary.video_codec,
        "audio_codec": summary.audio_codec,
        "duration_seconds": summary.duration_seconds,
        "width": summary.width,
        "height": summary.height,
        "embedded_subtitles": embedded
            .iter()
            .map(|stream| json!({
                "index": stream.index,
                "codec": stream.codec,
                "language": stream.language,
                "title": stream.title,
            }))
            .collect::<Vec<_>>(),
    })))
}

#[cfg(test)]
mod seek_math {
    use super::session_start;

    #[test]
    fn starts_two_segments_before_the_target() {
        assert_eq!(session_start(30.0), 22.0);
        assert_eq!(session_start(12.5), 4.5);
    }

    #[test]
    fn clamps_at_the_start_of_the_file() {
        assert_eq!(session_start(0.0), 0.0);
        assert_eq!(session_start(3.0), 0.0);
    }
}
