//! Import state exported by Sonarr, Radarr, Prowlarr and Jellyfin, including the
//! credentials they hold (indexer and download client keys, the TMDB key).
//!
//! The importers read JSON exports or the legacy SQLite database in read-only
//! mode, then write our own tables inside one transaction. They never modify
//! the legacy application's data.

use crate::domain::Error;
use crate::domain::MediaItem;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::{Row, Sqlite, SqlitePool, Transaction};
use std::collections::{BTreeSet, HashMap};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegacyKind {
    Sonarr,
    Radarr,
    Prowlarr,
    Jellyfin,
}

impl LegacyKind {
    fn label(self) -> &'static str {
        match self {
            Self::Sonarr => "Sonarr",
            Self::Radarr => "Radarr",
            Self::Prowlarr => "Prowlarr",
            Self::Jellyfin => "Jellyfin",
        }
    }

    fn media_kind(self) -> Option<&'static str> {
        match self {
            Self::Sonarr => Some("Series"),
            Self::Radarr => Some("Movie"),
            Self::Prowlarr | Self::Jellyfin => None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportSummary {
    pub items: usize,
    pub indexers: usize,
    pub profiles: usize,
    pub custom_formats: usize,
    pub users: usize,
    pub watched: usize,
    pub download_clients: usize,
    pub root_folders: usize,
    /// Settings rows written, such as the TMDB key.
    pub settings: usize,
    /// Legacy rows that could not be imported (for example an indexer with no base URL).
    pub skipped: usize,
}

/// Import a legacy JSON export or SQLite database into the catalog.
pub async fn import(
    pool: &SqlitePool,
    kind: LegacyKind,
    file: &Path,
) -> Result<ImportSummary, Error> {
    let mut tx = pool.begin().await.map_err(db_error)?;
    let summary = if kind == LegacyKind::Jellyfin && has_extension(file, &["xml"]) {
        import_jellyfin_plugin_xml(&mut tx, file).await?
    } else if is_sqlite(file) {
        import_sqlite(&mut tx, kind, file).await?
    } else {
        import_json(&mut tx, kind, file).await?
    };
    tx.commit().await.map_err(db_error)?;
    Ok(summary)
}

fn has_extension(file: &Path, extensions: &[&str]) -> bool {
    file.extension()
        .and_then(|value| value.to_str())
        .is_some_and(|value| extensions.iter().any(|e| value.eq_ignore_ascii_case(e)))
}

fn is_sqlite(file: &Path) -> bool {
    if has_extension(file, &["db", "sqlite", "sqlite3"]) {
        return true;
    }
    let mut head = [0u8; 16];
    std::fs::File::open(file)
        .and_then(|mut handle| std::io::Read::read_exact(&mut handle, &mut head))
        .map(|_| &head == b"SQLite format 3\0")
        .unwrap_or(false)
}

async fn import_json(
    tx: &mut Transaction<'_, Sqlite>,
    kind: LegacyKind,
    file: &Path,
) -> Result<ImportSummary, Error> {
    let body = std::fs::read_to_string(file)?;
    let value: serde_json::Value =
        serde_json::from_str(&body).map_err(|e| Error::Other(format!("invalid JSON: {e}")))?;
    let entries = value
        .as_array()
        .cloned()
        .or_else(|| value["records"].as_array().cloned())
        .unwrap_or_default();

    let mut summary = ImportSummary::default();
    match kind {
        LegacyKind::Sonarr | LegacyKind::Radarr => {
            for entry in &entries {
                let title = entry["title"].as_str().unwrap_or("").trim();
                if title.is_empty() {
                    continue;
                }
                let media_kind = kind.media_kind().unwrap_or("Movie");
                let path = entry["path"]
                    .as_str()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("legacy:{}:{title}", media_kind.to_lowercase()));
                insert_item(tx, media_kind, title, entry["year"].as_i64(), &path).await?;
                summary.items += 1;
            }
            summary.profiles += import_json_profiles(tx, kind, &value).await?;
            summary.custom_formats += import_json_custom_formats(tx, &value).await?;
        }
        LegacyKind::Prowlarr => {
            for entry in &entries {
                let name = entry["name"].as_str().unwrap_or("").trim();
                if name.is_empty() {
                    continue;
                }
                let implementation = entry["implementation"]
                    .as_str()
                    .unwrap_or("torznab")
                    .to_ascii_lowercase();
                let indexer_kind = indexer_kind(&implementation);
                let base_url = entry["fields"]
                    .as_array()
                    .and_then(|fields| {
                        fields.iter().find_map(|field| {
                            if field["name"].as_str() == Some("baseUrl") {
                                field["value"].as_str().map(str::to_string)
                            } else {
                                None
                            }
                        })
                    })
                    .or_else(|| entry["url"].as_str().map(str::to_string))
                    .unwrap_or_default();
                if base_url.is_empty() {
                    continue;
                }
                insert_indexer(tx, name, indexer_kind, &base_url, entry["apiKey"].as_str()).await?;
                summary.indexers += 1;
            }
        }
        LegacyKind::Jellyfin => {
            for entry in value["users"].as_array().into_iter().flatten() {
                let name = entry["name"].as_str().unwrap_or("").trim();
                if name.is_empty() {
                    continue;
                }
                let id = entry["id"].as_str().unwrap_or(name);
                insert_user(tx, id, name).await?;
                summary.users += 1;
            }
            for entry in value["userData"].as_array().into_iter().flatten() {
                let path = entry["path"].as_str().unwrap_or("").trim();
                if path.is_empty() {
                    continue;
                }
                let seconds = entry["positionTicks"]
                    .as_f64()
                    .map(|ticks| ticks / 10_000_000.0)
                    .or_else(|| entry["position_seconds"].as_f64())
                    .unwrap_or(0.0);
                let played = entry["played"].as_bool().unwrap_or(false);
                summary.watched += insert_playback_for_path(tx, path, seconds, played).await?;
            }
        }
    }
    Ok(summary)
}

async fn import_sqlite(
    tx: &mut Transaction<'_, Sqlite>,
    kind: LegacyKind,
    file: &Path,
) -> Result<ImportSummary, Error> {
    let legacy = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(SqliteConnectOptions::new().filename(file).read_only(true))
        .await
        .map_err(|e| Error::Other(format!("open legacy database: {e}")))?;

    let mut summary = ImportSummary::default();
    match kind {
        LegacyKind::Sonarr | LegacyKind::Radarr => {
            let (query, kind_label) = if kind == LegacyKind::Sonarr {
                ("SELECT Title, Year, Path FROM Series", "Series")
            } else {
                (
                    "SELECT mm.Title AS Title, mm.Year AS Year, m.Path AS Path
                     FROM Movies m JOIN MovieMetadata mm ON mm.Id = m.MovieMetadataId",
                    "Movie",
                )
            };
            // Older Radarr schemas keep Title on Movies. Fall back when the join
            // is not available.
            let rows = match sqlx::query(query).fetch_all(&legacy).await {
                Ok(rows) => rows,
                Err(_) if kind == LegacyKind::Radarr => {
                    sqlx::query("SELECT Title, Year, Path FROM Movies")
                        .fetch_all(&legacy)
                        .await
                        .map_err(|e| Error::Other(format!("{kind_label} table: {e}")))?
                }
                Err(e) => return Err(Error::Other(format!("{kind_label} table: {e}"))),
            };
            for row in rows {
                let title: String = row.try_get("Title").unwrap_or_default();
                let title = title.trim();
                if title.is_empty() {
                    continue;
                }
                let path: Option<String> = row.try_get("Path").ok();
                let path = path
                    .map(|value| value.trim().to_string())
                    .filter(|value| !value.is_empty())
                    .unwrap_or_else(|| format!("legacy:{}:{title}", kind_label.to_lowercase()));
                insert_item(
                    tx,
                    kind_label,
                    title,
                    row.try_get::<i64, _>("Year").ok(),
                    &path,
                )
                .await?;
                summary.items += 1;
            }
            summary.profiles += import_sqlite_profiles(tx, kind, &legacy).await?;
            summary.custom_formats += import_sqlite_custom_formats(tx, &legacy).await?;
            let (clients, skipped) = import_sqlite_download_clients(tx, kind, &legacy).await?;
            summary.download_clients += clients;
            summary.skipped += skipped;
            summary.root_folders += import_sqlite_root_folder(tx, kind, &legacy).await?;
        }
        LegacyKind::Prowlarr => {
            let rows = sqlx::query("SELECT Name, Implementation, Settings FROM Indexers")
                .fetch_all(&legacy)
                .await
                .map_err(|e| Error::Other(format!("Indexers table: {e}")))?;
            for row in rows {
                let name: String = row.try_get("Name").unwrap_or_default();
                let name = name.trim();
                if name.is_empty() {
                    continue;
                }
                let implementation: String = row.try_get("Implementation").unwrap_or_default();
                let settings: String = row.try_get("Settings").unwrap_or_default();
                let base_url = find_json_string(&settings, "baseUrl").unwrap_or_default();
                if base_url.is_empty() {
                    summary.skipped += 1;
                    continue;
                }
                insert_indexer(
                    tx,
                    name,
                    indexer_kind(&implementation.to_ascii_lowercase()),
                    &base_url,
                    find_json_string(&settings, "apiKey").as_deref(),
                )
                .await?;
                summary.indexers += 1;
            }
        }
        LegacyKind::Jellyfin => {
            if let Ok(rows) = sqlx::query("SELECT Id, Username FROM Users")
                .fetch_all(&legacy)
                .await
            {
                for row in rows {
                    let id: String = row.try_get("Id").unwrap_or_default();
                    let name: String = row.try_get("Username").unwrap_or_default();
                    if id.is_empty() || name.trim().is_empty() {
                        continue;
                    }
                    insert_user(tx, &id, name.trim()).await?;
                    summary.users += 1;
                }
            }
            summary.watched += import_jellyfin_watched(tx, &legacy).await?;
        }
    }
    Ok(summary)
}

async fn import_json_profiles(
    tx: &mut Transaction<'_, Sqlite>,
    kind: LegacyKind,
    value: &serde_json::Value,
) -> Result<usize, Error> {
    let mut written = 0;
    for profile in value["qualityProfiles"].as_array().into_iter().flatten() {
        let name = profile["name"].as_str().unwrap_or("").trim();
        if name.is_empty() {
            continue;
        }
        let mut names = Vec::new();
        collect_qualities(&profile["items"], true, &HashMap::new(), &mut names);
        let profile_name = profile_name(kind, name);
        if let Some(body) = profile_toml(&profile_name, &names) {
            insert_profile(tx, &profile_name, &body).await?;
            written += 1;
        }
    }
    Ok(written)
}

async fn import_json_custom_formats(
    tx: &mut Transaction<'_, Sqlite>,
    value: &serde_json::Value,
) -> Result<usize, Error> {
    let mut written = 0;
    for format in value["customFormats"].as_array().into_iter().flatten() {
        let name = format["name"].as_str().unwrap_or("").trim();
        if name.is_empty() {
            continue;
        }
        insert_custom_format(tx, name, format["score"].as_i64().unwrap_or(0)).await?;
        written += 1;
    }
    Ok(written)
}

async fn import_sqlite_profiles(
    tx: &mut Transaction<'_, Sqlite>,
    kind: LegacyKind,
    legacy: &SqlitePool,
) -> Result<usize, Error> {
    let Ok(rows) = sqlx::query("SELECT Name, Items FROM QualityProfiles")
        .fetch_all(legacy)
        .await
    else {
        return Ok(0);
    };
    let quality_titles = quality_titles(legacy).await;
    let mut written = 0;
    for row in rows {
        let name: String = row.try_get("Name").unwrap_or_default();
        let items: String = row.try_get("Items").unwrap_or_default();
        let mut names = Vec::new();
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&items) {
            collect_qualities(&value, true, &quality_titles, &mut names);
        }
        let profile_name = profile_name(kind, name.trim());
        if let Some(body) = profile_toml(&profile_name, &names) {
            insert_profile(tx, &profile_name, &body).await?;
            written += 1;
        }
    }
    Ok(written)
}

async fn quality_titles(legacy: &SqlitePool) -> HashMap<i64, String> {
    let Ok(rows) = sqlx::query("SELECT Quality, Title FROM QualityDefinitions")
        .fetch_all(legacy)
        .await
    else {
        return HashMap::new();
    };
    rows.iter()
        .filter_map(|row| {
            let id = row.try_get::<i64, _>("Quality").ok()?;
            let title = row.try_get::<String, _>("Title").ok()?;
            Some((id, title))
        })
        .collect()
}

async fn import_sqlite_custom_formats(
    tx: &mut Transaction<'_, Sqlite>,
    legacy: &SqlitePool,
) -> Result<usize, Error> {
    let Ok(rows) = sqlx::query("SELECT Name FROM CustomFormats")
        .fetch_all(legacy)
        .await
    else {
        return Ok(0);
    };
    let mut written = 0;
    for row in rows {
        let name: String = row.try_get("Name").unwrap_or_default();
        if !name.trim().is_empty() {
            insert_custom_format(tx, name.trim(), 0).await?;
            written += 1;
        }
    }
    Ok(written)
}

/// Download clients from Sonarr/Radarr's `DownloadClients`, with their credentials.
/// Returns (imported, skipped); clients of a kind onerarrt has no driver for are skipped.
async fn import_sqlite_download_clients(
    tx: &mut Transaction<'_, Sqlite>,
    kind: LegacyKind,
    legacy: &SqlitePool,
) -> Result<(usize, usize), Error> {
    let Ok(rows) = sqlx::query("SELECT Name, Implementation, Settings FROM DownloadClients")
        .fetch_all(legacy)
        .await
    else {
        return Ok((0, 0));
    };
    let (mut written, mut skipped) = (0, 0);
    for row in rows {
        let name: String = row.try_get("Name").unwrap_or_default();
        let implementation: String = row.try_get("Implementation").unwrap_or_default();
        let settings: String = row.try_get("Settings").unwrap_or_default();
        let settings: serde_json::Value = serde_json::from_str(&settings).unwrap_or_default();
        match download_client(kind, name.trim(), &implementation, &settings) {
            Some(client) => {
                insert_download_client(tx, &client).await?;
                written += 1;
            }
            None => skipped += 1,
        }
    }
    Ok((written, skipped))
}

#[derive(Debug, PartialEq, Eq)]
struct LegacyClient {
    kind: &'static str,
    name: String,
    url: String,
    username: Option<String>,
    password: Option<String>,
    category: Option<String>,
}

fn download_client(
    source: LegacyKind,
    name: &str,
    implementation: &str,
    settings: &serde_json::Value,
) -> Option<LegacyClient> {
    let kind = match implementation.to_ascii_lowercase().as_str() {
        "qbittorrent" => "qbittorrent",
        "transmission" => "transmission",
        "deluge" => "deluge",
        "sabnzbd" => "sabnzbd",
        "nzbget" => "nzbget",
        _ => return None,
    };
    let text = |key: &str| {
        settings[key]
            .as_str()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    let host = text("host")?;
    let scheme = if settings["useSsl"].as_bool().unwrap_or(false) {
        "https"
    } else {
        "http"
    };
    let mut url = match settings["port"].as_i64() {
        Some(port) => format!("{scheme}://{host}:{port}"),
        None => format!("{scheme}://{host}"),
    };
    if let Some(base) = text("urlBase") {
        url.push('/');
        url.push_str(base.trim_matches('/'));
    }
    // SABnzbd authenticates with its API key, which onerarrt keeps in the password field.
    let password = if kind == "sabnzbd" {
        text("apiKey")
    } else {
        text("password")
    };
    let category = match source {
        LegacyKind::Sonarr => text("tvCategory"),
        _ => text("movieCategory"),
    };
    Some(LegacyClient {
        kind,
        name: format!("{}: {name}", source.label()),
        url,
        username: text("username"),
        password,
        category,
    })
}

/// The first Sonarr/Radarr root folder becomes the TV or movie library, unless one is set.
async fn import_sqlite_root_folder(
    tx: &mut Transaction<'_, Sqlite>,
    kind: LegacyKind,
    legacy: &SqlitePool,
) -> Result<usize, Error> {
    let Ok(Some(path)) =
        sqlx::query_scalar::<_, String>("SELECT Path FROM RootFolders ORDER BY Id LIMIT 1")
            .fetch_optional(legacy)
            .await
    else {
        return Ok(0);
    };
    let root = if kind == LegacyKind::Sonarr {
        "tv"
    } else {
        "movies"
    };
    let done = sqlx::query(
        "INSERT INTO library_roots (kind, path, updated_at) VALUES (?, ?, datetime('now'))
         ON CONFLICT(kind) DO NOTHING",
    )
    .bind(root)
    .bind(path.trim_end_matches('/'))
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    Ok(done.rows_affected() as usize)
}

/// Jellyfin's TMDb plugin configuration (`plugins/configurations/Jellyfin.Plugin.Tmdb.xml`).
/// An empty `TmdbApiKey` means Jellyfin uses its built-in key, which is not ours to copy.
async fn import_jellyfin_plugin_xml(
    tx: &mut Transaction<'_, Sqlite>,
    file: &Path,
) -> Result<ImportSummary, Error> {
    let body = std::fs::read_to_string(file)?;
    let mut summary = ImportSummary::default();
    match xml_element(&body, "TmdbApiKey") {
        Some(key) => {
            // Same row Settings > Metadata writes; the server reads it at startup.
            sqlx::query(
                "INSERT INTO settings (key, value, updated_at) VALUES ('tmdb_api_key', ?, datetime('now'))
                 ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=datetime('now')",
            )
            .bind(key)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?;
            summary.settings += 1;
        }
        None => summary.skipped += 1,
    }
    Ok(summary)
}

/// The trimmed text of `<name>…</name>`, if present and not empty.
fn xml_element(body: &str, name: &str) -> Option<String> {
    let start = body.find(&format!("<{name}>"))? + name.len() + 2;
    let end = start + body[start..].find(&format!("</{name}>"))?;
    let value = body[start..end].trim();
    (!value.is_empty()).then(|| value.to_string())
}

async fn import_jellyfin_watched(
    tx: &mut Transaction<'_, Sqlite>,
    legacy: &SqlitePool,
) -> Result<usize, Error> {
    let Ok(rows) = sqlx::query(
        "SELECT i.Path AS path, d.PlaybackPositionTicks AS ticks, d.Played AS played
         FROM UserDatas d
         JOIN TypedBaseItems i ON i.guid = d.ItemId
         WHERE i.Path IS NOT NULL",
    )
    .fetch_all(legacy)
    .await
    else {
        return Ok(0);
    };
    let mut per_item: HashMap<String, (f64, bool)> = HashMap::new();
    for row in rows {
        let path: String = row.try_get("path").unwrap_or_default();
        if path.trim().is_empty() {
            continue;
        }
        let seconds = row
            .try_get::<i64, _>("ticks")
            .map(|ticks| ticks as f64 / 10_000_000.0)
            .unwrap_or(0.0);
        let played = row.try_get::<i64, _>("played").unwrap_or(0) != 0;
        if let Some(item_id) = item_id_for_path(tx, path.trim()).await? {
            let entry = per_item.entry(item_id).or_insert((0.0, false));
            entry.0 = entry.0.max(seconds);
            entry.1 |= played;
        }
    }
    let mut written = 0;
    for (item_id, (seconds, played)) in per_item {
        insert_playback(tx, &item_id, seconds, played).await?;
        written += 1;
    }
    Ok(written)
}

async fn insert_item(
    tx: &mut Transaction<'_, Sqlite>,
    media_kind: &str,
    title: &str,
    year: Option<i64>,
    path: &str,
) -> Result<(), Error> {
    let id = MediaItem::stable_id(path).to_string();
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime, monitor_mode)
         VALUES (?, ?, ?, ?, ?, 0, datetime('now'), 'all')
         ON CONFLICT(path) DO UPDATE SET title=excluded.title, year=excluded.year, kind=excluded.kind",
    )
    .bind(id)
    .bind(media_kind)
    .bind(title)
    .bind(year)
    .bind(path)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    Ok(())
}

async fn insert_indexer(
    tx: &mut Transaction<'_, Sqlite>,
    name: &str,
    kind: &str,
    url: &str,
    api_key: Option<&str>,
) -> Result<(), Error> {
    sqlx::query("DELETE FROM indexers WHERE name = ?")
        .bind(name)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
    sqlx::query(
        "INSERT INTO indexers (name, kind, url, api_key, categories) VALUES (?, ?, ?, ?, '[]')",
    )
    .bind(name)
    .bind(kind)
    .bind(url)
    .bind(api_key)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    Ok(())
}

async fn insert_download_client(
    tx: &mut Transaction<'_, Sqlite>,
    client: &LegacyClient,
) -> Result<(), Error> {
    sqlx::query("DELETE FROM download_clients WHERE name = ?")
        .bind(&client.name)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
    sqlx::query(
        "INSERT INTO download_clients (kind, name, url, username, password, category)
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(client.kind)
    .bind(&client.name)
    .bind(&client.url)
    .bind(&client.username)
    .bind(&client.password)
    .bind(&client.category)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    Ok(())
}

async fn insert_profile(
    tx: &mut Transaction<'_, Sqlite>,
    name: &str,
    body: &str,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO profiles (name, body, updated_at) VALUES (?, ?, datetime('now'))
         ON CONFLICT(name) DO UPDATE SET body=excluded.body, updated_at=datetime('now')",
    )
    .bind(name)
    .bind(body)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    Ok(())
}

async fn insert_custom_format(
    tx: &mut Transaction<'_, Sqlite>,
    name: &str,
    score: i64,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO custom_formats (name, score, updated_at) VALUES (?, ?, datetime('now'))
         ON CONFLICT(name) DO UPDATE SET score=excluded.score, updated_at=datetime('now')",
    )
    .bind(name)
    .bind(score)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    Ok(())
}

async fn insert_user(tx: &mut Transaction<'_, Sqlite>, id: &str, name: &str) -> Result<(), Error> {
    let existing: Option<String> = sqlx::query_scalar("SELECT id FROM users WHERE name = ?")
        .bind(name)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_error)?;
    if let Some(existing_id) = existing {
        // Keep the local account id so its settings and history stay attached.
        sqlx::query(
            "UPDATE users SET auth_source='jellyfin', updated_at=datetime('now') WHERE id = ?",
        )
        .bind(existing_id)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO users (id, name, role, auth_source) VALUES (?, ?, 'user', 'jellyfin')
         ON CONFLICT(id) DO UPDATE SET name=excluded.name, updated_at=datetime('now')",
    )
    .bind(id)
    .bind(name)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    Ok(())
}

async fn insert_playback_for_path(
    tx: &mut Transaction<'_, Sqlite>,
    path: &str,
    seconds: f64,
    played: bool,
) -> Result<usize, Error> {
    match item_id_for_path(tx, path).await? {
        Some(item_id) => {
            insert_playback(tx, &item_id, seconds, played).await?;
            Ok(1)
        }
        None => Ok(0),
    }
}

async fn item_id_for_path(
    tx: &mut Transaction<'_, Sqlite>,
    path: &str,
) -> Result<Option<String>, Error> {
    sqlx::query_scalar::<_, String>(
        "SELECT id FROM media_items WHERE path = ? OR rtrim(path, '/') = rtrim(?, '/') LIMIT 1",
    )
    .bind(path)
    .bind(path)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)
}

async fn insert_playback(
    tx: &mut Transaction<'_, Sqlite>,
    item_id: &str,
    seconds: f64,
    played: bool,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO playback_state (item_id, position_seconds, watched, updated_at)
         VALUES (?, ?, ?, datetime('now'))
         ON CONFLICT(item_id) DO UPDATE SET
           position_seconds=MAX(playback_state.position_seconds, excluded.position_seconds),
           watched=MAX(playback_state.watched, excluded.watched),
           updated_at=datetime('now')",
    )
    .bind(item_id)
    .bind(seconds)
    .bind(i64::from(played))
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    Ok(())
}

fn indexer_kind(implementation: &str) -> &'static str {
    if implementation.contains("newznab") {
        "newznab"
    } else if implementation.contains("prowlarr") {
        "prowlarr"
    } else {
        "torznab"
    }
}

fn find_json_string(body: &str, key: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    find_string(&value, key)
}

fn find_string(value: &serde_json::Value, key: &str) -> Option<String> {
    match value {
        serde_json::Value::Object(map) => {
            for (name, child) in map {
                if name.eq_ignore_ascii_case(key)
                    && let Some(text) = child.as_str()
                {
                    return Some(text.to_string());
                }
                if let Some(found) = find_string(child, key) {
                    return Some(found);
                }
            }
            None
        }
        serde_json::Value::Array(items) => items.iter().find_map(|item| find_string(item, key)),
        _ => None,
    }
}

/// Collect the qualities a Servarr profile allows.
///
/// Items carry a numeric `quality` id (resolved through `QualityDefinitions`),
/// a named group with nested `items`, and an `allowed` flag. A disallowed entry
/// must not be added.
fn collect_qualities(
    value: &serde_json::Value,
    parent_allowed: bool,
    quality_titles: &HashMap<i64, String>,
    out: &mut Vec<String>,
) {
    match value {
        serde_json::Value::Object(object) => {
            let allowed = parent_allowed
                && object
                    .get("allowed")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(true);
            if !allowed {
                return;
            }
            if let Some(name) = object.get("name").and_then(serde_json::Value::as_str) {
                out.push(name.to_string());
            } else if let Some(id) = object.get("quality").and_then(serde_json::Value::as_i64)
                && let Some(title) = quality_titles.get(&id)
            {
                out.push(title.clone());
            }
            if let Some(children) = object.get("items") {
                collect_qualities(children, allowed, quality_titles, out);
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                collect_qualities(item, parent_allowed, quality_titles, out);
            }
        }
        _ => {}
    }
}

fn map_quality(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    if lower.contains("2160") || lower.contains("4k") {
        Some("2160p")
    } else if lower.contains("1080") {
        Some("1080p")
    } else if lower.contains("720") {
        Some("720p")
    } else if lower.contains("576") {
        Some("576p")
    } else if lower.contains("480") || lower.contains("sdtv") || lower.contains("dvd") {
        Some("480p")
    } else {
        None
    }
}

fn quality_rank(quality: &str) -> u8 {
    match quality {
        "480p" => 1,
        "576p" => 2,
        "720p" => 3,
        "1080p" => 4,
        "2160p" => 5,
        _ => 0,
    }
}

/// Keep Sonarr and Radarr profiles distinct when they share a name.
fn profile_name(kind: LegacyKind, name: &str) -> String {
    format!("{}: {name}", kind.label())
}

fn profile_toml(name: &str, qualities: &[String]) -> Option<String> {
    let mut allowed: BTreeSet<&str> = BTreeSet::new();
    for quality in qualities {
        if let Some(mapped) = map_quality(quality) {
            allowed.insert(mapped);
        }
    }
    if allowed.is_empty() {
        return None;
    }
    let mut ordered: Vec<&str> = allowed.into_iter().collect();
    ordered.sort_by_key(|quality| quality_rank(quality));
    let cutoff = ordered.last().copied()?;
    let allowed_list = ordered
        .iter()
        .map(|quality| format!("\"{quality}\""))
        .collect::<Vec<_>>()
        .join(", ");
    Some(format!(
        "name = \"{}\"\ncutoff = \"{cutoff}\"\nupgrade_allowed = true\nallowed = [{allowed_list}]\nlanguages = [\"en\", \"multi\"]\nlanguage_strict = false\n",
        toml_string(name)
    ))
}

fn toml_string(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
        .replace('\t', "\\t")
}

fn db_error(error: sqlx::Error) -> Error {
    Error::Db(error.to_string())
}

/// Count catalog rows after an import.
pub async fn count_items(pool: &SqlitePool) -> Result<i64, Error> {
    sqlx::query_scalar("SELECT COUNT(*) FROM media_items")
        .fetch_one(pool)
        .await
        .map_err(db_error)
}

#[cfg(test)]
mod tests {
    use super::{LegacyKind, download_client, profile_toml, toml_string, xml_element};

    #[test]
    fn maps_servarr_download_clients() {
        let settings = serde_json::json!({
            "host": "qbit", "port": 8080, "useSsl": true, "urlBase": "/qb/",
            "username": "admin", "password": "secret", "tvCategory": "tv-sonarr"
        });
        let client =
            download_client(LegacyKind::Sonarr, "qBittorrent", "QBittorrent", &settings).unwrap();
        assert_eq!(client.name, "Sonarr: qBittorrent");
        assert_eq!(client.url, "https://qbit:8080/qb");
        assert_eq!(client.password.as_deref(), Some("secret"));
        assert_eq!(client.category.as_deref(), Some("tv-sonarr"));
        let sab = serde_json::json!({"host": "sab", "port": 8081, "apiKey": "k"});
        let client = download_client(LegacyKind::Radarr, "SAB", "Sabnzbd", &sab).unwrap();
        assert_eq!(client.password.as_deref(), Some("k"));
        assert!(download_client(LegacyKind::Radarr, "x", "Flood", &settings).is_none());
    }

    #[test]
    fn reads_xml_elements() {
        let xml = "<PluginConfiguration><TmdbApiKey> abc </TmdbApiKey><Empty></Empty></PluginConfiguration>";
        assert_eq!(xml_element(xml, "TmdbApiKey").as_deref(), Some("abc"));
        assert_eq!(xml_element(xml, "Empty"), None);
        assert_eq!(xml_element(xml, "Missing"), None);
    }

    #[test]
    fn builds_profile_from_legacy_quality_names() {
        let qualities = vec![
            "Bluray-1080p".to_string(),
            "WEBDL-720p".to_string(),
            "Unknown".to_string(),
        ];
        let body = profile_toml("HD", &qualities).unwrap();
        assert!(body.contains("allowed = [\"720p\", \"1080p\"]"));
        assert!(body.contains("cutoff = \"1080p\""));
        assert!(profile_toml("Empty", &["Unknown".to_string()]).is_none());
        assert_eq!(toml_string("a\"b"), "a\\\"b");
        assert_eq!(toml_string("line\nbreak"), "line\\nbreak");
    }
}
