use super::*;

#[cfg(feature = "arr")]
pub(crate) async fn list_requests(
    State(state): State<AppState>,
) -> Result<Json<Vec<RequestRow>>, ApiError> {
    let pool = db_pool(&state)?;
    let rows = sqlx::query(
        "SELECT id, title, year, kind, season, episode, status, requested_by, created_at, updated_at, quality_profile_id
         FROM requests ORDER BY id DESC",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| ApiError::from(db_error(error)))?;

    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        items.push(request_from_row(&row)?);
    }
    Ok(Json(items))
}

#[cfg(feature = "arr")]
pub(crate) async fn create_request(
    State(state): State<AppState>,
    Json(req): Json<RequestReq>,
) -> Result<(StatusCode, Json<RequestRow>), ApiError> {
    let new = req.validate()?;
    let pool = db_pool(&state)?;
    super::users::check_quota(pool, &new.requested_by).await?;
    super::users::check_request_permission(
        pool,
        &new.requested_by,
        false,
        new.quality_profile_id.as_deref(),
    )
    .await?;
    let result = sqlx::query(
        "INSERT INTO requests (title, year, kind, season, episode, status, requested_by, quality_profile_id)
         VALUES (?, ?, ?, ?, ?, 'pending', ?, ?)",
    )
    .bind(&new.title)
    .bind(new.year)
    .bind(&new.kind)
    .bind(new.season)
    .bind(new.episode)
    .bind(&new.requested_by)
    .bind(&new.quality_profile_id)
    .execute(pool)
    .await
    .map_err(|error| ApiError::from(db_error(error)))?;

    let item = request_by_id(pool, result.last_insert_rowid()).await?;
    insert_audit(
        pool,
        "request.create",
        Some(&item.id.to_string()),
        "api",
        "ok",
    )
    .await;
    tracing::info!(id = item.id, title = %item.title, "request created");
    Ok((StatusCode::CREATED, Json(item)))
}

#[cfg(feature = "arr")]
pub(crate) async fn approve_request(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<RequestRow>, ApiError> {
    let item = set_request_status(&state, id, "approved").await?;
    if let Some(pool) = &state.db {
        insert_audit(pool, "request.approve", Some(&id.to_string()), "api", "ok").await;
    }
    // It turns "available" when the pipeline imports the grab, not when it is sent.
    if let Err(err) = fulfill_request(&state, &item).await {
        tracing::warn!(id = item.id, error = ?err, "request fulfillment failed");
    }
    let pool = db_pool(&state)?;
    let item = request_by_id(pool, id).await.unwrap_or(item);
    Ok(Json(item))
}

#[cfg(feature = "arr")]
pub(crate) async fn decline_request(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<RequestRow>, ApiError> {
    let item = set_request_status(&state, id, "declined").await?;
    if let Some(pool) = &state.db {
        insert_audit(pool, "request.decline", Some(&id.to_string()), "api", "ok").await;
    }
    Ok(Json(item))
}

#[cfg(feature = "arr")]
pub(crate) async fn set_request_status(
    state: &AppState,
    id: i64,
    status: &str,
) -> Result<RequestRow, ApiError> {
    let pool = db_pool(state)?;
    let result =
        sqlx::query("UPDATE requests SET status = ?, updated_at = datetime('now') WHERE id = ?")
            .bind(status)
            .bind(id)
            .execute(pool)
            .await
            .map_err(|error| ApiError::from(db_error(error)))?;
    if result.rows_affected() == 0 {
        return Err(ApiError::not_found(format!("request not found: {id}")));
    }

    let item = request_by_id(pool, id).await?;
    tracing::info!(id, status, "request status changed");
    Ok(item)
}

#[cfg(feature = "arr")]
pub(crate) async fn delete_request(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let pool = db_pool(&state)?;
    let result = sqlx::query("DELETE FROM requests WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map_err(|error| ApiError::from(db_error(error)))?;
    if result.rows_affected() == 0 {
        return Err(ApiError::not_found(format!("request not found: {id}")));
    }
    tracing::info!(id, "request deleted");
    Ok(StatusCode::OK)
}

#[cfg(feature = "arr")]
pub(crate) async fn request_by_id(pool: &SqlitePool, id: i64) -> Result<RequestRow, ApiError> {
    let row = sqlx::query(
        "SELECT id, title, year, kind, season, episode, status, requested_by, created_at, updated_at, quality_profile_id
         FROM requests WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(|error| ApiError::from(db_error(error)))?
    .ok_or_else(|| ApiError::not_found(format!("request not found: {id}")))?;
    request_from_row(&row)
}

#[cfg(feature = "arr")]
pub(crate) fn request_from_row(row: &sqlx::sqlite::SqliteRow) -> Result<RequestRow, ApiError> {
    let map = |error| ApiError::from(db_error(error));
    Ok(RequestRow {
        id: row.try_get("id").map_err(map)?,
        title: row.try_get("title").map_err(map)?,
        year: row.try_get("year").map_err(map)?,
        kind: row.try_get("kind").map_err(map)?,
        season: row.try_get("season").ok().flatten(),
        episode: row.try_get("episode").ok().flatten(),
        status: row.try_get("status").map_err(map)?,
        requested_by: row.try_get("requested_by").map_err(map)?,
        created_at: row.try_get("created_at").map_err(map)?,
        updated_at: row.try_get("updated_at").map_err(map)?,
        quality_profile_id: row.try_get("quality_profile_id").ok().flatten(),
    })
}
