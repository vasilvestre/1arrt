pub mod infohash;
pub mod nzbget;
pub mod pipeline;

pub mod sabnzbd;

pub mod deluge;

pub mod transmission;

use std::sync::Mutex;

use crate::domain::Error;
use reqwest::header::{COOKIE, SET_COOKIE};
use serde::Deserialize;

/// A qBittorrent Web API capability that may be gated behind a minimum
/// Web API version, mirroring the version checks used by qui.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Capability {
    SetTags,
    SetComment,
    TorrentCreation,
    TorrentExport,
    TrackerEditing,
    TrackerHealth,
    AnnounceFlags,
    FilePriority,
    RenameTorrent,
    RenameFile,
    RenameFolder,
    Subcategories,
    SubcategoriesAlwaysEnabled,
    CategorySavePathNesting,
    CategoryFileNames,
    TorrentTmpPath,
    PathAutocomplete,
    TestEmail,
    SetRssFeedUrl,
    ShareLimitsAction,
    ShareLimitsMode,
    LiveReannounce,
    ListFieldsV5,
    ListCreatedBy,
    PartialCategoryEdit,
    ProcessInfo,
    FreeSpaceAtPath,
    ExportOmitsTrackers,
    TransferAndShare,
    RemoveCategoryToParent,
}

/// Alias types so callers can use whichever name they prefer.
pub type QbitCapability = Capability;
pub type QbittorrentCapability = Capability;
pub type QBitCapability = Capability;

/// Compare two dotted version strings (major.minor.patch). Missing parts
/// default to zero.
fn parse_version_tuple(version: &str) -> (u64, u64, u64) {
    let mut parts = version.trim().split('.');
    let major = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    let minor = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    let patch = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    (major, minor, patch)
}

fn cmp_versions(a: &str, b: &str) -> std::cmp::Ordering {
    parse_version_tuple(a).cmp(&parse_version_tuple(b))
}

/// Return true when `version` satisfies the range for `capability`.
pub fn version_supports(version: &str, capability: Capability) -> bool {
    // (lowest, highest) inclusive bounds, mirroring qui's capabilityVersions.
    let (lowest, highest): (&str, Option<&str>) = match capability {
        Capability::SetTags => ("2.11.4", None),
        Capability::SetComment => ("2.12.1", None),
        Capability::TorrentCreation => ("2.11.2", None),
        Capability::TorrentExport => ("2.8.11", None),
        Capability::TrackerEditing => ("2.2.0", None),
        Capability::TrackerHealth => ("2.11.4", None),
        Capability::AnnounceFlags => ("2.11.7", None),
        Capability::FilePriority => ("2.2.0", None),
        Capability::RenameTorrent => ("2.0.0", None),
        Capability::RenameFile => ("2.4.0", None),
        Capability::RenameFolder => ("2.7.0", None),
        Capability::Subcategories => ("2.9.0", None),
        Capability::SubcategoriesAlwaysEnabled => ("2.15.0", None),
        Capability::CategorySavePathNesting => ("2.10.0", None),
        Capability::CategoryFileNames => ("2.15.4", None),
        Capability::TorrentTmpPath => ("2.8.4", None),
        Capability::PathAutocomplete => ("2.11.2", None),
        Capability::TestEmail => ("2.11.2", None),
        Capability::SetRssFeedUrl => ("2.9.1", None),
        Capability::ShareLimitsAction => ("2.15.1", None),
        Capability::ShareLimitsMode => ("2.16.0", None),
        Capability::LiveReannounce => ("2.10.0", None),
        Capability::ListFieldsV5 => ("2.11.2", None),
        Capability::ListCreatedBy => ("2.15.1", None),
        Capability::PartialCategoryEdit => ("2.16.1", None),
        Capability::RemoveCategoryToParent => ("2.15.0", None),
        Capability::ProcessInfo => ("2.15.1", None),
        Capability::FreeSpaceAtPath => ("2.15.2", None),
        Capability::TransferAndShare => ("2.11.3", None),
        Capability::ExportOmitsTrackers => ("2.9.1", Some("2.9.3")),
    };
    if cmp_versions(version, lowest) == std::cmp::Ordering::Less {
        return false;
    }
    if let Some(h) = highest
        && cmp_versions(version, h) == std::cmp::Ordering::Greater
    {
        return false;
    }
    true
}

/// Convenience: true when `version` >= `required`.
pub fn version_at_least(version: &str, required: &str) -> bool {
    cmp_versions(version, required) != std::cmp::Ordering::Less
}

/// A value that can be checked against the cached qBittorrent version.
#[derive(Debug, Clone)]
pub enum VersionRequirement {
    Capability(Capability),
    Version(String),
}

impl From<Capability> for VersionRequirement {
    fn from(c: Capability) -> Self {
        Self::Capability(c)
    }
}

impl From<&str> for VersionRequirement {
    fn from(s: &str) -> Self {
        Self::Version(s.to_string())
    }
}

impl From<String> for VersionRequirement {
    fn from(s: String) -> Self {
        Self::Version(s)
    }
}

/// State of a torrent as reported by qBittorrent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum QueueState {
    Downloading,
    Seeding,
    Paused,
    Error,
    #[default]
    Unknown,
}

impl QueueState {
    /// Map a raw qBittorrent state string to a queue state.
    pub fn from_qbit_state(state: &str) -> Self {
        match state.to_ascii_lowercase().as_str() {
            "downloading" | "stalleddl" | "metadl" | "forceddl" | "allocating" | "queueddl"
            | "checkingdl" | "checkingresumedata" | "moving" => Self::Downloading,
            "uploading" | "stalledup" | "forcedup" | "queuedup" | "checkingup" => Self::Seeding,
            "pauseddl" | "pausedup" | "stoppeddl" | "stoppedup" => Self::Paused,
            "error" | "missingfiles" => Self::Error,
            _ => Self::Unknown,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Torrent {
    pub hash: String,
    pub name: String,
    pub progress: f64,
    pub state: QueueState,
    pub eta: i64,
    pub size: u64,
    /// Unix timestamp the torrent was added, when the client reports one (0 if unknown).
    pub added_on: i64,
    /// Unix timestamp the torrent finished downloading (0 or negative if not completed).
    pub completion_on: i64,
    /// Seconds spent seeding, when the client reports one.
    pub seeding_time: i64,
    /// Upload/download ratio, when the client reports one.
    pub ratio: f64,
    /// Current download speed in bytes per second, 0 when the client reports none.
    pub dlspeed: u64,
    /// Seeds currently connected, 0 when the client reports none.
    pub seeds: i64,
}

/// A configured instance's live reachability, as reported by its own
/// version and transfer-speed endpoints. Used by the read-only dashboard
/// (`GET /api/v1/download-clients/{name}/health`); never holds credentials.
#[derive(Debug, Clone, serde::Serialize)]
pub struct QbitHealth {
    pub reachable: bool,
    pub app_version: Option<String>,
    pub webapi_version: Option<String>,
    pub dl_speed: u64,
    pub up_speed: u64,
    pub error: Option<String>,
}

/// One torrent as reported by `torrents/info`, with the fields the
/// dashboard's torrent list and tracker-stats aggregation need beyond the
/// shared [`Torrent`] shape (ratio, live speed).
#[derive(Debug, Clone, serde::Serialize)]
pub struct QbitTorrentDetail {
    pub hash: String,
    pub name: String,
    pub state: String,
    pub progress: f64,
    pub ratio: f64,
    pub size: u64,
    pub dlspeed: u64,
    pub upspeed: u64,
}

/// Per-tracker totals aggregated across one instance's torrents.
#[derive(Debug, Clone, serde::Serialize)]
pub struct TrackerStat {
    pub host: String,
    pub torrents: u64,
    pub size: u64,
    pub average_ratio: f64,
}

/// The host part of a tracker announce URL, lowercased, with no scheme,
/// port, or path. Special pseudo-trackers qBittorrent reports for DHT, PeX
/// and LSD (their "url" starts with `**`) have no real host and are
/// filtered out by the caller before this runs.
fn tracker_host(url: &str) -> String {
    let without_scheme = url.split_once("://").map(|(_, rest)| rest).unwrap_or(url);
    let host = without_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or(without_scheme);
    host.split(':').next().unwrap_or(host).to_ascii_lowercase()
}

#[async_trait::async_trait]
pub trait DownloadClient: Send + Sync {
    async fn add(&self, url: &str) -> Result<String, Error>;
    async fn list(&self) -> Result<Vec<Torrent>, Error>;
    async fn remove(&self, hash: &str, delete_files: bool) -> Result<(), Error>;

    async fn webapi_version(&self) -> Result<String, Error> {
        Err(Error::Other(
            "qBittorrent Web API version not available".to_string(),
        ))
    }

    async fn app_version(&self) -> Result<String, Error> {
        Err(Error::Other(
            "qBittorrent version not available".to_string(),
        ))
    }

    fn supports_version(&self, _required: &str) -> bool {
        false
    }

    fn version_known(&self) -> bool {
        false
    }
}

/// qBittorrent Web API v2 client.
///
/// The session cookie is stored after `login` and sent on every request.
/// `add`, `list` and `remove` log in lazily when no session exists.
pub struct QBittorrentClient {
    pub base_url: String,
    pub username: String,
    pub password: String,
    save_path: Option<String>,
    category: Option<String>,
    tags: Option<String>,
    pub client: reqwest::Client,
    session_cookie: Mutex<Option<String>>,
    webapi_version: Mutex<Option<String>>,
}

impl QBittorrentClient {
    pub fn new(
        base_url: impl Into<String>,
        username: impl Into<String>,
        password: impl Into<String>,
    ) -> Self {
        Self {
            base_url: base_url.into(),
            username: username.into(),
            password: password.into(),
            save_path: None,
            category: None,
            tags: None,
            client: reqwest::Client::new(),
            session_cookie: Mutex::new(None),
            webapi_version: Mutex::new(None),
        }
    }

    /// Configure the save path and category used when adding torrents.
    /// Construct a client that already carries its save path and category.
    pub fn with_paths(
        base_url: impl Into<String>,
        username: impl Into<String>,
        password: impl Into<String>,
        save_path: Option<String>,
        category: Option<String>,
        tags: Option<String>,
    ) -> Self {
        Self {
            base_url: base_url.into(),
            username: username.into(),
            password: password.into(),
            save_path,
            category,
            tags,
            client: reqwest::Client::new(),
            session_cookie: Mutex::new(None),
            webapi_version: Mutex::new(None),
        }
    }

    fn endpoint(&self, path: &str) -> String {
        format!("{}/{}", self.base_url.trim_end_matches('/'), path)
    }

    fn session_cookie(&self) -> Option<String> {
        self.session_cookie
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn set_session_cookie(&self, cookie: Option<String>) {
        *self
            .session_cookie
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = cookie;
    }

    /// Log in and store the SID cookie for later requests.
    pub async fn login(&self) -> Result<(), Error> {
        let resp = self
            .client
            .post(self.endpoint("api/v2/auth/login"))
            .form(&[
                ("username", self.username.as_str()),
                ("password", self.password.as_str()),
            ])
            .send()
            .await
            .map_err(|e| Error::Other(format!("qBittorrent login request failed: {e}")))?;

        let status = resp.status();
        let session_cookie = resp
            .headers()
            .get_all(SET_COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .find_map(session_cookie_from_set_cookie);
        let body = resp
            .text()
            .await
            .map_err(|e| Error::Other(format!("qBittorrent login response failed: {e}")))?;

        if !status.is_success() || body.trim().eq_ignore_ascii_case("fails.") {
            return Err(Error::Other(format!(
                "qBittorrent login failed: {status} {}",
                body.trim()
            )));
        }

        let session_cookie = session_cookie.ok_or_else(|| {
            Error::Other("qBittorrent login returned no session cookie".to_string())
        })?;
        self.set_session_cookie(Some(session_cookie));
        Ok(())
    }

    /// Return the session cookie, logging in first when there is none. Used by
    /// the download-client reverse proxy to forward requests.
    pub async fn session_cookie_value(&self) -> Result<String, Error> {
        self.ensure_session().await
    }

    async fn ensure_session(&self) -> Result<String, Error> {
        if let Some(cookie) = self.session_cookie() {
            return Ok(cookie);
        }
        self.login().await?;
        self.session_cookie()
            .ok_or_else(|| Error::Other("qBittorrent session missing after login".to_string()))
    }

    fn unauthorized(&self, action: &str, status: reqwest::StatusCode) -> Error {
        self.set_session_cookie(None);
        Error::Other(format!("qBittorrent {action} failed: {status}"))
    }

    fn cached_webapi_version(&self) -> Option<String> {
        self.webapi_version
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn set_webapi_version(&self, version: Option<String>) {
        *self
            .webapi_version
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = version;
    }

    /// Fetch (and cache) the qBittorrent Web API version.
    pub async fn fetch_webapi_version(&self) -> Result<String, Error> {
        let cookie = self.ensure_session().await?;
        let resp = self
            .client
            .get(self.endpoint("api/v2/app/webapiVersion"))
            .header(COOKIE, cookie.clone())
            .send()
            .await
            .map_err(|e| Error::Other(format!("qBittorrent webapiVersion request failed: {e}")))?;

        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(self.unauthorized("webapiVersion", status));
        }
        if !status.is_success() {
            return Err(Error::Other(format!(
                "qBittorrent webapiVersion failed: {status}"
            )));
        }
        let body = resp
            .text()
            .await
            .map_err(|e| Error::Other(format!("qBittorrent webapiVersion response failed: {e}")))?;
        let version = body.trim().to_string();
        if version.is_empty() {
            return Err(Error::Other(
                "qBittorrent returned empty Web API version".to_string(),
            ));
        }
        self.set_webapi_version(Some(version.clone()));
        Ok(version)
    }

    /// Fetch (and cache) the qBittorrent application version.
    pub async fn fetch_app_version(&self) -> Result<String, Error> {
        let cookie = self.ensure_session().await?;
        let resp = self
            .client
            .get(self.endpoint("api/v2/app/version"))
            .header(COOKIE, cookie.clone())
            .send()
            .await
            .map_err(|e| Error::Other(format!("qBittorrent version request failed: {e}")))?;

        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(self.unauthorized("version", status));
        }
        if !status.is_success() {
            return Err(Error::Other(format!(
                "qBittorrent version failed: {status}"
            )));
        }
        let body = resp
            .text()
            .await
            .map_err(|e| Error::Other(format!("qBittorrent version response failed: {e}")))?;
        let version = body.trim().to_string();
        Ok(version)
    }

    /// Fetch the instance's global transfer speed from `transfer/info`.
    /// Returns `(dl_speed, up_speed)` in bytes per second.
    async fn fetch_transfer_info(&self, cookie: &str) -> Result<(u64, u64), Error> {
        let resp = self
            .client
            .get(self.endpoint("api/v2/transfer/info"))
            .header(COOKIE, cookie.to_string())
            .send()
            .await
            .map_err(|e| Error::Other(format!("qBittorrent transfer/info request failed: {e}")))?;

        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(self.unauthorized("transfer/info", status));
        }
        if !status.is_success() {
            return Err(Error::Other(format!(
                "qBittorrent transfer/info failed: {status}"
            )));
        }
        let raw: RawTransferInfo = resp
            .json()
            .await
            .map_err(|e| Error::Other(format!("qBittorrent transfer/info response failed: {e}")))?;
        Ok((raw.dl_info_speed, raw.up_info_speed))
    }

    /// This instance's live health: reachable or not, version when known, and
    /// current global transfer speed. Never returns an `Err`; an
    /// unreachable instance is reported as `reachable: false` with `error`
    /// set, so the caller can still render a health badge.
    pub async fn health(&self) -> QbitHealth {
        let cookie = match self.ensure_session().await {
            Ok(cookie) => cookie,
            Err(e) => {
                return QbitHealth {
                    reachable: false,
                    app_version: None,
                    webapi_version: None,
                    dl_speed: 0,
                    up_speed: 0,
                    error: Some(e.to_string()),
                };
            }
        };
        let app_version = self.fetch_app_version().await.ok();
        let webapi_version = self.fetch_webapi_version().await.ok();
        match self.fetch_transfer_info(&cookie).await {
            Ok((dl_speed, up_speed)) => QbitHealth {
                reachable: true,
                app_version,
                webapi_version,
                dl_speed,
                up_speed,
                error: None,
            },
            Err(e) => QbitHealth {
                reachable: false,
                app_version,
                webapi_version,
                dl_speed: 0,
                up_speed: 0,
                error: Some(e.to_string()),
            },
        }
    }

    /// The instance's live torrent list with the fields the dashboard needs
    /// beyond the shared [`Torrent`] shape: ratio and current speed.
    pub async fn list_detailed(&self) -> Result<Vec<QbitTorrentDetail>, Error> {
        let cookie = self.ensure_session().await?;
        let resp = self
            .client
            .get(self.endpoint("api/v2/torrents/info"))
            .header(COOKIE, cookie.clone())
            .send()
            .await
            .map_err(|e| Error::Other(format!("qBittorrent list request failed: {e}")))?;

        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(self.unauthorized("list", status));
        }
        if !status.is_success() {
            return Err(Error::Other(format!("qBittorrent list failed: {status}")));
        }
        let raw: Vec<RawTorrent> = resp
            .json()
            .await
            .map_err(|e| Error::Other(format!("qBittorrent list response failed: {e}")))?;
        Ok(raw
            .into_iter()
            .map(|t| QbitTorrentDetail {
                hash: t.hash,
                name: t.name,
                state: t.state,
                progress: t.progress,
                ratio: t.ratio,
                size: t.size,
                dlspeed: t.dlspeed,
                upspeed: t.upspeed,
            })
            .collect())
    }

    /// The trackers qBittorrent has for one torrent. DHT/PeX/LSD
    /// pseudo-trackers (their `url` starts with `**`) are included as-is;
    /// callers that aggregate by host filter them out.
    async fn torrent_trackers(&self, hash: &str) -> Result<Vec<RawTracker>, Error> {
        let cookie = self.ensure_session().await?;
        let resp = self
            .client
            .get(self.endpoint(&format!("api/v2/torrents/trackers?hash={hash}")))
            .header(COOKIE, cookie)
            .send()
            .await
            .map_err(|e| Error::Other(format!("qBittorrent trackers request failed: {e}")))?;

        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(self.unauthorized("trackers", status));
        }
        if !status.is_success() {
            return Err(Error::Other(format!(
                "qBittorrent trackers failed: {status}"
            )));
        }
        resp.json()
            .await
            .map_err(|e| Error::Other(format!("qBittorrent trackers response failed: {e}")))
    }

    /// Per-tracker totals aggregated across this instance's torrents: how
    /// many torrents announce to each tracker host, their combined size,
    /// and their average ratio. One `torrents/info` call plus one
    /// `torrents/trackers` call per torrent; no caching, since a single
    /// pass over a normal torrent count is cheap enough.
    pub async fn tracker_stats(&self) -> Result<Vec<TrackerStat>, Error> {
        let torrents = self.list_detailed().await?;
        let mut by_host: std::collections::BTreeMap<String, (u64, u64, f64)> =
            std::collections::BTreeMap::new();
        for torrent in &torrents {
            let trackers = self.torrent_trackers(&torrent.hash).await?;
            let hosts: std::collections::BTreeSet<String> = trackers
                .iter()
                .filter(|t| !t.url.starts_with("**"))
                .map(|t| tracker_host(&t.url))
                .filter(|h| !h.is_empty())
                .collect();
            for host in hosts {
                let entry = by_host.entry(host).or_insert((0, 0, 0.0));
                entry.0 += 1;
                entry.1 += torrent.size;
                entry.2 += torrent.ratio;
            }
        }
        Ok(by_host
            .into_iter()
            .map(|(host, (torrents, size, ratio_sum))| TrackerStat {
                host,
                torrents,
                size,
                average_ratio: if torrents > 0 {
                    ratio_sum / torrents as f64
                } else {
                    0.0
                },
            })
            .collect())
    }

    /// Refresh cached capabilities by fetching the Web API version.
    pub async fn refresh_capabilities(&self) -> Result<(), Error> {
        self.fetch_webapi_version().await.map(|_| ())
    }

    /// Ensure capabilities are known, fetching if needed.
    pub async fn ensure_capabilities(&self) -> Result<(), Error> {
        if self.cached_webapi_version().is_some() {
            return Ok(());
        }
        self.refresh_capabilities().await
    }

    /// True when a cached Web API version is available.
    pub fn version_known(&self) -> bool {
        self.cached_webapi_version().is_some()
    }

    pub fn webapi_version_cached(&self) -> Option<String> {
        self.cached_webapi_version()
    }

    pub fn cached_webapi_version_string(&self) -> Option<String> {
        self.cached_webapi_version()
    }

    /// Check a capability/version requirement against the cached version.
    pub fn supports(&self, req: impl Into<VersionRequirement>) -> bool {
        let Some(version) = self.cached_webapi_version() else {
            return false;
        };
        match req.into() {
            VersionRequirement::Capability(c) => version_supports(&version, c),
            VersionRequirement::Version(required) => version_at_least(&version, &required),
        }
    }

    pub fn supports_capability(&self, capability: Capability) -> bool {
        self.supports(capability)
    }

    pub fn supports_version(&self, required: &str) -> bool {
        self.supports(required)
    }

    pub fn version_at_least(&self, required: &str) -> bool {
        self.supports(required)
    }

    pub fn is_version_at_least(&self, required: &str) -> bool {
        self.supports(required)
    }

    // Async aliases that fetch first.
    pub async fn webapi_version(&self) -> Result<String, Error> {
        if let Some(v) = self.cached_webapi_version() {
            return Ok(v);
        }
        self.fetch_webapi_version().await
    }

    pub async fn get_webapi_version(&self) -> Result<String, Error> {
        self.webapi_version().await
    }

    pub async fn get_cached_webapi_version(&self) -> Option<String> {
        self.cached_webapi_version()
    }

    pub async fn current_webapi_version(&self) -> Option<String> {
        self.cached_webapi_version()
    }

    pub async fn app_version(&self) -> Result<String, Error> {
        self.fetch_app_version().await
    }

    pub async fn get_app_version(&self) -> Result<String, Error> {
        self.app_version().await
    }

    pub async fn version(&self) -> Result<String, Error> {
        self.app_version().await
    }

    // ---- qBittorrent's own RSS feeds and auto-download rules ----
    //
    // These wrap qBittorrent Web API v2's `rss/*` endpoints: its built-in
    // RSS reader and auto-downloader, unrelated to onerarrt's own generic
    // indexer `rss_feeds` table and release pipeline.

    /// Create an RSS folder (`rss/addFolder`). `path` uses qBittorrent's
    /// `\` separator for nesting, e.g. `"Shows\\Anime"`.
    pub async fn rss_add_folder(&self, path: &str) -> Result<(), Error> {
        let cookie = self.ensure_session().await?;
        let resp = self
            .client
            .post(self.endpoint("api/v2/rss/addFolder"))
            .header(COOKIE, cookie)
            .form(&[("path", path)])
            .send()
            .await
            .map_err(|e| Error::Other(format!("qBittorrent rss/addFolder request failed: {e}")))?;
        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(self.unauthorized("rss/addFolder", status));
        }
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(Error::Other(format!(
                "qBittorrent rss/addFolder failed: {status} {body}"
            )));
        }
        Ok(())
    }

    /// Add an RSS feed (`rss/addFeed`). `path` places it inside an existing
    /// folder, in the same `\`-separated notation as [`Self::rss_add_folder`];
    /// omit it to add the feed at the top level.
    pub async fn rss_add_feed(&self, url: &str, path: Option<&str>) -> Result<(), Error> {
        let cookie = self.ensure_session().await?;
        let mut form: Vec<(&str, &str)> = vec![("url", url)];
        if let Some(p) = path {
            form.push(("path", p));
        }
        let resp = self
            .client
            .post(self.endpoint("api/v2/rss/addFeed"))
            .header(COOKIE, cookie)
            .form(&form)
            .send()
            .await
            .map_err(|e| Error::Other(format!("qBittorrent rss/addFeed request failed: {e}")))?;
        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(self.unauthorized("rss/addFeed", status));
        }
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(Error::Other(format!(
                "qBittorrent rss/addFeed failed: {status} {body}"
            )));
        }
        Ok(())
    }

    /// Remove an RSS feed or folder (`rss/removeItem`). `path` is the full
    /// item path as returned by [`Self::rss_items`].
    pub async fn rss_remove_item(&self, path: &str) -> Result<(), Error> {
        let cookie = self.ensure_session().await?;
        let resp = self
            .client
            .post(self.endpoint("api/v2/rss/removeItem"))
            .header(COOKIE, cookie)
            .form(&[("path", path)])
            .send()
            .await
            .map_err(|e| Error::Other(format!("qBittorrent rss/removeItem request failed: {e}")))?;
        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(self.unauthorized("rss/removeItem", status));
        }
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(Error::Other(format!(
                "qBittorrent rss/removeItem failed: {status} {body}"
            )));
        }
        Ok(())
    }

    /// List RSS feeds (`rss/items`), flattened out of qBittorrent's nested
    /// folder tree into one entry per feed.
    pub async fn rss_items(&self) -> Result<Vec<RssFeed>, Error> {
        let cookie = self.ensure_session().await?;
        let resp = self
            .client
            .get(self.endpoint("api/v2/rss/items"))
            .header(COOKIE, cookie)
            .send()
            .await
            .map_err(|e| Error::Other(format!("qBittorrent rss/items request failed: {e}")))?;
        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(self.unauthorized("rss/items", status));
        }
        if !status.is_success() {
            return Err(Error::Other(format!(
                "qBittorrent rss/items failed: {status}"
            )));
        }
        let tree: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| Error::Other(format!("qBittorrent rss/items response failed: {e}")))?;
        let mut feeds = Vec::new();
        flatten_rss_tree(&tree, "", &mut feeds);
        Ok(feeds)
    }

    /// Set (create or replace) an auto-download rule (`rss/setRule`).
    pub async fn rss_set_rule(&self, name: &str, rule: &RssRule) -> Result<(), Error> {
        let cookie = self.ensure_session().await?;
        let rule_def = serde_json::to_string(rule)
            .map_err(|e| Error::Other(format!("qBittorrent rss rule serialization failed: {e}")))?;
        let resp = self
            .client
            .post(self.endpoint("api/v2/rss/setRule"))
            .header(COOKIE, cookie)
            .form(&[("ruleName", name), ("ruleDef", rule_def.as_str())])
            .send()
            .await
            .map_err(|e| Error::Other(format!("qBittorrent rss/setRule request failed: {e}")))?;
        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(self.unauthorized("rss/setRule", status));
        }
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(Error::Other(format!(
                "qBittorrent rss/setRule failed: {status} {body}"
            )));
        }
        Ok(())
    }

    /// List auto-download rules (`rss/rules`).
    pub async fn rss_rules(&self) -> Result<Vec<(String, RssRule)>, Error> {
        let cookie = self.ensure_session().await?;
        let resp = self
            .client
            .get(self.endpoint("api/v2/rss/rules"))
            .header(COOKIE, cookie)
            .send()
            .await
            .map_err(|e| Error::Other(format!("qBittorrent rss/rules request failed: {e}")))?;
        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(self.unauthorized("rss/rules", status));
        }
        if !status.is_success() {
            return Err(Error::Other(format!(
                "qBittorrent rss/rules failed: {status}"
            )));
        }
        let map: std::collections::BTreeMap<String, RssRule> = resp
            .json()
            .await
            .map_err(|e| Error::Other(format!("qBittorrent rss/rules response failed: {e}")))?;
        Ok(map.into_iter().collect())
    }

    /// Remove an auto-download rule (`rss/removeRule`).
    pub async fn rss_remove_rule(&self, name: &str) -> Result<(), Error> {
        let cookie = self.ensure_session().await?;
        let resp = self
            .client
            .post(self.endpoint("api/v2/rss/removeRule"))
            .header(COOKIE, cookie)
            .form(&[("ruleName", name)])
            .send()
            .await
            .map_err(|e| Error::Other(format!("qBittorrent rss/removeRule request failed: {e}")))?;
        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(self.unauthorized("rss/removeRule", status));
        }
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(Error::Other(format!(
                "qBittorrent rss/removeRule failed: {status} {body}"
            )));
        }
        Ok(())
    }

    /// Pause a torrent by hash, used by torrent-lifecycle rules.
    pub async fn pause(&self, hash: &str) -> Result<(), Error> {
        let cookie = self.ensure_session().await?;
        let resp = self
            .client
            .post(self.endpoint("api/v2/torrents/pause"))
            .header(COOKIE, cookie.clone())
            .form(&[("hashes", hash)])
            .send()
            .await
            .map_err(|e| Error::Other(format!("qBittorrent pause request failed: {e}")))?;

        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(self.unauthorized("pause", status));
        }
        if !status.is_success() {
            return Err(Error::Other(format!("qBittorrent pause failed: {status}")));
        }
        Ok(())
    }

    /// Resume a paused torrent by hash.
    pub async fn resume(&self, hash: &str) -> Result<(), Error> {
        let cookie = self.ensure_session().await?;
        let resp = self
            .client
            .post(self.endpoint("api/v2/torrents/resume"))
            .header(COOKIE, cookie.clone())
            .form(&[("hashes", hash)])
            .send()
            .await
            .map_err(|e| Error::Other(format!("qBittorrent resume request failed: {e}")))?;

        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(self.unauthorized("resume", status));
        }
        if !status.is_success() {
            return Err(Error::Other(format!("qBittorrent resume failed: {status}")));
        }
        Ok(())
    }

    /// Add a tag to a torrent by hash, used by torrent-lifecycle rules.
    pub async fn add_tag(&self, hash: &str, tag: &str) -> Result<(), Error> {
        let cookie = self.ensure_session().await?;
        let resp = self
            .client
            .post(self.endpoint("api/v2/torrents/addTags"))
            .header(COOKIE, cookie.clone())
            .form(&[("hashes", hash), ("tags", tag)])
            .send()
            .await
            .map_err(|e| Error::Other(format!("qBittorrent addTags request failed: {e}")))?;

        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(self.unauthorized("addTags", status));
        }
        if !status.is_success() {
            return Err(Error::Other(format!(
                "qBittorrent addTags failed: {status}"
            )));
        }
        Ok(())
    }
}

/// One feed out of qBittorrent's RSS folder tree, flattened by
/// [`QBittorrentClient::rss_items`].
#[derive(Debug, Clone, serde::Serialize, Default)]
pub struct RssFeed {
    /// Full item path, `\`-separated (qBittorrent's own notation).
    pub path: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub last_build_date: Option<String>,
    #[serde(default)]
    pub is_loading: bool,
    #[serde(default)]
    pub has_error: bool,
}

/// Walk qBittorrent's `rss/items` response: an object tree where a feed
/// has a `"url"` key and a folder is a plain nested object.
fn flatten_rss_tree(node: &serde_json::Value, prefix: &str, out: &mut Vec<RssFeed>) {
    let Some(map) = node.as_object() else {
        return;
    };
    for (name, value) in map {
        let item_path = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}\\{name}")
        };
        if value.get("url").and_then(|u| u.as_str()).is_some() {
            out.push(RssFeed {
                path: item_path,
                url: value
                    .get("url")
                    .and_then(|u| u.as_str())
                    .map(str::to_string),
                title: value
                    .get("title")
                    .and_then(|t| t.as_str())
                    .map(str::to_string),
                last_build_date: value
                    .get("lastBuildDate")
                    .and_then(|t| t.as_str())
                    .map(str::to_string),
                is_loading: value
                    .get("isLoading")
                    .and_then(|b| b.as_bool())
                    .unwrap_or(false),
                has_error: value
                    .get("hasError")
                    .and_then(|b| b.as_bool())
                    .unwrap_or(false),
            });
        } else {
            flatten_rss_tree(value, &item_path, out);
        }
    }
}

/// An auto-download rule, matching qBittorrent's `rss/setRule` /
/// `rss/rules` JSON shape.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RssRule {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub must_contain: String,
    #[serde(default)]
    pub must_not_contain: String,
    #[serde(default)]
    pub use_regex: bool,
    #[serde(default)]
    pub episode_filter: String,
    #[serde(default)]
    pub smart_filter: bool,
    #[serde(default)]
    pub previously_matched_episodes: Vec<String>,
    #[serde(default)]
    pub affected_feeds: Vec<String>,
    #[serde(default)]
    pub ignore_days: i64,
    #[serde(default)]
    pub last_match: String,
    #[serde(default)]
    pub add_paused: Option<bool>,
    #[serde(default)]
    pub assigned_category: String,
    #[serde(default)]
    pub save_path: String,
    #[serde(default)]
    pub torrent_content_layout: Option<String>,
}

fn default_true() -> bool {
    true
}

#[async_trait::async_trait]
impl DownloadClient for QBittorrentClient {
    async fn add(&self, url: &str) -> Result<String, Error> {
        let cookie = self.ensure_session().await?;
        let mut form: Vec<(String, String)> = vec![("urls".to_string(), url.to_string())];
        if let Some(p) = &self.save_path {
            form.push(("savepath".to_string(), p.clone()));
        }
        if let Some(c) = &self.category {
            form.push(("category".to_string(), c.clone()));
        }
        if let Some(t) = &self.tags {
            form.push(("tags".to_string(), t.clone()));
        }
        let resp = self
            .client
            .post(self.endpoint("api/v2/torrents/add"))
            .header(COOKIE, cookie.clone())
            .form(&form)
            .send()
            .await
            .map_err(|e| Error::Other(format!("qBittorrent add request failed: {e}")))?;

        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(self.unauthorized("add", status));
        }
        let body = resp
            .text()
            .await
            .map_err(|e| Error::Other(format!("qBittorrent add response failed: {e}")))?;
        if !status.is_success() || body.trim().eq_ignore_ascii_case("fails.") {
            return Err(Error::Other(format!(
                "qBittorrent add failed: {status} {}",
                body.trim()
            )));
        }

        // qBittorrent before 5.2 answers "Ok." with no hash; 5.2+ returns JSON.
        Ok(parse_torrent_hash(&body).unwrap_or_default())
    }

    async fn list(&self) -> Result<Vec<Torrent>, Error> {
        let cookie = self.ensure_session().await?;
        let resp = self
            .client
            .get(self.endpoint("api/v2/torrents/info"))
            .header(COOKIE, cookie.clone())
            .send()
            .await
            .map_err(|e| Error::Other(format!("qBittorrent list request failed: {e}")))?;

        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(self.unauthorized("list", status));
        }
        if !status.is_success() {
            return Err(Error::Other(format!("qBittorrent list failed: {status}")));
        }

        let raw: Vec<RawTorrent> = resp
            .json()
            .await
            .map_err(|e| Error::Other(format!("qBittorrent list response failed: {e}")))?;

        Ok(raw
            .into_iter()
            .map(|torrent| Torrent {
                hash: torrent.hash,
                name: torrent.name,
                progress: torrent.progress,
                state: QueueState::from_qbit_state(&torrent.state),
                eta: torrent.eta,
                size: torrent.size,
                added_on: torrent.added_on,
                completion_on: torrent.completion_on,
                seeding_time: torrent.seeding_time,
                ratio: torrent.ratio,
                dlspeed: torrent.dlspeed,
                seeds: if torrent.num_complete > 0 {
                    torrent.num_complete
                } else {
                    torrent.num_seeds
                },
            })
            .collect())
    }

    async fn remove(&self, hash: &str, delete_files: bool) -> Result<(), Error> {
        let cookie = self.ensure_session().await?;
        let resp = self
            .client
            .post(self.endpoint("api/v2/torrents/delete"))
            .header(COOKIE, cookie.clone())
            .form(&[
                ("hashes", hash),
                ("deleteFiles", if delete_files { "true" } else { "false" }),
            ])
            .send()
            .await
            .map_err(|e| Error::Other(format!("qBittorrent remove request failed: {e}")))?;

        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(self.unauthorized("remove", status));
        }
        if !status.is_success() {
            return Err(Error::Other(format!("qBittorrent remove failed: {status}")));
        }
        Ok(())
    }

    async fn webapi_version(&self) -> Result<String, Error> {
        QBittorrentClient::webapi_version(self).await
    }

    async fn app_version(&self) -> Result<String, Error> {
        QBittorrentClient::app_version(self).await
    }

    fn supports_version(&self, required: &str) -> bool {
        self.supports(required)
    }

    fn version_known(&self) -> bool {
        self.version_known()
    }
}

#[derive(Debug, Deserialize)]
struct RawTorrent {
    #[serde(default)]
    hash: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    progress: f64,
    #[serde(default)]
    state: String,
    #[serde(default)]
    eta: i64,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    added_on: i64,
    #[serde(default)]
    completion_on: i64,
    #[serde(default)]
    seeding_time: i64,
    #[serde(default)]
    ratio: f64,
    #[serde(default)]
    dlspeed: u64,
    #[serde(default)]
    upspeed: u64,
    #[serde(default)]
    num_seeds: i64,
    /// Seeds known in the swarm; the connected count is 0 on a finished torrent.
    #[serde(default)]
    num_complete: i64,
}

#[derive(Debug, Deserialize)]
struct RawTransferInfo {
    #[serde(default)]
    dl_info_speed: u64,
    #[serde(default)]
    up_info_speed: u64,
}

#[derive(Debug, Deserialize)]
struct RawTracker {
    #[serde(default)]
    url: String,
}

fn session_cookie_from_set_cookie(value: &str) -> Option<String> {
    let first = value.split(';').next()?.trim();
    if !first.contains('=') {
        return None;
    }
    let name = first.split('=').next()?.trim();
    if name == "SID" || name.starts_with("QBT_SID") {
        return Some(first.to_string());
    }
    // Fall back to the first cookie if nothing more specific matched.
    Some(first.to_string())
}

fn parse_torrent_hash(body: &str) -> Option<String> {
    // WebAPI 2.14+ (qBittorrent 5.2+) answers JSON with `added_torrent_ids`. It is empty
    // while a URL is still being fetched (HTTP 202); the caller computes the hash then.
    if let Ok(json) = serde_json::from_str::<serde_json::Value>(body) {
        return json["added_torrent_ids"][0]
            .as_str()
            .map(str::to_ascii_lowercase);
    }
    body.split_whitespace()
        .map(|token| token.trim_matches(|c: char| !c.is_ascii_hexdigit()))
        .find(|token| {
            matches!(token.len(), 40 | 64) && token.chars().all(|c| c.is_ascii_hexdigit())
        })
        .map(|token| token.to_ascii_lowercase())
}

#[cfg(test)]
mod add_response_tests {
    use super::parse_torrent_hash;

    #[test]
    fn reads_the_hash_from_old_and_new_add_responses() {
        let hash = "d050434cf9abd94cec3edb2c225c06229d401d7f";
        assert_eq!(parse_torrent_hash("Ok."), None);
        assert_eq!(
            parse_torrent_hash(&format!(
                r#"{{"success_count":1,"pending_count":0,"failure_count":0,"added_torrent_ids":["{}"]}}"#,
                hash.to_uppercase()
            )),
            Some(hash.to_string())
        );
        assert_eq!(
            parse_torrent_hash(
                r#"{"success_count":0,"pending_count":1,"failure_count":0,"added_torrent_ids":[]}"#
            ),
            None
        );
    }
}

#[cfg(test)]
mod tracker_host_tests {
    use super::tracker_host;

    #[test]
    fn strips_scheme_port_and_path() {
        assert_eq!(
            tracker_host("http://tracker.example.com:6969/announce"),
            "tracker.example.com"
        );
        assert_eq!(
            tracker_host("udp://open.tracker.example.org:80"),
            "open.tracker.example.org"
        );
        assert_eq!(tracker_host("https://a.b.c/announce?x=1"), "a.b.c");
    }
}
