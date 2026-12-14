//! Guest links: temporary, view-only invitations.
//!
//! A link is redeemed at `/g/<token>`, which turns it into a `guest_sessions`
//! row and an `onr_guest` cookie. Requests carrying that cookie resolve to the
//! `guest` role and a [`GuestContext`], and the auth middleware refuses every
//! route outside the viewing allowlist.

use axum::http::{HeaderMap, Method};
use chrono::{Duration, Utc};
use sqlx::{Row, SqlitePool};
use uuid::Uuid;

/// The resolved guest of the current request.
#[derive(Debug, Clone)]
pub struct GuestContext {
    pub session_id: String,
    pub link_id: String,
    pub label: String,
    pub scope: String,
    pub item_id: Option<String>,
    pub expires_at: String,
}

/// Why a guest cookie or link was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuestError {
    NotFound,
    Expired,
    Revoked,
    UsedUp,
    IpLimit,
}

impl GuestError {
    pub fn code(self) -> &'static str {
        match self {
            Self::NotFound => "not_found",
            Self::Expired => "expired",
            Self::Revoked => "revoked",
            Self::UsedUp => "used_up",
            Self::IpLimit => "ip_limit",
        }
    }
}

pub fn new_token() -> String {
    // Two UUIDv4 values give 244 random bits in a URL-safe alphabet.
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

/// Link previewers fetch `/g/<token>` too; they must not spend a use or the
/// per-IP slot before the person opens the link.
pub fn is_preview_bot(headers: &HeaderMap) -> bool {
    let ua = headers
        .get(axum::http::header::USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    [
        "discordbot",
        "slackbot",
        "telegrambot",
        "whatsapp",
        "twitterbot",
        "facebookexternalhit",
        "linkedinbot",
        "skypeuripreview",
        "applebot",
        "googlebot",
        "bingbot",
        "crawler",
        "spider",
        "bot/",
        "curl/",
        "wget/",
        "python-",
        "go-http-client",
        "headlesschrome",
    ]
    .iter()
    .any(|token| ua.contains(token))
}

/// Read one cookie value from a request, without decoding anything.
pub fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    for value in headers.get_all(axum::http::header::COOKIE) {
        let Ok(text) = value.to_str() else {
            continue;
        };
        for pair in text.split(';') {
            if let Some((key, val)) = pair.trim().split_once('=')
                && key == name
            {
                return Some(val.to_string());
            }
        }
    }
    None
}

/// Resolve a guest cookie against the database. Expired or revoked links stay
/// refused even when the session row already exists.
pub async fn resolve_session(pool: &SqlitePool, token: &str) -> Result<GuestContext, GuestError> {
    let row = sqlx::query(
        "SELECT s.id AS session_id, s.link_id, l.label, l.scope, l.item_id,
                l.expires_at, l.revoked_at,
                (l.expires_at <= datetime('now')) AS expired
         FROM guest_sessions s
         JOIN guest_links l ON l.id = s.link_id
         WHERE s.token = ?",
    )
    .bind(token)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten()
    .ok_or(GuestError::NotFound)?;

    if row.get::<Option<String>, _>("revoked_at").is_some() {
        return Err(GuestError::Revoked);
    }
    let expired: i64 = row.try_get("expired").unwrap_or(1);
    if expired != 0 {
        return Err(GuestError::Expired);
    }
    Ok(GuestContext {
        session_id: row.get("session_id"),
        link_id: row.get("link_id"),
        label: row.try_get("label").unwrap_or_default(),
        scope: row
            .try_get("scope")
            .unwrap_or_else(|_| "library".to_string()),
        item_id: row.try_get("item_id").ok().flatten(),
        expires_at: row.get("expires_at"),
    })
}

/// Outcome of redeeming a link token. `Reused` means the caller already held a
/// session for this link, so opening the link again does not spend a use.
pub enum Redeem {
    New {
        session_token: String,
        expires_at: String,
        max_age: i64,
    },
    Reused {
        session_token: String,
        expires_at: String,
        max_age: i64,
    },
}

/// Turn an invite token into a session. The caller must have checked the
/// request has no live session for this link yet, or pass its token as `reuse`.
pub async fn redeem(
    pool: &SqlitePool,
    link_token: &str,
    ip: Option<&str>,
    reuse: Option<&str>,
) -> Result<Redeem, GuestError> {
    let link = sqlx::query(
        "SELECT id, expires_at, max_uses, max_per_ip, revoked_at,
                (expires_at <= datetime('now')) AS expired
         FROM guest_links WHERE token = ?",
    )
    .bind(link_token)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten()
    .ok_or(GuestError::NotFound)?;

    if link.get::<Option<String>, _>("revoked_at").is_some() {
        return Err(GuestError::Revoked);
    }
    if link.try_get::<i64, _>("expired").unwrap_or(1) != 0 {
        return Err(GuestError::Expired);
    }
    let link_id: String = link.get("id");
    let expires_at: String = link.get("expires_at");
    let max_age = sqlx::query_scalar::<_, i64>(
        "SELECT CAST(strftime('%s', ?) - strftime('%s', 'now') AS INTEGER)",
    )
    .bind(&expires_at)
    .fetch_one(pool)
    .await
    .unwrap_or(0)
    .max(0);

    // An existing session for this link keeps its token and spends no new use.
    if let Some(token) = reuse {
        let found: Option<String> =
            sqlx::query_scalar("SELECT token FROM guest_sessions WHERE link_id = ? AND token = ?")
                .bind(&link_id)
                .bind(token)
                .fetch_optional(pool)
                .await
                .ok()
                .flatten();
        if let Some(token) = found {
            sqlx::query("UPDATE guest_sessions SET last_seen = datetime('now') WHERE token = ?")
                .bind(&token)
                .execute(pool)
                .await
                .ok();
            return Ok(Redeem::Reused {
                session_token: token,
                expires_at,
                max_age,
            });
        }
    }

    let max_uses: Option<i64> = link.try_get("max_uses").ok().flatten();
    let uses: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM guest_sessions WHERE link_id = ?")
        .bind(&link_id)
        .fetch_one(pool)
        .await
        .unwrap_or(0);
    if max_uses.is_some_and(|max| uses >= max) {
        return Err(GuestError::UsedUp);
    }

    let max_per_ip: Option<i64> = link.try_get("max_per_ip").ok().flatten();
    if let Some(max) = max_per_ip {
        let ip = ip.unwrap_or("");
        // Behind a reverse proxy every guest can arrive as the proxy's loopback
        // address. Counting that shared address would block the second guest,
        // so the per-IP cap only applies when the client address is real.
        let distinguishable = ip
            .parse::<std::net::IpAddr>()
            .is_ok_and(|addr| !addr.is_loopback());
        if distinguishable {
            let same_ip: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM guest_sessions WHERE link_id = ? AND COALESCE(ip, '') = ?",
            )
            .bind(&link_id)
            .bind(ip)
            .fetch_one(pool)
            .await
            .unwrap_or(0);
            if same_ip >= max {
                return Err(GuestError::IpLimit);
            }
        }
    }

    let session_token = new_token();
    let session_id = Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO guest_sessions (id, link_id, token, ip) VALUES (?, ?, ?, ?)")
        .bind(&session_id)
        .bind(&link_id)
        .bind(&session_token)
        .bind(ip)
        .execute(pool)
        .await
        .map_err(|_| GuestError::NotFound)?;
    Ok(Redeem::New {
        session_token,
        expires_at,
        max_age,
    })
}

/// The app shell and its embedded assets a guest page needs to render.
pub fn static_allowed(path: &str) -> bool {
    path == "/"
        || matches!(
            path,
            "/index.html"
                | "/app.js"
                | "/app_bg.wasm"
                | "/app.d.ts"
                | "/app_bg.wasm.d.ts"
                | "/Inter-Regular.ttf"
                | "/Inter-Medium.ttf"
                | "/Inter-SemiBold.ttf"
                | "/favicon.ico"
        )
        || path.starts_with("/snippets/")
}

/// Whether a guest request may reach this method and path. Deliberately an
/// allowlist: anything new in the API is refused until it is added here.
pub fn allows(method: &Method, path: &str) -> bool {
    let Some(rest) = path.strip_prefix("/api/v1/") else {
        return false;
    };
    let rest = rest.trim_end_matches('/');
    let parts: Vec<&str> = rest.split('/').collect();

    if method == Method::GET && rest == "guest" {
        return true;
    }
    if method == Method::GET && matches!(rest, "capabilities" | "version") {
        return true;
    }
    if method == Method::GET && matches!(rest, "items" | "items/latest") {
        return true;
    }
    if method == Method::GET && rest == "player-settings" {
        return true;
    }

    // /api/v1/items/{id}/...
    if let Some(&"items") = parts.first()
        && let Some(id) = parts.get(1)
        && !id.is_empty()
    {
        let tail = parts.get(2..).unwrap_or(&[]);
        if method == Method::GET {
            if tail.is_empty() {
                return true;
            }
            let suffix = tail.join("/");
            if matches!(
                suffix.as_str(),
                "details"
                    | "episodes"
                    | "episode-details"
                    | "poster"
                    | "backdrop"
                    | "logo"
                    | "playback"
                    | "playback-info"
                    | "stream"
                    | "preview"
                    | "master.m3u8"
                    | "tracks"
                    | "subtitles.vtt"
                    | "media-info"
                    | "intro"
                    | "play-queue"
                    | "transcode-status"
            ) {
                return true;
            }
            // HLS segment catch-all: one file name such as seg00001.ts.
            if tail.len() == 1 && !tail[0].contains('.') {
                return true;
            }
            if tail.len() == 1
                && tail[0].rsplit_once('.').is_some_and(|(_, ext)| {
                    matches!(ext, "ts" | "m4s" | "m3u8" | "mp4" | "vtt" | "srt")
                })
            {
                return true;
            }
            return false;
        }
        if method == Method::POST {
            let suffix = tail.join("/");
            return matches!(
                suffix.as_str(),
                "playback-session" | "playback" | "transcode/stop"
            );
        }
        return false;
    }

    // /api/v1/playback/{session}/...
    if let Some(&"playback") = parts.first()
        && parts.len() >= 3
    {
        let suffix = parts[2..].join("/");
        if method == Method::GET
            && (matches!(suffix.as_str(), "master.m3u8" | "status") || parts.len() == 3)
        {
            return true;
        }
        if method == Method::POST && matches!(suffix.as_str(), "position" | "stop") {
            return true;
        }
    }
    false
}

/// Check that the guest may read or play `item_id` under its invite scope.
pub async fn item_allowed(pool: &SqlitePool, ctx: &GuestContext, item_id: &str) -> bool {
    if ctx.scope != "item" {
        return true;
    }
    let Some(scope_item) = ctx.item_id.as_deref() else {
        return false;
    };
    if item_id == scope_item {
        return true;
    }
    // A series invite also covers its episodes.
    sqlx::query_scalar::<_, i64>(
        "SELECT EXISTS(
            SELECT 1 FROM media_items m
            JOIN episodes e ON e.path = m.path
            WHERE m.id = ? AND e.series_id = ?
         )",
    )
    .bind(item_id)
    .bind(scope_item)
    .fetch_one(pool)
    .await
    .ok()
    .unwrap_or(0)
        != 0
}

/// A guest's resume position and watched flag for one item.
pub async fn progress(pool: &SqlitePool, session_id: &str, item_id: &str) -> (f64, bool) {
    let row = sqlx::query(
        "SELECT position_seconds, watched FROM guest_progress WHERE session_id = ? AND item_id = ?",
    )
    .bind(session_id)
    .bind(item_id)
    .fetch_optional(pool)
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

pub async fn set_progress(
    pool: &SqlitePool,
    session_id: &str,
    item_id: &str,
    position_seconds: f64,
    watched: bool,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO guest_progress (session_id, item_id, position_seconds, watched, updated_at)
         VALUES (?, ?, ?, ?, datetime('now'))
         ON CONFLICT(session_id, item_id) DO UPDATE SET
            position_seconds = excluded.position_seconds,
            watched = excluded.watched,
            updated_at = datetime('now')",
    )
    .bind(session_id)
    .bind(item_id)
    .bind(position_seconds)
    .bind(i64::from(watched))
    .execute(pool)
    .await?;
    Ok(())
}

/// Replace the owner's progress in a library listing with the guest's own.
/// The SQL listing joins `playback_state`, which a guest must never see.
pub async fn overlay_progress(pool: &SqlitePool, session_id: &str, items: &mut serde_json::Value) {
    let rows = sqlx::query(
        "SELECT item_id, position_seconds, watched, updated_at
         FROM guest_progress WHERE session_id = ?",
    )
    .bind(session_id)
    .fetch_all(pool)
    .await
    .unwrap_or_default();
    let progress: std::collections::HashMap<String, (f64, bool, String)> = rows
        .iter()
        .map(|r| {
            (
                r.get::<String, _>("item_id"),
                (
                    r.get::<f64, _>("position_seconds"),
                    r.get::<i64, _>("watched") != 0,
                    r.get::<String, _>("updated_at"),
                ),
            )
        })
        .collect();
    let Some(list) = items.as_array_mut() else {
        return;
    };
    for item in list {
        let Some(id) = item.get("id").and_then(|value| value.as_str()) else {
            continue;
        };
        let (position, watched, at) = progress
            .get(id)
            .cloned()
            .unwrap_or_else(|| (0.0, false, String::new()));
        item["resume_seconds"] = serde_json::json!(position);
        item["watched"] = serde_json::json!(watched);
        item["played_at"] = if at.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::json!(at)
        };
    }
}

/// Expiry timestamp as SQLite's UTC `YYYY-MM-DD HH:MM:SS` text.
pub fn expires_at(hours: f64) -> String {
    (Utc::now() + Duration::seconds((hours * 3600.0) as i64))
        .format("%Y-%m-%d %H:%M:%S")
        .to_string()
}
