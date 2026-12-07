//! Torrent-lifecycle rules: pause, delete, tag or re-limit torrents already in a
//! download client by age, seeding time, completion date or ratio.
//!
//! Distinct from the release-grab `automations` table: those filter releases
//! before grabbing, these act on torrents the client already holds. The server
//! evaluates them every minute from the `arr` background loop, and the manual
//! `POST /api/v1/torrent-rules/{id}/run` endpoint runs the same code.

use super::*;
use crate::download::{DownloadClient, QBittorrentClient, Torrent};

/// Conditions a torrent must meet. Every present condition must hold (AND).
/// An empty object matches nothing, so a rule without conditions is inert.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Conditions {
    /// Torrent was added at least this many days ago.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub older_than_days: Option<i64>,
    /// Torrent finished downloading at least this many days ago.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_before_days: Option<i64>,
    /// Torrent has seeded for at least this many hours.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seeding_time_hours: Option<i64>,
    /// Torrent ratio is at least this value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ratio_at_least: Option<f64>,
}

impl Conditions {
    fn is_empty(&self) -> bool {
        self.older_than_days.is_none()
            && self.completed_before_days.is_none()
            && self.seeding_time_hours.is_none()
            && self.ratio_at_least.is_none()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TorrentRule {
    pub id: i64,
    pub name: String,
    pub conditions: Conditions,
    pub action: String,
    pub action_param: Option<String>,
    pub enabled: bool,
    pub download_client: Option<String>,
}

/// Why a torrent does not match, or `None` when it matches.
fn mismatch(conditions: &Conditions, torrent: &Torrent, now: i64) -> Option<&'static str> {
    if conditions.is_empty() {
        return Some("rule has no conditions");
    }
    if let Some(days) = conditions.older_than_days {
        if torrent.added_on <= 0 || now - torrent.added_on < days * 86_400 {
            return Some("not old enough");
        }
    }
    if let Some(days) = conditions.completed_before_days {
        if torrent.completion_on <= 0 || now - torrent.completion_on < days * 86_400 {
            return Some("not completed long enough ago");
        }
    }
    if let Some(hours) = conditions.seeding_time_hours {
        if torrent.seeding_time < hours * 3_600 {
            return Some("seeding time too short");
        }
    }
    if let Some(min) = conditions.ratio_at_least {
        if torrent.ratio < min {
            return Some("ratio too low");
        }
    }
    None
}

/// Whether `torrent` meets every condition of `rule` at unix time `now`.
pub fn matches(rule: &TorrentRule, torrent: &Torrent, now: i64) -> bool {
    mismatch(&rule.conditions, torrent, now).is_none()
}

/// One action the engine would take, or took when `dry_run` is false.
#[derive(Debug, Clone, Serialize)]
pub struct Applied {
    pub rule: String,
    pub hash: String,
    pub name: String,
    pub action: String,
    pub action_param: Option<String>,
}

/// Evaluate `rules` against `torrents` and apply each match through `client`.
/// With `dry_run`, report the matches without calling the client.
pub async fn apply_rules(
    client: &QBittorrentClient,
    rules: &[TorrentRule],
    torrents: &[Torrent],
    now: i64,
    dry_run: bool,
) -> Vec<Applied> {
    let mut applied = Vec::new();
    for rule in rules.iter().filter(|r| r.enabled) {
        for torrent in torrents {
            if !matches(rule, torrent, now) {
                continue;
            }
            let entry = Applied {
                rule: rule.name.clone(),
                hash: torrent.hash.clone(),
                name: torrent.name.clone(),
                action: rule.action.clone(),
                action_param: rule.action_param.clone(),
            };
            if !dry_run {
                let result = match rule.action.as_str() {
                    "pause" => client.pause(&torrent.hash).await,
                    "delete" => client.remove(&torrent.hash, false).await,
                    "tag" => match &rule.action_param {
                        Some(tag) => client.add_tag(&torrent.hash, tag).await,
                        None => Err(Error::Other("tag rule has no action_param".to_string())),
                    },
                    other => Err(Error::Other(format!("unknown action: {other}"))),
                };
                if let Err(err) = result {
                    tracing::warn!(
                        client = %client.base_url,
                        rule = %rule.name,
                        hash = %torrent.hash,
                        action = %rule.action,
                        "torrent rule action failed: {err}"
                    );
                    continue;
                }
                tracing::info!(
                    client = %client.base_url,
                    rule = %rule.name,
                    hash = %torrent.hash,
                    action = %rule.action,
                    "torrent rule applied"
                );
            }
            applied.push(entry);
        }
    }
    applied
}

/// Load every rule, enabled or not, for the API.
pub async fn load_rules(db: &SqlitePool) -> Result<Vec<TorrentRule>, Error> {
    let rows = sqlx::query(
        "SELECT id, name, conditions, action, action_param, enabled, download_client FROM torrent_rules ORDER BY id",
    )
    .fetch_all(db)
    .await
    .map_err(db_error)?;
    rows.into_iter().map(row_to_rule).collect()
}

fn row_to_rule(row: sqlx::sqlite::SqliteRow) -> Result<TorrentRule, Error> {
    let raw: String = row.try_get("conditions").map_err(db_error)?;
    let conditions = serde_json::from_str(&raw).unwrap_or_default();
    Ok(TorrentRule {
        id: row.try_get("id").map_err(db_error)?,
        name: row.try_get("name").map_err(db_error)?,
        conditions,
        action: row.try_get("action").map_err(db_error)?,
        action_param: row.try_get("action_param").ok().flatten(),
        enabled: row.try_get::<i64, _>("enabled").map_err(db_error)? != 0,
        download_client: row.try_get("download_client").ok().flatten(),
    })
}

/// Build a qBittorrent client from a stored download-client config.
fn client_from_cfg(cfg: &DownloadClientCfg) -> QBittorrentClient {
    QBittorrentClient::with_paths(
        cfg.url.clone(),
        cfg.username.clone().unwrap_or_default(),
        cfg.password.clone().unwrap_or_default(),
        cfg.save_path.clone(),
        cfg.category.clone(),
        cfg.tags.clone(),
    )
}

/// Pick the client a rule targets: its named client, else the first qBittorrent
/// client configured. Returns `None` when no qBittorrent client exists.
fn resolve_client<'a>(
    cfgs: &'a [DownloadClientCfg],
    name: Option<&str>,
) -> Option<&'a DownloadClientCfg> {
    match name {
        Some(name) => cfgs
            .iter()
            .find(|c| c.name == name && c.kind == "qbittorrent"),
        None => cfgs.iter().find(|c| c.kind == "qbittorrent"),
    }
}

/// Run every enabled rule against the configured qBittorrent clients.
///
/// Called once a minute by the `arr` background loop. Each client is listed
/// once, then all rules for it are evaluated against that listing.
pub async fn run_torrent_rules(db: &SqlitePool) -> Result<Vec<Applied>, Error> {
    let rules: Vec<TorrentRule> = load_rules(db)
        .await?
        .into_iter()
        .filter(|r| r.enabled)
        .collect();
    if rules.is_empty() {
        return Ok(Vec::new());
    }
    let cfgs = load_download_clients(db).await?;
    let now = chrono::Utc::now().timestamp();

    // Group rules by the client they resolve to, so each client is listed once.
    let mut by_client: Vec<(String, Vec<TorrentRule>)> = Vec::new();
    for rule in rules {
        let Some(cfg) = resolve_client(&cfgs, rule.download_client.as_deref()) else {
            continue;
        };
        match by_client.iter_mut().find(|(name, _)| *name == cfg.name) {
            Some((_, group)) => group.push(rule),
            None => by_client.push((cfg.name.clone(), vec![rule])),
        }
    }

    let mut applied = Vec::new();
    for (name, client_rules) in by_client {
        let Some(cfg) = cfgs.iter().find(|c| c.name == name) else {
            continue;
        };
        let client = client_from_cfg(cfg);
        let torrents = match client.list().await {
            Ok(t) => t,
            Err(err) => {
                tracing::warn!(client = %name, "torrent rules: list failed: {err}");
                continue;
            }
        };
        applied.extend(apply_rules(&client, &client_rules, &torrents, now, false).await);
    }
    Ok(applied)
}

// ---- HTTP handlers ----

pub(crate) async fn list_torrent_rules(
    State(s): State<AppState>,
) -> Result<Json<Vec<TorrentRule>>, ApiError> {
    Ok(Json(load_rules(db_pool(&s)?).await?))
}

#[derive(Debug, Deserialize)]
pub(crate) struct NewTorrentRule {
    pub name: String,
    #[serde(default)]
    pub conditions: Conditions,
    pub action: String,
    #[serde(default)]
    pub action_param: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub download_client: Option<String>,
}

fn default_true() -> bool {
    true
}

pub(crate) async fn create_torrent_rule(
    State(s): State<AppState>,
    Json(body): Json<NewTorrentRule>,
) -> Result<Json<TorrentRule>, ApiError> {
    if !matches!(body.action.as_str(), "pause" | "delete" | "tag") {
        return Err(ApiError::bad_request(format!(
            "unknown action: {} (expected pause, delete or tag)",
            body.action
        )));
    }
    if body.action == "tag" && body.action_param.as_deref().unwrap_or("").is_empty() {
        return Err(ApiError::bad_request("tag action needs action_param"));
    }
    let conditions = serde_json::to_string(&body.conditions)
        .map_err(|e| ApiError::from(Error::Other(e.to_string())))?;
    let db = db_pool(&s)?;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO torrent_rules (name, conditions, action, action_param, enabled, download_client) VALUES (?, ?, ?, ?, ?, ?) RETURNING id",
    )
    .bind(&body.name)
    .bind(&conditions)
    .bind(&body.action)
    .bind(&body.action_param)
    .bind(body.enabled as i64)
    .bind(&body.download_client)
    .fetch_one(db)
    .await
    .map_err(db_error)?;
    let rule = load_rules(db)
        .await?
        .into_iter()
        .find(|r| r.id == id)
        .ok_or_else(|| ApiError::not_found("rule vanished after insert"))?;
    Ok(Json(rule))
}

pub(crate) async fn delete_torrent_rule(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let result = sqlx::query("DELETE FROM torrent_rules WHERE id = ?")
        .bind(id)
        .execute(db_pool(&s)?)
        .await
        .map_err(db_error)?;
    if result.rows_affected() == 0 {
        return Err(ApiError::not_found(format!("torrent rule {id} not found")));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
pub(crate) struct RunQuery {
    #[serde(default)]
    pub dry_run: bool,
}

pub(crate) async fn run_torrent_rule(
    State(s): State<AppState>,
    Path(id): Path<i64>,
    Query(q): Query<RunQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let db = db_pool(&s)?;
    let rule = load_rules(db)
        .await?
        .into_iter()
        .find(|r| r.id == id)
        .ok_or_else(|| ApiError::not_found(format!("torrent rule {id} not found")))?;
    let cfgs = load_download_clients(db).await?;
    let cfg = resolve_client(&cfgs, rule.download_client.as_deref()).ok_or_else(|| {
        ApiError::bad_request(format!(
            "no qBittorrent download client configured{}",
            rule.download_client
                .as_deref()
                .map(|n| format!(" named {n}"))
                .unwrap_or_default()
        ))
    })?;
    let client = client_from_cfg(cfg);
    let torrents = client.list().await?;
    let now = chrono::Utc::now().timestamp();
    let applied = apply_rules(
        &client,
        std::slice::from_ref(&rule),
        &torrents,
        now,
        q.dry_run,
    )
    .await;
    Ok(Json(json!({
        "dry_run": q.dry_run,
        "matched": applied.len(),
        "actions": applied,
    })))
}
