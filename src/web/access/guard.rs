//! The outermost request layer: client resolution, IP allow-list, basic auth.

use super::manager::Access;
use super::settings::Parsed;
use crate::auth::verify_password;
use axum::{
    extract::{ConnectInfo, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use base64::Engine;
use sha2::{Digest, Sha256};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

/// Who the request came from, as resolved by [`middleware`].
#[derive(Debug, Clone, Copy)]
pub struct Client {
    pub ip: Option<IpAddr>,
    /// The direct peer is a trusted proxy, so forwarded identity headers count.
    pub trusted_proxy: bool,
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
    // Jellyfin routes are PascalCase (/Items, /System, ...) plus lowercase
    // aliases such as /users/public, /socket and /emby.
    let seg = path.trim_start_matches('/').split('/').next().unwrap_or("");
    seg.starts_with(|c: char| c.is_ascii_uppercase()) || crate::web::is_jellyfin_root(seg)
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
    // A guest link (or a live session cookie) is its own credential. Exempt
    // only the redeem path and a cookie that resolves to a live session from
    // the shared allow-list and basic auth; a garbage cookie does not bypass.
    let guest_request = if req.uri().path().starts_with("/g/") {
        true
    } else if let Some(token) = crate::guest::cookie(req.headers(), "onr_guest") {
        crate::guest::resolve_session(&a.pool, &token).await.is_ok()
    } else {
        false
    };
    if !local && !guest_request {
        let ip = ip.expect("non-local has an ip");
        if !p.allow.is_empty() && !p.allow.iter().any(|n| n.contains(&ip)) {
            tracing::warn!(
                client = %ip, method = %req.method(), path = %req.uri().path(),
                "access denied: IP not in allow-list"
            );
            return (StatusCode::FORBIDDEN, "IP not allowed").into_response();
        }
        if p.basic.is_some()
            && !basic_exempt(req.uri().path(), p.basic_jellyfin)
            && !basic_ok(&p, req.headers()).await
        {
            tracing::warn!(
                client = %ip, method = %req.method(), path = %req.uri().path(),
                "access denied: basic auth missing or invalid"
            );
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

    #[test]
    fn forwarded_for_takes_last_hop() {
        let mut h = HeaderMap::new();
        h.insert("x-forwarded-for", "6.6.6.6, 10.0.0.9".parse().unwrap());
        assert_eq!(forwarded_for(&h), Some("10.0.0.9".parse().unwrap()));
    }

    #[test]
    fn jellyfin_paths_skip_basic() {
        assert!(basic_exempt("/Items", false));
        assert!(basic_exempt("/users/public", false));
        assert!(!basic_exempt("/Items", true));
        assert!(!basic_exempt("/api/v1/items", false));
        assert!(basic_exempt("/healthz", true));
    }
}
