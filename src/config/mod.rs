use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub mod branding;

#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    #[serde(default = "default_bind")]
    pub bind: String,
    #[serde(default)]
    pub roots: Roots,
    #[serde(default)]
    pub database: Database,
    #[serde(default)]
    pub downloads: Downloads,
    #[serde(default)]
    pub completed_downloads: Option<PathBuf>,
    #[serde(default, alias = "ONERARRT_TMDB_API_KEY")]
    pub tmdb_api_key: Option<String>,
    /// Optional mirror of the Remote access settings. The UI (database) wins
    /// once it has saved something; this only seeds a fresh install.
    #[serde(default)]
    pub access: Option<AccessSettings>,
    /// Path prefix when served behind a reverse proxy under a sub-path, such
    /// as `/onerarrt`. The proxy forwards the path unchanged. Empty serves at `/`.
    #[serde(default)]
    pub url_base: String,
}

/// Remote access settings. Also the shape of `[access]` in config.toml.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AccessSettings {
    /// `ip:port` addresses to listen on. Empty means the `bind` setting.
    pub listen: Vec<String>,
    /// CIDRs (or single IPs) allowed to connect. Empty means no IP filter.
    pub allow_ips: Vec<String>,
    /// Proxies whose `X-Forwarded-For` and identity headers are believed.
    /// Loopback is always trusted.
    pub trusted_proxies: Vec<String>,
    pub basic_user: Option<String>,
    /// Argon2 hash of the basic auth password. Never sent to the UI.
    #[serde(alias = "basic_password_hash")]
    pub basic_hash: Option<String>,
    /// Also require basic auth on Jellyfin-compatible routes (breaks clients).
    pub basic_jellyfin: bool,
    /// Overrides the top-level `url_base` once saved from the UI. The path
    /// prefix is read once, when [`mount`](crate::web::mount) wraps the
    /// router at startup, so a change here needs a restart to take effect
    /// (like `config.toml`'s `url_base`; unlike `listen`, which rebinds live).
    #[serde(default)]
    pub base_url: String,
    /// Whether this instance is reachable from outside the LAN.
    // ponytail: informational only. There is no bind-address or network gate
    // tied to this flag; "listen" already controls what interfaces are
    // actually bound. This exists so the UI and remote clients can show a
    // "remote access is on/off" state without the user also having to infer
    // it from `listen`/`allow_ips`. Flip it without expecting it to open or
    // close anything by itself.
    #[serde(default)]
    pub enable_remote_access: bool,
}

const LOCAL: &str = "127.0.0.1:8096";

impl AccessSettings {
    pub fn local() -> Self {
        Self {
            listen: vec![LOCAL.to_string()],
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Downloads {
    pub qbittorrent: Option<QbittorrentConfig>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct QbittorrentConfig {
    #[serde(default = "default_qbit_url")]
    pub url: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub save_path: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default, alias = "ONERARRT_TMDB_API_KEY")]
    pub tmdb_api_key: Option<String>,
}

fn default_qbit_url() -> String {
    "http://127.0.0.1:8080".to_string()
}

#[derive(Debug, Clone, Default, Deserialize, serde::Serialize)]
pub struct Roots {
    pub movies: Option<PathBuf>,
    pub tv: Option<PathBuf>,
    pub anime: Option<PathBuf>,
    pub music: Option<PathBuf>,
    pub trash: Option<PathBuf>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Database {
    #[serde(default = "default_db_path")]
    pub path: PathBuf,
}

impl Default for Database {
    fn default() -> Self {
        Self {
            path: default_db_path(),
        }
    }
}

fn default_bind() -> String {
    "127.0.0.1:8096".to_string()
}

fn default_db_path() -> PathBuf {
    PathBuf::from("onerarrt.db")
}

impl Config {
    /// Each configured root with the kind it holds. The folder name itself can be
    /// anything (a user's own language, say); only this mapping says what it is.
    pub fn all_roots(&self) -> Vec<(crate::domain::MediaKind, PathBuf)> {
        use crate::domain::MediaKind;
        let mut v = Vec::new();
        if let Some(p) = &self.roots.movies {
            v.push((MediaKind::Movie, p.clone()));
        }
        if let Some(p) = &self.roots.tv {
            v.push((MediaKind::Series, p.clone()));
        }
        if let Some(p) = &self.roots.anime {
            v.push((MediaKind::Anime, p.clone()));
        }
        if let Some(p) = &self.roots.music {
            v.push((MediaKind::Music, p.clone()));
        }
        v
    }
}

pub fn load(path: Option<&str>) -> anyhow::Result<Config> {
    let p = path.unwrap_or("config.toml");
    let text = match std::fs::read_to_string(p) {
        Ok(t) => t,
        Err(_) => {
            return Ok(Config {
                bind: default_bind(),
                roots: Roots::default(),
                database: Database::default(),
                downloads: Downloads::default(),
                completed_downloads: None,
                tmdb_api_key: None,
                access: None,
                url_base: String::new(),
            });
        }
    };
    let mut cfg: Config = toml::from_str(&text)?;
    cfg.url_base = normalize_url_base(&cfg.url_base);
    Ok(cfg)
}

/// `onerarrt/`, `/onerarrt` and ` /onerarrt/ ` all become `/onerarrt`; blank or `/` becomes empty.
pub fn normalize_url_base(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('/');
    if trimmed.is_empty() {
        String::new()
    } else {
        format!("/{trimmed}")
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn url_base_is_normalized() {
        for (raw, want) in [
            ("", ""),
            ("/", ""),
            ("onerarrt/", "/onerarrt"),
            (" /a/b/ ", "/a/b"),
        ] {
            assert_eq!(super::normalize_url_base(raw), want);
        }
    }
}
