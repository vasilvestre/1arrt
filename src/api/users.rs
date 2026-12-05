//! Per-user library access and parental controls.

use super::*;

pub(crate) async fn list_user_libraries(
    State(s): State<AppState>,
    Path(user): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query("SELECT library FROM user_libraries WHERE user_id = ? ORDER BY library")
        .bind(&user)
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let libraries: Vec<String> = rows.iter().map(|r| r.get("library")).collect();
    Ok(Json(json!({"user": user, "libraries": libraries})))
}

#[derive(Deserialize)]
pub(crate) struct LibrariesReq {
    libraries: Vec<String>,
}

pub(crate) async fn set_user_libraries(
    State(s): State<AppState>,
    Path(user): Path<String>,
    Json(req): Json<LibrariesReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    sqlx::query("DELETE FROM user_libraries WHERE user_id = ?")
        .bind(&user)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    for library in &req.libraries {
        let library = library.trim();
        if library.is_empty() {
            continue;
        }
        sqlx::query("INSERT OR IGNORE INTO user_libraries (user_id, library) VALUES (?, ?)")
            .bind(&user)
            .bind(library)
            .execute(pool)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    }
    Ok(Json(
        json!({"ok": true, "user": user, "libraries": req.libraries}),
    ))
}

pub(crate) async fn get_user_settings(
    State(s): State<AppState>,
    Path(user): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let row = sqlx::query("SELECT max_rating FROM user_settings WHERE user_id = ?")
        .bind(&user)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let max_rating: Option<String> = row.and_then(|r| r.try_get("max_rating").ok());
    Ok(Json(json!({"user": user, "max_rating": max_rating})))
}

#[derive(Deserialize)]
pub(crate) struct UserSettingsReq {
    #[serde(default)]
    max_rating: Option<String>,
}

pub(crate) async fn set_user_settings(
    State(s): State<AppState>,
    Path(user): Path<String>,
    Json(req): Json<UserSettingsReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    sqlx::query(
        "INSERT INTO user_settings (user_id, max_rating, updated_at) VALUES (?, ?, datetime('now'))
         ON CONFLICT(user_id) DO UPDATE SET max_rating=excluded.max_rating, updated_at=datetime('now')",
    )
    .bind(&user)
    .bind(&req.max_rating)
    .execute(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(Json(
        json!({"ok": true, "user": user, "max_rating": req.max_rating}),
    ))
}

#[derive(Deserialize)]
pub(crate) struct QuotaReq {
    limit_per_period: i64,
    period_days: i64,
}

/// Reject a request when the user is over their rolling quota.
pub(crate) async fn check_quota(pool: &SqlitePool, user: &str) -> Result<(), ApiError> {
    let row =
        sqlx::query("SELECT limit_per_period, period_days FROM request_quotas WHERE user_id = ?")
            .bind(user)
            .fetch_optional(pool)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let Some(row) = row else {
        return Ok(());
    };
    let limit: i64 = row.get("limit_per_period");
    let days: i64 = row.get("period_days");
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM requests WHERE requested_by = ? AND created_at >= datetime('now', ?)",
    )
    .bind(user)
    .bind(format!("-{days} days"))
    .fetch_one(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    if count >= limit {
        return Err(ApiError::too_many_requests(format!(
            "request quota reached for {user}: {count}/{limit} in {days} days"
        )));
    }
    Ok(())
}

pub(crate) async fn get_quota(
    State(s): State<AppState>,
    Path(user): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let row =
        sqlx::query("SELECT limit_per_period, period_days FROM request_quotas WHERE user_id = ?")
            .bind(&user)
            .fetch_optional(pool)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let (limit, days) = match row {
        Some(r) => (
            r.get::<i64, _>("limit_per_period"),
            r.get::<i64, _>("period_days"),
        ),
        None => (10, 7),
    };
    Ok(Json(
        json!({"user": user, "limit_per_period": limit, "period_days": days}),
    ))
}

pub(crate) async fn set_quota(
    State(s): State<AppState>,
    Path(user): Path<String>,
    Json(req): Json<QuotaReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    if req.limit_per_period < 1 || req.period_days < 1 {
        return Err(ApiError::bad_request("limit and period must be positive"));
    }
    let pool = db_pool(&s)?;
    sqlx::query(
        "INSERT INTO request_quotas (user_id, limit_per_period, period_days, updated_at) VALUES (?, ?, ?, datetime('now'))
         ON CONFLICT(user_id) DO UPDATE SET limit_per_period=excluded.limit_per_period, period_days=excluded.period_days, updated_at=datetime('now')",
    )
    .bind(&user)
    .bind(req.limit_per_period)
    .bind(req.period_days)
    .execute(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(Json(
        json!({"ok": true, "user": user, "limit_per_period": req.limit_per_period, "period_days": req.period_days}),
    ))
}

pub(crate) async fn list_watchlist(
    State(s): State<AppState>,
    Path(user): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows =
        sqlx::query("SELECT id, title, year, kind FROM watchlist WHERE user_id = ? ORDER BY title")
            .bind(&user)
            .fetch_all(pool)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<i64,_>("id"),
                "title": r.get::<String,_>("title"),
                "year": r.try_get::<i64,_>("year").ok(),
                "kind": r.get::<String,_>("kind"),
            })
        })
        .collect();
    Ok(Json(json!({"user": user, "items": items})))
}

#[derive(Deserialize)]
pub(crate) struct WatchlistReq {
    title: String,
    #[serde(default)]
    year: Option<i64>,
    #[serde(default)]
    kind: Option<String>,
}

pub(crate) async fn add_watchlist(
    State(s): State<AppState>,
    Path(user): Path<String>,
    Json(req): Json<WatchlistReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    let title = req.title.trim().to_string();
    if title.is_empty() {
        return Err(ApiError::bad_request("title is required"));
    }
    let kind = req.kind.unwrap_or_else(|| "movie".to_string());
    let pool = db_pool(&s)?;
    sqlx::query("INSERT OR IGNORE INTO watchlist (user_id, title, year, kind) VALUES (?, ?, ?, ?)")
        .bind(&user)
        .bind(&title)
        .bind(req.year)
        .bind(&kind)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"ok": true, "user": user, "title": title})),
    ))
}

pub(crate) async fn import_watchlist(
    State(s): State<AppState>,
    Path(user): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query("SELECT title, year, kind FROM watchlist WHERE user_id = ?")
        .bind(&user)
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let mut created = 0i64;
    for row in rows {
        let title: String = row.get("title");
        let year: Option<i64> = row.try_get("year").ok();
        let kind: String = row.get("kind");
        let exists: Option<i64> =
            sqlx::query_scalar("SELECT id FROM requests WHERE lower(title) = lower(?) LIMIT 1")
                .bind(&title)
                .fetch_optional(pool)
                .await
                .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
        if exists.is_some() {
            continue;
        }
        sqlx::query(
            "INSERT INTO requests (title, year, kind, status, requested_by) VALUES (?, ?, ?, 'pending', ?)",
        )
        .bind(&title)
        .bind(year)
        .bind(&kind)
        .bind(&user)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
        created += 1;
    }
    Ok(Json(json!({"ok": true, "user": user, "created": created})))
}

// Per-user player preferences.

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct PlayerSettings {
    pub quality: String,
    pub speed: String,
    pub resume_behavior: String,
    pub autoplay_next: bool,
    pub volume: f64,
    pub auto_hide: bool,
    pub audio_language: String,
    pub subtitle_language: String,
}

impl Default for PlayerSettings {
    fn default() -> Self {
        Self {
            quality: "auto".to_string(),
            speed: "balanced".to_string(),
            resume_behavior: "ask".to_string(),
            autoplay_next: true,
            volume: 0.8,
            auto_hide: true,
            audio_language: String::new(),
            subtitle_language: String::new(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct SettingsQuery {
    user: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct SettingsBody {
    user: Option<String>,
    #[serde(flatten)]
    settings: PlayerSettings,
}

fn user_of(value: Option<String>) -> String {
    value
        .filter(|user| !user.trim().is_empty())
        .unwrap_or_else(|| "default".to_string())
}

fn from_row(row: &sqlx::sqlite::SqliteRow) -> PlayerSettings {
    PlayerSettings {
        quality: row.get("quality"),
        speed: row.get("speed"),
        resume_behavior: row.get("resume_behavior"),
        autoplay_next: row.get::<i64, _>("autoplay_next") != 0,
        volume: row.get("volume"),
        auto_hide: row.get::<i64, _>("auto_hide") != 0,
        audio_language: row.get("audio_language"),
        subtitle_language: row.get("subtitle_language"),
    }
}

pub(crate) async fn get_player_settings(
    State(s): State<AppState>,
    Query(query): Query<SettingsQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let user = user_of(query.user);
    let row = sqlx::query("SELECT * FROM user_player_settings WHERE user_id = ?")
        .bind(&user)
        .fetch_optional(pool)
        .await
        .map_err(|error| ApiError::from(Error::Db(error.to_string())))?;
    let settings = row.as_ref().map(from_row).unwrap_or_default();
    Ok(Json(json!({
        "user": user,
        "quality": settings.quality,
        "speed": settings.speed,
        "resume_behavior": settings.resume_behavior,
        "autoplay_next": settings.autoplay_next,
        "volume": settings.volume,
        "auto_hide": settings.auto_hide,
        "audio_language": settings.audio_language,
        "subtitle_language": settings.subtitle_language,
    })))
}

pub(crate) async fn save_player_settings(
    State(s): State<AppState>,
    Json(body): Json<SettingsBody>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let user = user_of(body.user);
    let settings = body.settings;
    sqlx::query(
        "INSERT INTO user_player_settings
            (user_id, quality, speed, resume_behavior, autoplay_next, volume, auto_hide,
             audio_language, subtitle_language, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, datetime('now'))
         ON CONFLICT(user_id) DO UPDATE SET
            quality=excluded.quality,
            speed=excluded.speed,
            resume_behavior=excluded.resume_behavior,
            autoplay_next=excluded.autoplay_next,
            volume=excluded.volume,
            auto_hide=excluded.auto_hide,
            audio_language=excluded.audio_language,
            subtitle_language=excluded.subtitle_language,
            updated_at=datetime('now')",
    )
    .bind(&user)
    .bind(&settings.quality)
    .bind(&settings.speed)
    .bind(&settings.resume_behavior)
    .bind(i64::from(settings.autoplay_next))
    .bind(settings.volume)
    .bind(i64::from(settings.auto_hide))
    .bind(&settings.audio_language)
    .bind(&settings.subtitle_language)
    .execute(pool)
    .await
    .map_err(|error| ApiError::from(Error::Db(error.to_string())))?;
    Ok(Json(json!({"ok": true, "user": user})))
}
