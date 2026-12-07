//! The live access state: current settings and the sockets they open.

use super::settings::{Parsed, Settings, check_safe, parse};
use axum::Router;
use sqlx::{Row, SqlitePool};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, OnceLock, RwLock};
use tokio::task::JoinHandle;

pub(super) struct Current {
    pub(super) settings: Settings,
    pub(super) parsed: Arc<Parsed>,
    pub(super) source: &'static str,
}

/// Resolves the path prefix to serve under, DB-stored `base_url` first, before
/// [`Access::load`] and `AppState` exist: both need the same answer, and `url_base`
/// is only read once at startup (a saved change needs a restart, like `config.toml`'s
/// `url_base`; unlike `listen`, which [`Access::apply`] rebinds live).
pub async fn peek_url_base(pool: &SqlitePool, fallback: &str) -> String {
    let stored = sqlx::query("SELECT value FROM settings WHERE key = 'access'")
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()
        .and_then(|r| serde_json::from_str::<Settings>(&r.get::<String, _>("value")).ok())
        .map(|s| s.base_url)
        .filter(|s| !s.is_empty());
    crate::config::normalize_url_base(stored.as_deref().unwrap_or(fallback))
}

pub struct Access {
    pub(super) pool: SqlitePool,
    pub(super) seed: Settings,
    pub(super) seed_source: &'static str,
    pub(super) cur: RwLock<Current>,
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

    pub(super) fn parsed(&self) -> Arc<Parsed> {
        self.cur.read().unwrap().parsed.clone()
    }

    pub(super) fn view(&self) -> serde_json::Value {
        let c = self.cur.read().unwrap();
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
            "base_url": s.base_url,
            "enable_remote_access": s.enable_remote_access,
            "interfaces": interfaces,
        })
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

    pub(super) async fn apply(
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
        // ponytail: aborting stops accepting; open keep-alive connections
        // finish, but every request is still checked by the middleware.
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
        if let Some(app) = self.app.get() {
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
                        for old in &removed {
                            if let Ok(l) = tokio::net::TcpListener::bind(old).await {
                                ls.insert(*old, spawn_serve(l, app.clone()));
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
            parsed,
            source,
        };
        if let Some(app) = self.app.get() {
            for (a, l) in fresh {
                ls.insert(a, spawn_serve(l, app.clone()));
            }
        }
        Ok(())
    }
}

fn spawn_serve(l: tokio::net::TcpListener, app: Router) -> JoinHandle<()> {
    tokio::spawn(async move {
        let _ = axum::serve(l, app.into_make_service_with_connect_info::<SocketAddr>()).await;
    })
}
