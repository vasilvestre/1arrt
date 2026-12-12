//! Server branding shown to Jellyfin-compatible clients: the server name
//! reported from `/System/Info`, an optional slogan, and an optional
//! login-screen disclaimer. Stored as rows in the generic `settings` table
//! (see `migrations/0058_settings.sql`), the same way the TMDB key is: a row
//! here wins over the default, and deleting the row reverts to it.

use sqlx::SqlitePool;

/// `ServerName` reported when no `server_name` setting is stored.
pub const DEFAULT_SERVER_NAME: &str = "onerarrt";

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Branding {
    pub server_name: String,
    #[serde(default)]
    pub server_slogan: Option<String>,
    #[serde(default)]
    pub login_disclaimer: Option<String>,
    /// UI color scheme name (one of `onerarrt_ui::theme::THEMES`); empty or unset
    /// falls back to the default scheme.
    #[serde(default)]
    pub ui_theme: Option<String>,
    /// UI appearance: `"light"` or `"dark"`; empty or unset falls back to dark.
    #[serde(default)]
    pub ui_appearance: Option<String>,
    /// Home layout name (one of `onerarrt_ui::theme::LAYOUTS`); empty or unset falls
    /// back to the default layout.
    #[serde(default)]
    pub ui_layout: Option<String>,
    /// UI mode (one of `onerarrt_ui::theme::MODES`): `"full"` shows Watch and Manage
    /// with a toggle, `"admin"` hides Watch for a server watched through a real
    /// Jellyfin client instead. Empty or unset falls back to `"full"`.
    #[serde(default)]
    pub ui_mode: Option<String>,
    /// UI language code (`en`, `fr`, `es`, `de`). Titles, synopses and episode
    /// descriptions follow it when a viewer has no personal metadata language.
    #[serde(default)]
    pub ui_language: Option<String>,
}

async fn get(pool: &SqlitePool, key: &str) -> Option<String> {
    sqlx::query_scalar::<_, String>("SELECT value FROM settings WHERE key = ?")
        .bind(key)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()
        .filter(|v| !v.is_empty())
}

async fn set(pool: &SqlitePool, key: &str, value: &str) -> Result<(), sqlx::Error> {
    if value.is_empty() {
        sqlx::query("DELETE FROM settings WHERE key = ?")
            .bind(key)
            .execute(pool)
            .await?;
    } else {
        sqlx::query(
            "INSERT INTO settings (key, value, updated_at) VALUES (?, ?, datetime('now'))
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
        )
        .bind(key)
        .bind(value)
        .execute(pool)
        .await?;
    }
    Ok(())
}

/// Load the current branding, falling back to the default server name (and
/// no slogan/disclaimer) without a database or stored settings.
pub async fn load(pool: Option<&SqlitePool>) -> Branding {
    let Some(pool) = pool else {
        return Branding {
            server_name: DEFAULT_SERVER_NAME.to_string(),
            ..Default::default()
        };
    };
    Branding {
        server_name: get(pool, "server_name")
            .await
            .unwrap_or_else(|| DEFAULT_SERVER_NAME.to_string()),
        server_slogan: get(pool, "server_slogan").await,
        login_disclaimer: get(pool, "login_disclaimer").await,
        ui_theme: get(pool, "ui_theme").await,
        ui_appearance: get(pool, "ui_appearance").await,
        ui_layout: get(pool, "ui_layout").await,
        ui_mode: get(pool, "ui_mode").await,
        ui_language: get(pool, "ui_language").await,
    }
}

/// Just the server name, for callers that don't need the rest.
pub async fn server_name(pool: Option<&SqlitePool>) -> String {
    load(pool).await.server_name
}

/// Save the branding. An empty `server_name` reverts to the default; empty
/// slogan/disclaimer clear the setting.
pub async fn save(pool: &SqlitePool, branding: &Branding) -> Result<(), sqlx::Error> {
    set(pool, "server_name", branding.server_name.trim()).await?;
    set(
        pool,
        "server_slogan",
        branding.server_slogan.as_deref().unwrap_or("").trim(),
    )
    .await?;
    set(
        pool,
        "login_disclaimer",
        branding.login_disclaimer.as_deref().unwrap_or("").trim(),
    )
    .await?;
    set(
        pool,
        "ui_theme",
        branding.ui_theme.as_deref().unwrap_or("").trim(),
    )
    .await?;
    set(
        pool,
        "ui_appearance",
        branding.ui_appearance.as_deref().unwrap_or("").trim(),
    )
    .await?;
    set(
        pool,
        "ui_layout",
        branding.ui_layout.as_deref().unwrap_or("").trim(),
    )
    .await?;
    set(
        pool,
        "ui_mode",
        branding.ui_mode.as_deref().unwrap_or("").trim(),
    )
    .await?;
    set(
        pool,
        "ui_language",
        branding.ui_language.as_deref().unwrap_or("").trim(),
    )
    .await?;
    Ok(())
}
