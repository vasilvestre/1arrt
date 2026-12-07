//! Seerr/Overseerr-compatible request endpoints under `/api/v1/request`.

use super::*;

fn status_code(status: &str) -> i64 {
    match status {
        "approved" => 2,
        "declined" => 3,
        "available" => 4,
        _ => 1,
    }
}

/// One row of the `requests` table, as read back for a Seerr-compatible
/// response.
struct SeerrRequestRow<'a> {
    id: i64,
    title: &'a str,
    year: Option<i64>,
    kind: &'a str,
    season: Option<i64>,
    episode: Option<i64>,
    status: &'a str,
    user: &'a str,
    created: &'a str,
    quality_profile_id: Option<&'a str>,
    is_4k: bool,
}

fn seerr_request(row: SeerrRequestRow<'_>) -> serde_json::Value {
    let media_type = if row.kind.eq_ignore_ascii_case("series") {
        "tv"
    } else {
        "movie"
    };
    json!({
        "id": row.id,
        "status": status_code(row.status),
        "media": {
            "mediaType": media_type,
            "title": row.title,
            "year": row.year,
            "season": row.season,
            "episode": row.episode,
        },
        "requestedBy": { "displayName": row.user },
        "createdAt": row.created,
        "title": row.title,
        "year": row.year,
        "kind": row.kind,
        "rawStatus": row.status,
        "is4k": row.is_4k,
        "qualityProfileId": row.quality_profile_id,
    })
}

fn seerr_request_from_row(r: &sqlx::sqlite::SqliteRow) -> serde_json::Value {
    seerr_request(SeerrRequestRow {
        id: r.get("id"),
        title: &r.get::<String, _>("title"),
        year: r.try_get("year").ok(),
        kind: &r.get::<String, _>("kind"),
        season: r.try_get("season").ok().flatten(),
        episode: r.try_get("episode").ok().flatten(),
        status: &r.get::<String, _>("status"),
        user: &r.get::<String, _>("requested_by"),
        created: &r.get::<String, _>("created_at"),
        quality_profile_id: r.try_get::<String, _>("quality_profile_id").ok().as_deref(),
        is_4k: r.get::<i64, _>("is_4k") != 0,
    })
}

pub(crate) async fn seerr_list(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT id, title, year, kind, season, episode, status, requested_by, created_at, quality_profile_id, is_4k FROM requests ORDER BY id DESC",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows.iter().map(seerr_request_from_row).collect();
    let total = items.len();
    Ok(Json(
        json!({ "pageInfo": { "pages": 1, "pageSize": total, "results": total }, "results": items }),
    ))
}

#[derive(Deserialize)]
pub(crate) struct SeerrCreate {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    year: Option<i64>,
    #[serde(default, alias = "mediaType")]
    media_type: Option<String>,
    #[serde(default, alias = "requestedBy")]
    requested_by: Option<String>,
    #[serde(default)]
    season: Option<i64>,
    #[serde(default)]
    episode: Option<i64>,
    #[serde(default, alias = "qualityProfileId")]
    quality_profile_id: Option<String>,
    #[serde(default, alias = "is4k")]
    is_4k: bool,
}

/// Global auto-approval settings, stored as JSON under the `requests` key of
/// the generic `settings` table (same pattern as `transcode`). Mirrors
/// Overseerr/Jellyseerr's separate "Auto-approve" and "Auto-approve 4K"
/// toggles.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub(crate) struct RequestAutoApprove {
    #[serde(default)]
    pub auto_approve: bool,
    #[serde(default)]
    pub auto_approve_4k: bool,
}

pub(crate) async fn request_auto_approve_settings(
    pool: &SqlitePool,
) -> Result<RequestAutoApprove, ApiError> {
    let value: Option<String> =
        sqlx::query_scalar("SELECT value FROM settings WHERE key = 'requests'")
            .fetch_optional(pool)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(value
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default())
}

pub(crate) async fn get_request_settings(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let settings = request_auto_approve_settings(db_pool(&s)?).await?;
    Ok(Json(json!({
        "auto_approve": settings.auto_approve,
        "auto_approve_4k": settings.auto_approve_4k,
    })))
}

pub(crate) async fn save_request_settings(
    State(s): State<AppState>,
    user: Option<Extension<CurrentUser>>,
    Json(body): Json<RequestAutoApprove>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(user.as_ref().map(|Extension(user)| user))?;
    let pool = db_pool(&s)?;
    let value = serde_json::to_string(&body).unwrap_or_default();
    sqlx::query(
        "INSERT INTO settings (key, value, updated_at) VALUES ('requests', ?, datetime('now'))
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
    )
    .bind(value)
    .execute(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(Json(json!({
        "ok": true,
        "auto_approve": body.auto_approve,
        "auto_approve_4k": body.auto_approve_4k,
    })))
}

pub(crate) async fn seerr_create(
    State(s): State<AppState>,
    Json(req): Json<SeerrCreate>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    let title = req
        .title
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .ok_or_else(|| ApiError::bad_request("title is required"))?;
    let kind = match req.media_type.as_deref().unwrap_or("movie") {
        "tv" | "series" => "series",
        _ => "movie",
    };
    let user = req.requested_by.unwrap_or_else(|| "seerr".to_string());
    let is_4k = req.is_4k;
    let quality_profile_id = req.quality_profile_id;
    let pool = db_pool(&s)?;
    super::users::check_quota(pool, &user).await?;
    super::users::check_request_permission(pool, &user, is_4k, quality_profile_id.as_deref())
        .await?;
    let auto_approve = request_auto_approve_settings(pool).await?;
    let status = if (is_4k && auto_approve.auto_approve_4k) || (!is_4k && auto_approve.auto_approve)
    {
        "approved"
    } else {
        "pending"
    };
    let result = sqlx::query(
        "INSERT INTO requests (title, year, kind, season, episode, status, requested_by, quality_profile_id, is_4k)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&title)
    .bind(req.year)
    .bind(kind)
    .bind(req.season)
    .bind(req.episode)
    .bind(status)
    .bind(&user)
    .bind(&quality_profile_id)
    .bind(i64::from(is_4k))
    .execute(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let id = result.last_insert_rowid();
    insert_audit(pool, "request.create", Some(&id.to_string()), "api", "ok").await;
    if status == "approved" {
        // Auto-approval skips the manual seerr_approve step, but the audit
        // trail stays the same as a manual approval.
        insert_audit(pool, "request.approve", Some(&id.to_string()), "api", "ok").await;
    }
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": id,
            "status": status_code(status),
            "media": { "mediaType": if kind == "series" { "tv" } else { "movie" } },
        })),
    ))
}

pub(crate) async fn seerr_get(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let row = sqlx::query(
        "SELECT id, title, year, kind, season, episode, status, requested_by, created_at, quality_profile_id, is_4k FROM requests WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?
    .ok_or_else(|| ApiError::not_found(format!("request not found: {id}")))?;
    Ok(Json(seerr_request_from_row(&row)))
}

pub(crate) async fn seerr_count(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query("SELECT status, COUNT(*) AS n FROM requests GROUP BY status")
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let mut pending = 0;
    let mut approved = 0;
    let mut declined = 0;
    let mut available = 0;
    for row in rows {
        let n: i64 = row.get("n");
        match row.get::<String, _>("status").as_str() {
            "approved" => approved = n,
            "declined" => declined = n,
            "available" => available = n,
            _ => pending = n,
        }
    }
    Ok(Json(json!({
        "pending": pending,
        "approved": approved,
        "declined": declined,
        "available": available,
        "total": pending + approved + declined + available,
    })))
}

async fn set_seerr_status(
    s: &AppState,
    id: i64,
    status: &str,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(s)?;
    let result =
        sqlx::query("UPDATE requests SET status = ?, updated_at = datetime('now') WHERE id = ?")
            .bind(status)
            .bind(id)
            .execute(pool)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    if result.rows_affected() == 0 {
        return Err(ApiError::not_found(format!("request not found: {id}")));
    }
    Ok(Json(
        json!({"id": id, "status": status_code(status), "rawStatus": status}),
    ))
}

pub(crate) async fn seerr_approve(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let result = set_seerr_status(&s, id, "approved").await?;
    insert_audit(
        db_pool(&s)?,
        "request.approve",
        Some(&id.to_string()),
        "api",
        "ok",
    )
    .await;
    Ok(result)
}

pub(crate) async fn seerr_decline(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let result = set_seerr_status(&s, id, "declined").await?;
    insert_audit(
        db_pool(&s)?,
        "request.decline",
        Some(&id.to_string()),
        "api",
        "ok",
    )
    .await;
    Ok(result)
}

pub(crate) async fn seerr_issues(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT i.id, i.title, i.description, i.status, i.created_by, i.created_at,
                (SELECT COUNT(*) FROM issue_comments c WHERE c.issue_id = i.id) AS comments
         FROM issues i ORDER BY i.id DESC",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let results: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<i64,_>("id"),
                "issueType": 1,
                "status": r.get::<String,_>("status"),
                "problemSeason": 0,
                "createdBy": { "displayName": r.get::<String,_>("created_by") },
                "comments": r.get::<i64,_>("comments"),
                "title": r.get::<String,_>("title"),
                "description": r.try_get::<String,_>("description").ok(),
                "createdAt": r.get::<String,_>("created_at"),
            })
        })
        .collect();
    let total = results.len();
    Ok(Json(
        json!({ "pageInfo": { "pages": 1, "pageSize": total, "results": total }, "results": results }),
    ))
}

#[derive(Deserialize)]
pub(crate) struct SeerrIssueReq {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    message: Option<String>,
    #[serde(default, alias = "problemSeason")]
    problem_season: Option<String>,
}

pub(crate) async fn seerr_create_issue(
    State(s): State<AppState>,
    Json(req): Json<SeerrIssueReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    let title = req
        .title
        .or(req.problem_season)
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .ok_or_else(|| ApiError::bad_request("title is required"))?;
    let pool = db_pool(&s)?;
    let result = sqlx::query("INSERT INTO issues (title, description) VALUES (?, ?)")
        .bind(&title)
        .bind(&req.message)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "id": result.last_insert_rowid(), "status": "open" })),
    ))
}

#[derive(Deserialize)]
pub(crate) struct CommentReq {
    message: String,
    #[serde(default)]
    created_by: Option<String>,
}

pub(crate) async fn seerr_add_comment(
    State(s): State<AppState>,
    Path(id): Path<i64>,
    Json(req): Json<CommentReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    if req.message.trim().is_empty() {
        return Err(ApiError::bad_request("message is required"));
    }
    let pool = db_pool(&s)?;
    let result =
        sqlx::query("INSERT INTO issue_comments (issue_id, message, created_by) VALUES (?, ?, ?)")
            .bind(id)
            .bind(req.message.trim())
            .bind(req.created_by.as_deref().unwrap_or("anonymous"))
            .execute(pool)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "id": result.last_insert_rowid() })),
    ))
}

pub(crate) async fn seerr_comments(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT id, message, created_by, created_at FROM issue_comments WHERE issue_id = ? ORDER BY id",
    )
    .bind(id)
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let results: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<i64,_>("id"),
                "message": r.get::<String,_>("message"),
                "createdBy": { "displayName": r.get::<String,_>("created_by") },
                "createdAt": r.get::<String,_>("created_at"),
            })
        })
        .collect();
    Ok(Json(json!(results)))
}

pub(crate) async fn seerr_media(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT id, kind, title, year, path FROM media_items ORDER BY title COLLATE NOCASE",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let results: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            let path: String = r.get("path");
            let kind: String = r.get("kind");
            json!({
                "id": r.get::<String,_>("id"),
                "mediaType": if kind.eq_ignore_ascii_case("series") { "tv" } else { "movie" },
                "title": r.get::<String,_>("title"),
                "year": r.try_get::<i64,_>("year").ok(),
                "status": if std::path::Path::new(&path).exists() { 5 } else { 3 },
            })
        })
        .collect();
    let total = results.len();
    Ok(Json(
        json!({ "pageInfo": { "pages": 1, "pageSize": total, "results": total }, "results": results }),
    ))
}

pub(crate) async fn seerr_user_requests(
    State(s): State<AppState>,
    Path(user): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT id, title, year, kind, season, episode, status, requested_by, created_at, quality_profile_id, is_4k FROM requests WHERE requested_by = ? ORDER BY id DESC",
    )
    .bind(&user)
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let results: Vec<serde_json::Value> = rows.iter().map(seerr_request_from_row).collect();
    Ok(Json(json!({ "results": results, "total": results.len() })))
}
