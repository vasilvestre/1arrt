//! The stored settings and their validation.

use ipnet::IpNet;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::net::{IpAddr, SocketAddr};
use std::sync::Mutex;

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
    pub(super) fn local() -> Self {
        Self {
            listen: vec![LOCAL.to_string()],
            ..Self::default()
        }
    }
}

pub(super) struct Parsed {
    pub(super) addrs: Vec<SocketAddr>,
    pub(super) allow: Vec<IpNet>,
    pub(super) proxies: Vec<IpNet>,
    pub(super) basic: Option<(String, String)>,
    pub(super) basic_jellyfin: bool,
    /// Authorization headers already checked against argon2 (it is slow).
    pub(super) verified: Mutex<HashSet<String>>,
}

fn net(s: &str) -> Result<IpNet, String> {
    let s = s.trim();
    s.parse::<IpNet>()
        .or_else(|_| s.parse::<IpAddr>().map(IpNet::from))
        .map_err(|_| format!("invalid IP or CIDR: {s}"))
}

pub(super) fn parse(s: &Settings) -> Result<Parsed, String> {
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
pub(super) fn check_safe(p: &Parsed) -> Result<(), String> {
    let open = p.addrs.iter().any(|a| !a.ip().to_canonical().is_loopback());
    if open && p.allow.is_empty() && p.basic.is_none() {
        return Err(
            "listening beyond localhost needs an IP allow-list or basic auth (or both)".into(),
        );
    }
    Ok(())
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
}
