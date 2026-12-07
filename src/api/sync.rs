//! Offline sync endpoints.

use super::*;

async fn load_manifest(
    s: &AppState,
    pool: &SqlitePool,
) -> Result<Vec<serde_json::Value>, ApiError> {
    let rows = sqlx::query(
        "SELECT id, kind, title, year, path, size, mtime FROM media_items ORDER BY title COLLATE NOCASE",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(rows
        .iter()
        .map(|r| {
            let id: String = r.get("id");
            json!({
                "id": id,
                "kind": r.get::<String,_>("kind"),
                "title": r.get::<String,_>("title"),
                "year": r.try_get::<i64,_>("year").ok(),
                "size": r.get::<i64,_>("size"),
                "mtime": r.get::<String,_>("mtime"),
                "download_url": s.url(&format!("/api/v1/items/{id}/download")),
            })
        })
        .collect())
}

pub(crate) async fn sync_manifest(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let items = load_manifest(&s, pool).await?;
    Ok(Json(json!({"items": items})))
}

pub(crate) async fn download_item(
    State(s): State<AppState>,
    Path(id): Path<String>,
    current: Option<Extension<CurrentUser>>,
) -> Result<Response, ApiError> {
    let pool = db_pool(&s)?;
    users::require_permission(pool, &current, users::Permission::Download).await?;
    let row = sqlx::query("SELECT path, title FROM media_items WHERE id = ?")
        .bind(&id)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?
        .ok_or_else(|| ApiError::not_found(format!("item not found: {id}")))?;
    let path: String = row.get("path");
    let title: String = row.get("title");
    let mut response = crate::media::streaming::serve_file(std::path::Path::new(&path), None).await;
    let disposition = format!("attachment; filename=\"{title}\"");
    if let Ok(value) = axum::http::HeaderValue::from_str(&disposition) {
        response
            .headers_mut()
            .insert(axum::http::header::CONTENT_DISPOSITION, value);
    }
    Ok(response)
}
