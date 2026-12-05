//! Remote access: listen addresses, IP allow-list, trusted proxies and basic auth.
//!
//! The UI edits these settings and they live in SQLite (`settings.access`).
//! `[access]` in config.toml only seeds a fresh install and is what "Reset"
//! returns to. Changes apply live: new addresses are bound before old ones are
//! dropped, and a failed bind leaves everything as it was.
//!
//! A client on loopback (no `X-Forwarded-For` from a trusted proxy) always
//! bypasses the allow-list and basic auth, so a bad setting can be fixed from
//! the machine itself.

use crate::auth::{hash_password, verify_password};
use axum::{
    Json, Router,
    extract::{ConnectInfo, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use base64::Engine;
use ipnet::IpNet;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{Row, SqlitePool};
use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use tokio::task::JoinHandle;

const LOCAL: &str = "127.0.0.1:8096";

/// Stored settings. Also the shape of `[access]` in config.toml.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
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
}

impl Settings {
    fn local() -> Self {
        Self {
            listen: vec![LOCAL.to_string()],
            ..Self::default()
        }
    }
}

struct Parsed {
    addrs: Vec<SocketAddr>,
    allow: Vec<IpNet>,
    proxies: Vec<IpNet>,
    basic: Option<(String, String)>,
    basic_jellyfin: bool,
    /// Authorization headers already checked against argon2 (it is slow).
    verified: Mutex<HashSet<String>>,
}

fn net(s: &str) -> Result<IpNet, String> {
    let s = s.trim();
    s.parse::<IpNet>()
        .or_else(|_| s.parse::<IpAddr>().map(IpNet::from))
        .map_err(|_| format!("invalid IP or CIDR: {s}"))
}

fn parse(s: &Settings) -> Result<Parsed, String> {
    let addrs = s
        .listen
        .iter()
        .map(|a| {
            a.trim()
                .parse::<SocketAddr>()
                .map_err(|_| format!("invalid address (want ip:port): {a}"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if addrs.is_empty() {
        return Err("at least one listen address is required".into());
    }
    let basic = match (&s.basic_user, &s.basic_hash) {
        (Some(u), Some(h)) if !u.is_empty() => Some((u.clone(), h.clone())),
        (Some(u), None) if !u.is_empty() => return Err("basic auth needs a password".into()),
        _ => None,
    };
    Ok(Parsed {
        addrs,
        allow: s
            .allow_ips
            .iter()
            .map(|n| net(n))
            .collect::<Result<_, _>>()?,
        proxies: s
            .trusted_proxies
            .iter()
            .map(|n| net(n))
            .collect::<Result<_, _>>()?,
        basic,
        basic_jellyfin: s.basic_jellyfin,
        verified: Mutex::default(),
    })
}

/// UI changes must not open the server to everyone.
fn check_safe(p: &Parsed) -> Result<(), String> {
    let open = p.addrs.iter().any(|a| !a.ip().to_canonical().is_loopback());
    if open && p.allow.is_empty() && p.basic.is_none() {
        return Err(
            "listening beyond localhost needs an IP allow-list or basic auth (or both)".into(),
        );
    }
    Ok(())
}

/// Who the request came from, as resolved by [`middleware`].
#[derive(Debug, Clone, Copy)]
pub struct Client {
    pub ip: Option<IpAddr>,
    /// The direct peer is a trusted proxy, so forwarded identity headers count.
    pub trusted_proxy: bool,
}

struct Current {
    settings: Settings,
    parsed: Arc<Parsed>,
    source: &'static str,
}

pub struct Access {
    pool: SqlitePool,
    seed: Settings,
    seed_source: &'static str,
    cur: RwLock<Current>,
    app: OnceLock<Router>,
    listeners: tokio::sync::Mutex<HashMap<SocketAddr, JoinHandle<()>>>,
}

impl Access {
    /// Loopback only, nothing stored. Used when nobody called [`Access::load`].
    pub fn new(pool: SqlitePool) -> Self {
        Self::with(pool, Settings::local(), "default", None)
    }

    fn with(
        pool: SqlitePool,
        seed: Settings,
        seed_source: &'static str,
        stored: Option<Settings>,
    ) -> Self {
        let (settings, source) = match stored {
            Some(s) => (s, "ui"),
            None => (seed.clone(), seed_source),
        };
        let (settings, parsed) = match parse(&settings) {
            Ok(p) => (settings, p),
            Err(e) => {
                tracing::warn!("invalid access settings ({e}); falling back to localhost");
                let l = Settings::local();
                let p = parse(&l).expect("local settings parse");
                (l, p)
            }
        };
        Self {
            pool,
            seed,
            seed_source,
            cur: RwLock::new(Current {
                settings,
                parsed: Arc::new(parsed),
                source,
            }),
            app: OnceLock::new(),
            listeners: Default::default(),
        }
    }

    /// Database first, then `[access]` / `bind` from config.toml.
    pub async fn load(pool: SqlitePool, cfg: &crate::config::Config) -> Arc<Self> {
        let (mut seed, seed_source) = match &cfg.access {
            Some(s) => (s.clone(), "file"),
            None => (Settings::default(), "default"),
        };
        if seed.listen.is_empty() {
            seed.listen = vec![cfg.bind.clone()];
        }
        let stored = sqlx::query("SELECT value FROM settings WHERE key = 'access'")
            .fetch_optional(&pool)
            .await
            .ok()
            .flatten()
            .and_then(|r| serde_json::from_str(&r.get::<String, _>("value")).ok());
        let me = Self::with(pool, seed, seed_source, stored);
        let p = me.parsed();
        if check_safe(&p).is_err() {
            tracing::warn!(
                "listening beyond localhost with no IP allow-list and no basic auth; \
                 set them in Settings > Remote access"
            );
        }
        Arc::new(me)
    }

    fn parsed(&self) -> Arc<Parsed> {
        self.cur.read().unwrap().parsed.clone()
    }

    /// Bind every configured address and start serving `app` on them.
    pub async fn start(&self, app: Router) -> anyhow::Result<()> {
        let _ = self.app.set(app.clone());
        let mut ls = self.listeners.lock().await;
        for a in self.parsed().addrs.clone() {
            let l = tokio::net::TcpListener::bind(a).await?;
            tracing::info!("listening on {a}");
            ls.insert(a, spawn_serve(l, app.clone()));
        }
        Ok(())
    }

    async fn apply(
        &self,
        new: Settings,
        source: &'static str,
        persist: bool,
    ) -> Result<(), String> {
        let parsed = Arc::new(parse(&new)?);
        if persist {
            check_safe(&parsed)?;
        }
        let mut ls = self.listeners.lock().await;
        // Release listeners that the new settings drop before binding new
        // ones. Moving from 127.0.0.1:8096 to 0.0.0.0:8096 otherwise fails
        // with "address already in use" because the wildcard covers the old
        // socket.
        let removed: Vec<SocketAddr> = ls
            .keys()
            .copied()
            .filter(|a| !parsed.addrs.contains(a))
            .collect();
        for a in &removed {
            if let Some(handle) = ls.remove(a) {
                handle.abort();
                let _ = handle.await;
            }
        }
        let mut fresh = Vec::new();
        if self.app.get().is_some() {
            for a in &parsed.addrs {
                if ls.contains_key(a) {
                    continue;
                }
                match tokio::net::TcpListener::bind(a).await {
                    Ok(l) => fresh.push((*a, l)),
                    Err(error) => {
                        // Put the removed listeners back so a rejected update
                        // leaves the server reachable.
                        drop(fresh);
                        if let Some(app) = self.app.get() {
                            for old in &removed {
                                if let Ok(l) = tokio::net::TcpListener::bind(old).await {
                                    ls.insert(*old, spawn_serve(l, app.clone()));
                                }
                            }
                        }
                        return Err(format!("cannot listen on {a}: {error}"));
                    }
                }
            }
        }
        let query = if persist {
            sqlx::query(
                "INSERT INTO settings (key, value, updated_at) VALUES ('access', ?, datetime('now'))
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = datetime('now')",
            )
            .bind(serde_json::to_string(&new).map_err(|e| e.to_string())?)
        } else {
            sqlx::query("DELETE FROM settings WHERE key = 'access'")
        };
        query.execute(&self.pool).await.map_err(|e| e.to_string())?;
        *self.cur.write().unwrap() = Current {
            settings: new,
            parsed: parsed.clone(),
            source,
        };
        if let Some(app) = self.app.get() {
            for (a, l) in fresh {
                ls.insert(a, spawn_serve(l, app.clone()));
            }
            // ponytail: aborting stops accepting; open keep-alive connections
            // finish, but every request is still checked by the middleware.
            ls.retain(|a, h| {
                let keep = parsed.addrs.contains(a);
                if !keep {
                    h.abort();
                }
                keep
            });
        }
        Ok(())
    }
}

fn spawn_serve(l: tokio::net::TcpListener, app: Router) -> JoinHandle<()> {
    tokio::spawn(async move {
        let _ = axum::serve(l, app.into_make_service_with_connect_info::<SocketAddr>()).await;
    })
}

/// Routes to read and change the settings.
pub fn routes(access: Arc<Access>) -> Router {
    Router::new()
        .route("/api/v1/settings/access", get(show).post(update))
        .route("/api/v1/settings/access/reset", post(reset))
        .with_state(access)
}

async fn view(a: &Access) -> serde_json::Value {
    let c = a.cur.read().unwrap();
    let s = &c.settings;
    let interfaces: Vec<_> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| !i.is_loopback() && i.ip().is_ipv4())
        .map(|i| serde_json::json!({ "name": i.name, "ip": i.ip().to_string() }))
        .collect();
    serde_json::json!({
        "source": c.source,
        "listen": s.listen,
        "allow_ips": s.allow_ips,
        "trusted_proxies": s.trusted_proxies,
        "basic_user": s.basic_user,
        "basic_password_set": s.basic_hash.is_some(),
        "basic_jellyfin": s.basic_jellyfin,
        "interfaces": interfaces,
    })
}

async fn show(State(a): State<Arc<Access>>) -> Json<serde_json::Value> {
    Json(view(&a).await)
}

#[derive(Deserialize)]
struct Update {
    listen: Vec<String>,
    #[serde(default)]
    allow_ips: Vec<String>,
    #[serde(default)]
    trusted_proxies: Vec<String>,
    /// Empty or missing turns basic auth off.
    #[serde(default)]
    basic_user: Option<String>,
    /// Missing keeps the current password.
    #[serde(default)]
    basic_password: Option<String>,
    #[serde(default)]
    basic_jellyfin: bool,
}

type ApiErr = (StatusCode, String);

async fn update(
    State(a): State<Arc<Access>>,
    Json(u): Json<Update>,
) -> Result<Json<serde_json::Value>, ApiErr> {
    let bad = |e: String| (StatusCode::BAD_REQUEST, e);
    let clean = |v: Vec<String>| -> Vec<String> {
        v.into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    };
    let user = u
        .basic_user
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let hash = match (&user, u.basic_password.filter(|p| !p.is_empty())) {
        (None, _) => None,
        (Some(_), Some(pw)) => Some(hash_password(&pw).map_err(&bad)?),
        (Some(_), None) => a.cur.read().unwrap().settings.basic_hash.clone(),
    };
    let new = Settings {
        listen: clean(u.listen),
        allow_ips: clean(u.allow_ips),
        trusted_proxies: clean(u.trusted_proxies),
        basic_user: user,
        basic_hash: hash,
        basic_jellyfin: u.basic_jellyfin,
    };
    let result = a.apply(new, "ui", true).await;
    let outcome = result.as_ref().map(|_| "ok").unwrap_or("rejected");
    crate::api::system::insert_audit(&a.pool, "access.update", None, "ui", outcome).await;
    result.map_err(bad)?;
    Ok(Json(view(&a).await))
}

async fn reset(State(a): State<Arc<Access>>) -> Result<Json<serde_json::Value>, ApiErr> {
    let seed = a.seed.clone();
    let result = a.apply(seed, a.seed_source, false).await;
    crate::api::system::insert_audit(&a.pool, "access.reset", None, "ui", "ok").await;
    result.map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    Ok(Json(view(&a).await))
}

/// Last entry of `X-Forwarded-For`: the one our trusted proxy appended.
// ponytail: single trusted hop; walk the chain if proxies are stacked.
fn forwarded_for(headers: &HeaderMap) -> Option<IpAddr> {
    headers
        .get("x-forwarded-for")?
        .to_str()
        .ok()?
        .rsplit(',')
        .next()?
        .trim()
        .parse()
        .ok()
}

/// Paths that cannot send basic auth: probes, DLNA devices, Jellyfin apps.
fn basic_exempt(path: &str, jellyfin_too: bool) -> bool {
    if matches!(path, "/healthz" | "/readyz") || path.starts_with("/dlna/") {
        return true;
    }
    if jellyfin_too {
        return false;
    }
    // Jellyfin routes are PascalCase (/Items, /System, ...) plus /socket and /emby.
    let seg = path.trim_start_matches('/').split('/').next().unwrap_or("");
    seg.starts_with(|c: char| c.is_ascii_uppercase())
        || seg.eq_ignore_ascii_case("socket")
        || seg.eq_ignore_ascii_case("emby")
}

async fn basic_ok(p: &Parsed, headers: &HeaderMap) -> bool {
    let Some((user, hash)) = p.basic.clone() else {
        return true;
    };
    let Some(h) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    else {
        return false;
    };
    let Some(b64) = h
        .strip_prefix("Basic ")
        .or_else(|| h.strip_prefix("basic "))
    else {
        return false;
    };
    let key = base64::engine::general_purpose::STANDARD.encode(Sha256::digest(h.as_bytes()));
    if p.verified.lock().unwrap().contains(&key) {
        return true;
    }
    let Ok(raw) = base64::engine::general_purpose::STANDARD.decode(b64.trim()) else {
        return false;
    };
    let Ok(raw) = String::from_utf8(raw) else {
        return false;
    };
    let Some((u, pw)) = raw.split_once(':') else {
        return false;
    };
    if u != user {
        return false;
    }
    let pw = pw.to_string();
    let ok = tokio::task::spawn_blocking(move || verify_password(&pw, &hash))
        .await
        .unwrap_or(false);
    if ok {
        p.verified.lock().unwrap().insert(key);
    }
    ok
}

/// Outermost layer: resolve the client, apply the allow-list, then basic auth.
pub async fn middleware(State(a): State<Arc<Access>>, mut req: Request, next: Next) -> Response {
    let p = a.parsed();
    let peer = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip().to_canonical());
    // No ConnectInfo means an in-process call (tests): treat as local.
    let trusted =
        peer.is_none_or(|ip| ip.is_loopback() || p.proxies.iter().any(|n| n.contains(&ip)));
    let ip = if trusted {
        forwarded_for(req.headers())
            .map(|i| i.to_canonical())
            .or(peer)
    } else {
        peer
    };
    req.extensions_mut().insert(Client {
        ip,
        trusted_proxy: trusted,
    });
    let local = ip.is_none_or(|i| i.is_loopback());
    if !local {
        let ip = ip.expect("non-local has an ip");
        if !p.allow.is_empty() && !p.allow.iter().any(|n| n.contains(&ip)) {
            return (StatusCode::FORBIDDEN, "IP not allowed").into_response();
        }
        if p.basic.is_some()
            && !basic_exempt(req.uri().path(), p.basic_jellyfin)
            && !basic_ok(&p, req.headers()).await
        {
            let mut r = (StatusCode::UNAUTHORIZED, "authentication required").into_response();
            r.headers_mut().insert(
                header::WWW_AUTHENTICATE,
                HeaderValue::from_static("Basic realm=\"onerarrt\", charset=\"UTF-8\""),
            );
            return r;
        }
    }
    next.run(req).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(listen: &str) -> Settings {
        Settings {
            listen: vec![listen.into()],
            ..Settings::default()
        }
    }

    #[test]
    fn open_listen_needs_protection() {
        assert!(check_safe(&parse(&s("127.0.0.1:1")).unwrap()).is_ok());
        assert!(check_safe(&parse(&s("0.0.0.0:1")).unwrap()).is_err());
        let mut ok = s("0.0.0.0:1");
        ok.allow_ips = vec!["192.168.0.0/16".into(), "100.64.0.1".into()];
        assert!(check_safe(&parse(&ok).unwrap()).is_ok());
        assert!(parse(&s("nonsense")).is_err());
    }

    #[test]
    fn forwarded_for_takes_last_hop() {
        let mut h = HeaderMap::new();
        h.insert("x-forwarded-for", "6.6.6.6, 10.0.0.9".parse().unwrap());
        assert_eq!(forwarded_for(&h), Some("10.0.0.9".parse().unwrap()));
    }

    #[test]
    fn jellyfin_paths_skip_basic() {
        assert!(basic_exempt("/Items", false));
        assert!(!basic_exempt("/Items", true));
        assert!(!basic_exempt("/api/v1/items", false));
        assert!(basic_exempt("/healthz", true));
    }
}
