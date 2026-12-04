use super::*;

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
    let lang = params.lang.unwrap_or_else(|| "en".to_string());
    let client = crate::media::subtitles::client().ok_or_else(|| {
        ApiError::service_unavailable(
            "OpenSubtitles API key is not configured; set ONERARRT_OPENSUBTITLES_API_KEY",
        )
    })?;
    let hits = client.search(query, &lang).await.map_err(ApiError::from)?;
    Ok(Json(json!(hits)))
}

#[derive(Deserialize)]
pub(crate) struct SubtitleDownloadReq {
    item_id: String,
    file_id: i64,
    #[serde(default)]
    language: Option<String>,
}

pub(crate) async fn subtitle_download(
    State(s): State<AppState>,
    Json(req): Json<SubtitleDownloadReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let client = crate::media::subtitles::client().ok_or_else(|| {
        ApiError::service_unavailable(
            "OpenSubtitles API key is not configured; set ONERARRT_OPENSUBTITLES_API_KEY",
        )
    })?;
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
    let lang = req.language.clone().unwrap_or_else(|| "en".to_string());
    let sidecar = media.with_file_name(format!("{stem}.{lang}.srt"));
    let bytes = client.download(req.file_id).await.map_err(ApiError::from)?;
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
