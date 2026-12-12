use super::*;
use crate::media::subtitles::{media_facts, provider_query, write_sidecar};

#[derive(Deserialize)]
pub(crate) struct SubtitleSearchQuery {
    q: Option<String>,
    #[serde(default)]
    lang: Option<String>,
}

pub(crate) async fn subtitle_search(
    State(s): State<AppState>,
    Query(params): Query<SubtitleSearchQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let _ = s;
    let query = params.q.unwrap_or_default();
    let query = query.trim();
    if query.is_empty() {
        return Err(ApiError::bad_request("query parameter q is required"));
    }
    if !crate::media::subtitles::any_available(db_pool(&s).ok()).await {
        return Err(ApiError::service_unavailable(
            "No subtitle provider is available",
        ));
    }
    let lang = params.lang.unwrap_or_else(|| "en".to_string());
    let hits = crate::media::subtitles::search_all(
        &crate::media::subtitles::SubtitleQuery {
            file_name: query,
            title: query,
            language: &lang,
            tmdb_id: None,
            season: None,
            episode: None,
        },
        db_pool(&s).ok(),
    )
    .await;
    Ok(Json(json!(hits)))
}

#[derive(Deserialize)]
pub(crate) struct SubtitleDownloadReq {
    item_id: String,
    provider: String,
    id: String,
    #[serde(default)]
    language: Option<String>,
}

pub(crate) async fn subtitle_download(
    State(s): State<AppState>,
    Json(req): Json<SubtitleDownloadReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let row = sqlx::query("SELECT path FROM media_items WHERE id = ?")
        .bind(&req.item_id)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?
        .ok_or_else(|| ApiError::not_found(format!("item not found: {}", req.item_id)))?;
    let path: String = row.get("path");
    let media = std::path::Path::new(&path);
    let stem = media
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "subtitle".to_string());
    // Providers report language tags in their own case ("FR"); a sidecar name
    // must match the rest of the library ("fr").
    let lang = req
        .language
        .as_deref()
        .unwrap_or("en")
        .trim()
        .to_ascii_lowercase();
    let sidecar = media.with_file_name(format!("{stem}.{lang}.srt"));
    let bytes = crate::media::subtitles::download(&req.provider, &req.id, db_pool(&s).ok())
        .await
        .map_err(ApiError::from)?;
    std::fs::write(&sidecar, &bytes).map_err(|e| ApiError::bad_request(e.to_string()))?;
    let sidecar_str = sidecar.to_string_lossy().to_string();
    sqlx::query("INSERT OR REPLACE INTO subtitles (path, language, format) VALUES (?, ?, 'srt')")
        .bind(&sidecar_str)
        .bind(&lang)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(Json(json!({"ok": true, "path": sidecar_str})))
}

#[derive(Deserialize)]
pub(crate) struct SubtitleUpgradeReq {
    item_id: String,
    #[serde(default)]
    languages: Vec<String>,
}

async fn upgrade_one(
    pool: &SqlitePool,
    item_id: &str,
    languages: Option<&[String]>,
) -> Result<u32, ApiError> {
    let row = sqlx::query("SELECT title, path FROM media_items WHERE id = ?")
        .bind(item_id)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?
        .ok_or_else(|| ApiError::not_found(format!("item not found: {item_id}")))?;
    let title: String = row.get("title");
    let path: String = row.get("path");
    let media = std::path::Path::new(&path);
    let parent = media
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let stem = media
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "subtitle".to_string());
    let mut languages: Vec<String> = match languages {
        Some(list) if !list.is_empty() => list.to_vec(),
        _ => {
            let rows = sqlx::query(
                "SELECT DISTINCT COALESCE(language, 'en') AS language FROM subtitles WHERE path LIKE ?",
            )
            .bind(format!("{parent}%"))
            .fetch_all(pool)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
            let list: Vec<String> = rows.iter().map(|r| r.get("language")).collect();
            if list.is_empty() {
                vec!["en".to_string()]
            } else {
                list
            }
        }
    };
    let mut upgraded = 0;
    let facts = media_facts(pool, item_id).await?;
    let media_ref = crate::media::subtitle_match::MediaRef {
        name: &path,
        duration: facts.duration,
        fps: facts.fps,
    };
    for lang in languages.drain(..) {
        let hits =
            crate::media::subtitles::search_all(&provider_query(&facts, &title, &lang), Some(pool))
                .await;
        let best = hits
            .iter()
            .map(|hit| {
                (
                    crate::media::subtitle_match::score(
                        media_ref,
                        crate::media::subtitle_match::HitRef {
                            release: hit.release.as_deref(),
                            fps: hit.fps,
                            downloads: hit.downloads,
                        },
                    )
                    .score,
                    hit,
                )
            })
            .max_by_key(|(score, _)| *score);
        let Some((_, hit)) = best else {
            continue;
        };
        let bytes = crate::media::subtitles::download(&hit.provider, &hit.id, Some(pool))
            .await
            .map_err(ApiError::from)?;
        let sidecar = media.with_file_name(format!("{stem}.{lang}.srt"));
        std::fs::write(&sidecar, &bytes).map_err(|e| ApiError::bad_request(e.to_string()))?;
        sqlx::query(
            "INSERT OR REPLACE INTO subtitles (path, language, format) VALUES (?, ?, 'srt')",
        )
        .bind(sidecar.to_string_lossy().to_string())
        .bind(&lang)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
        upgraded += 1;
    }
    Ok(upgraded)
}

pub(crate) async fn subtitle_upgrade(
    State(s): State<AppState>,
    Json(req): Json<SubtitleUpgradeReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    if !crate::media::subtitles::any_available(db_pool(&s).ok()).await {
        return Err(ApiError::service_unavailable(
            "No subtitle provider is available",
        ));
    }
    let pool = db_pool(&s)?;
    let upgraded = upgrade_one(pool, &req.item_id, Some(&req.languages)).await?;
    Ok(Json(json!({"ok": true, "upgraded": upgraded})))
}

#[derive(Deserialize)]
pub(crate) struct SubtitleUpgradeAllReq {
    #[serde(default)]
    languages: Vec<String>,
}

pub(crate) async fn subtitle_upgrade_all(
    State(s): State<AppState>,
    Json(req): Json<SubtitleUpgradeAllReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    if !crate::media::subtitles::any_available(db_pool(&s).ok()).await {
        return Err(ApiError::service_unavailable(
            "No subtitle provider is available",
        ));
    }
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT id FROM media_items WHERE path NOT LIKE 'pending:%' ORDER BY updated_at DESC LIMIT 50",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let mut processed = 0;
    let mut upgraded = 0;
    for row in rows {
        let id: String = row.get("id");
        if let Ok(count) = upgrade_one(pool, &id, Some(&req.languages)).await {
            processed += 1;
            upgraded += count;
        }
    }
    Ok(Json(
        json!({"ok": true, "items": processed, "upgraded": upgraded}),
    ))
}

#[derive(Deserialize)]
pub(crate) struct ItemSubtitleQuery {
    #[serde(default)]
    lang: Option<String>,
}

/// Scored subtitle offers for one file of the library.
pub(crate) async fn item_subtitle_search(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(params): Query<ItemSubtitleQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    if !crate::media::subtitles::any_available(db_pool(&s).ok()).await {
        return Err(ApiError::service_unavailable(
            "No subtitle provider is available",
        ));
    }
    let pool = db_pool(&s)?;
    let lang = params.lang.unwrap_or_else(|| "en".to_string());
    let facts = media_facts(pool, &id).await?;
    let name = std::path::Path::new(&facts.path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let hits = crate::media::subtitles::search_all(
        &provider_query(&facts, &name, &lang),
        db_pool(&s).ok(),
    )
    .await;
    let media = crate::media::subtitle_match::MediaRef {
        name: &name,
        duration: facts.duration,
        fps: facts.fps,
    };
    let mut scored: Vec<serde_json::Value> = hits
        .iter()
        .map(|hit| {
            let parts = crate::media::subtitle_match::Tags::parse(
                hit.release.as_deref().unwrap_or_default(),
            );
            let score = crate::media::subtitle_match::score(
                media,
                crate::media::subtitle_match::HitRef {
                    release: hit.release.as_deref(),
                    fps: hit.fps,
                    downloads: hit.downloads,
                },
            );
            json!({
                "provider": hit.provider,
                "id": hit.id,
                "language": hit.language,
                "title": hit.title,
                "release": hit.release,
                "downloads": hit.downloads,
                "fps": hit.fps,
                "hearing_impaired": hit.hearing_impaired,
                "machine_translated": hit.machine_translated,
                "uploader": hit.uploader,
                "score": score.score,
                "parts": {
                    "resolution": parts.resolution,
                    "source": parts.source,
                    "group": parts.group,
                    "fps": hit.fps,
                },
                "match": {
                    "resolution": score.resolution,
                    "source": score.source,
                    "group": score.group,
                    "edition": score.edition,
                    "fps": score.fps,
                },
            })
        })
        .collect();
    scored.sort_by_key(|hit| std::cmp::Reverse(hit["score"].as_u64().unwrap_or(0)));
    Ok(Json(json!({
        "item_id": id,
        "language": lang,
        "duration": facts.duration,
        "fps": facts.fps,
        "hits": scored,
    })))
}

#[derive(Deserialize)]
pub(crate) struct ItemSubtitleFetchReq {
    provider: String,
    id: String,
    #[serde(default)]
    language: Option<String>,
    /// Frame rate the subtitle was authored for, as the search reported it.
    #[serde(default)]
    fps: Option<f64>,
}

/// Download one subtitle, repair a frame-rate difference, and store it next to
/// the video file.
pub(crate) async fn item_subtitle_fetch(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<ItemSubtitleFetchReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    // Providers report language tags in their own case ("FR"); a sidecar name
    // must match the rest of the library ("fr").
    let lang = req
        .language
        .as_deref()
        .unwrap_or("en")
        .trim()
        .to_ascii_lowercase();
    let facts = media_facts(pool, &id).await?;
    let bytes = crate::media::subtitles::download(&req.provider, &req.id, db_pool(&s).ok())
        .await
        .map_err(ApiError::from)?;
    let factor = crate::media::subtitle_match::fps_factor(facts.fps, req.fps);
    let bytes = factor
        .and_then(|factor| {
            crate::media::subtitle_match::retime(&bytes, factor).map(|retimed| (retimed, factor))
        })
        .map(|(retimed, _)| retimed)
        .unwrap_or(bytes);
    let drift = crate::media::subtitle_match::drift_percent(
        facts.duration,
        crate::media::subtitle_match::duration_seconds(&bytes),
    );
    let path = write_sidecar(pool, &facts.path, &lang, &bytes)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(json!({
        "ok": true,
        "path": path,
        "retimed": factor.is_some(),
        "factor": factor,
        "drift_percent": drift,
    })))
}
