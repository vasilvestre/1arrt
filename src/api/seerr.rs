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

#[allow(clippy::too_many_arguments)]
fn seerr_request(
    id: i64,
    title: &str,
    year: Option<i64>,
    kind: &str,
    season: Option<i64>,
    episode: Option<i64>,
    status: &str,
    user: &str,
    created: &str,
) -> serde_json::Value {
    let media_type = if kind.eq_ignore_ascii_case("series") {
        "tv"
    } else {
        "movie"
    };
    json!({
        "id": id,
        "status": status_code(status),
        "media": { "mediaType": media_type, "title": title, "year": year, "season": season, "episode": episode },
        "requestedBy": { "displayName": user },
        "createdAt": created,
        "title": title,
        "year": year,
        "kind": kind,
        "rawStatus": status,
    })
}

pub(crate) async fn seerr_list(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT id, title, year, kind, season, episode, status, requested_by, created_at FROM requests ORDER BY id DESC",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            seerr_request(
                r.get("id"),
                &r.get::<String, _>("title"),
                r.try_get("year").ok(),
                &r.get::<String, _>("kind"),
                r.try_get("season").ok().flatten(),
                r.try_get("episode").ok().flatten(),
                &r.get::<String, _>("status"),
                &r.get::<String, _>("requested_by"),
                &r.get::<String, _>("created_at"),
            )
        })
        .collect();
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
    let pool = db_pool(&s)?;
    super::users::check_quota(pool, &user).await?;
    let result = sqlx::query(
        "INSERT INTO requests (title, year, kind, season, episode, status, requested_by) VALUES (?, ?, ?, ?, ?, 'pending', ?)",
    )
    .bind(&title)
    .bind(req.year)
    .bind(kind)
    .bind(req.season)
    .bind(req.episode)
    .bind(&user)
    .execute(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let id = result.last_insert_rowid();
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": id,
            "status": 1,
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
        "SELECT id, title, year, kind, season, episode, status, requested_by, created_at FROM requests WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?
    .ok_or_else(|| ApiError::not_found(format!("request not found: {id}")))?;
    Ok(Json(seerr_request(
        row.get("id"),
        &row.get::<String, _>("title"),
        row.try_get("year").ok(),
        &row.get::<String, _>("kind"),
        row.try_get("season").ok().flatten(),
        row.try_get("episode").ok().flatten(),
        &row.get::<String, _>("status"),
        &row.get::<String, _>("requested_by"),
        &row.get::<String, _>("created_at"),
    )))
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
    set_seerr_status(&s, id, "approved").await
}

pub(crate) async fn seerr_decline(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    set_seerr_status(&s, id, "declined").await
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
        "SELECT id, title, year, kind, season, episode, status, requested_by, created_at FROM requests WHERE requested_by = ? ORDER BY id DESC",
    )
    .bind(&user)
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let results: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            seerr_request(
                r.get("id"),
                &r.get::<String, _>("title"),
                r.try_get("year").ok(),
                &r.get::<String, _>("kind"),
                r.try_get("season").ok().flatten(),
                r.try_get("episode").ok().flatten(),
                &r.get::<String, _>("status"),
                &r.get::<String, _>("requested_by"),
                &r.get::<String, _>("created_at"),
            )
        })
        .collect();
    Ok(Json(json!({ "results": results, "total": results.len() })))
}
