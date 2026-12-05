use serde::Deserialize;
use std::path::PathBuf;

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
    pub access: Option<crate::web::access::Settings>,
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
    pub fn all_roots(&self) -> Vec<PathBuf> {
        let mut v = Vec::new();
        if let Some(p) = &self.roots.movies {
            v.push(p.clone());
        }
        if let Some(p) = &self.roots.tv {
            v.push(p.clone());
        }
        if let Some(p) = &self.roots.anime {
            v.push(p.clone());
        }
        if let Some(p) = &self.roots.music {
            v.push(p.clone());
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
            });
        }
    };
    let cfg: Config = toml::from_str(&text)?;
    Ok(cfg)
}

pub mod features;

pub mod ffmpeg;
