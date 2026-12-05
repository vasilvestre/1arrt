//! The stored settings and their validation.

use ipnet::IpNet;
use std::collections::HashSet;
use std::net::{IpAddr, SocketAddr};
use std::sync::Mutex;

pub use crate::config::AccessSettings as Settings;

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
