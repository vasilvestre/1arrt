//! Identity from a reverse proxy or an OIDC bearer token.
//!
//! A reverse proxy in front of onerarrt (oauth2-proxy, Authelia, Traefik
//! `ForwardAuth`, and similar) authenticates the user, then forwards the result
//! as request headers or as a bearer token. This module turns those headers or
//! token claims into a [`ProxyIdentity`]. The caller decides what to do with it.
//!
//! # Trust boundary
//!
//! This module verifies nothing. It trusts header values that the proxy already
//! checked, and it decodes JWT payloads without checking the signature. Call it
//! only on requests that the proxy produced. Signature verification is the
//! reverse proxy's job; if the proxy does not verify tokens, an attacker can
//! claim any identity by crafting a payload.

/// The identity that a reverse proxy asserted for the current request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyIdentity {
    /// The authenticated user name.
    pub user: String,
    /// The groups the user belongs to. Empty when the proxy sent none.
    pub groups: Vec<String>,
}

/// Header names a proxy uses to forward the user name, most specific first.
const USER_HEADERS: [&str; 2] = ["x-forwarded-user", "x-auth-request-user"];

/// Header names a proxy uses to forward group membership.
const GROUP_HEADERS: [&str; 2] = ["x-forwarded-groups", "x-auth-request-groups"];

/// Claim names a JWT may use for the user name, most specific first.
const USER_CLAIMS: [&str; 3] = ["sub", "preferred_username", "name"];

/// Parses headers the proxy already validated; it adds no check of its own.
///
/// The function looks for `X-Forwarded-User` or `X-Auth-Request-User`, in that
/// order. It reads groups from `X-Forwarded-Groups` or
/// `X-Auth-Request-Groups`, in that order, split on commas. Header names match
/// without regard to case, as HTTP requires.
///
/// Returns `None` when no user header is present or when its value is blank.
/// A missing groups header yields an empty group list, not `None`.
pub fn from_headers(headers: &[(String, String)]) -> Option<ProxyIdentity> {
    let user = lookup_first(headers, &USER_HEADERS)?;
    let groups = lookup_first(headers, &GROUP_HEADERS)
        .map(|raw| split_list(&raw))
        .unwrap_or_default();

    Some(ProxyIdentity { user, groups })
}

/// Reads the identity from a bearer token's claims.
///
/// Accepts a raw token or one prefixed with `Bearer `. The payload segment is
/// decoded, parsed as JSON, and read for the first non-blank claim among `sub`,
/// `preferred_username`, and `name`, plus a `groups` array of strings.
///
/// The signature is not verified. See the module documentation for why.
///
/// Returns `None` when the token is not a three-part JWT, when a segment is not
/// valid base64url, when the payload is not JSON, or when it names no user.
pub fn from_bearer(token: &str) -> Option<ProxyIdentity> {
    let token = token.trim();
    let token = strip_bearer_scheme(token);

    let payload = payload_segment(token)?;
    let decoded = decode_base64url(payload)?;
    let json = std::str::from_utf8(&decoded).ok()?;
    let claims: serde_json::Value = serde_json::from_str(json).ok()?;

    let user = USER_CLAIMS
        .iter()
        .filter_map(|claim| claims.get(*claim).and_then(|value| value.as_str()))
        .map(str::trim)
        .find(|value| !value.is_empty())?
        .to_owned();

    let groups = claims
        .get("groups")
        .and_then(|value| value.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str())
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();

    Some(ProxyIdentity { user, groups })
}

/// Returns the payload segment of a `header.payload.signature` token.
fn payload_segment(token: &str) -> Option<&str> {
    let mut parts = token.split('.');
    let header = parts.next()?;
    let payload = parts.next()?;
    // The signature segment must exist, even when the token is unsecured and it
    // is empty; only a fourth part makes the token malformed.
    parts.next()?;
    if header.is_empty() || payload.is_empty() || parts.next().is_some() {
        return None;
    }

    Some(payload)
}

/// Removes a leading `Bearer` scheme. The scheme name is case-insensitive, as
/// RFC 7235 requires. A token without the scheme is returned unchanged.
fn strip_bearer_scheme(token: &str) -> &str {
    match token.split_once(' ') {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("bearer") => rest.trim_start(),
        _ => token,
    }
}

/// Returns the value of the first header name present with a non-blank value.
///
/// Iteration is outer over `names`, so the order of the names decides priority
/// and the order of the incoming headers does not.
fn lookup_first(headers: &[(String, String)], names: &[&str]) -> Option<String> {
    names.iter().find_map(|wanted| {
        headers
            .iter()
            .find(|(name, value)| name.eq_ignore_ascii_case(wanted) && !value.trim().is_empty())
            .map(|(_, value)| value.trim().to_owned())
    })
}

/// Splits a comma-separated header value, dropping blanks.
fn split_list(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Decodes base64url (RFC 4648 section 5) without requiring padding.
///
/// Accepts `-` and `_` as the two extra symbols. `+` and `/` are accepted too,
/// because some proxies emit plain base64. A `=` padding character ends the
/// data. Returns `None` on any other byte or on leftover non-zero bits.
fn decode_base64url(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buffer: u32 = 0;
    let mut bits: u32 = 0;

    for byte in input.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            b'=' => break,
            _ => return None,
        } as u32;

        buffer = (buffer << 6) | value;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }

    // A single leftover symbol cannot start a byte, so the input is truncated.
    // Any other leftover bits must be zero.
    if bits == 6 || buffer != 0 {
        None
    } else {
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    /// Base64url encoder used to build token fixtures.
    fn encode_base64url(input: &[u8]) -> String {
        const ALPHABET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let mut out = String::with_capacity(input.len().div_ceil(3) * 4);

        for chunk in input.chunks(3) {
            let b0 = chunk[0] as u32;
            let b1 = *chunk.get(1).unwrap_or(&0) as u32;
            let b2 = *chunk.get(2).unwrap_or(&0) as u32;
            let packed = (b0 << 16) | (b1 << 8) | b2;

            out.push(ALPHABET[(packed >> 18) as usize & 63] as char);
            out.push(ALPHABET[(packed >> 12) as usize & 63] as char);
            if chunk.len() > 1 {
                out.push(ALPHABET[(packed >> 6) as usize & 63] as char);
            }
            if chunk.len() > 2 {
                out.push(ALPHABET[packed as usize & 63] as char);
            }
        }

        out
    }

    fn token_with(claims: &str) -> String {
        format!(
            "{}.{}.{}",
            encode_base64url(br#"{"alg":"none","typ":"JWT"}"#),
            encode_base64url(claims.as_bytes()),
            encode_base64url(b"signature"),
        )
    }

    fn identity(user: &str, groups: &[&str]) -> ProxyIdentity {
        ProxyIdentity {
            user: user.to_owned(),
            groups: groups.iter().map(|group| (*group).to_owned()).collect(),
        }
    }

    #[test]
    fn reads_x_forwarded_user_and_groups() {
        let headers = headers(&[
            ("X-Forwarded-User", "alice"),
            ("X-Forwarded-Groups", "admins, users"),
        ]);

        assert_eq!(
            from_headers(&headers),
            Some(identity("alice", &["admins", "users"]))
        );
    }

    #[test]
    fn reads_auth_request_headers_regardless_of_case() {
        let headers = headers(&[
            ("x-auth-request-user", " bob "),
            ("X-AUTH-REQUEST-GROUPS", "media,,kids"),
        ]);

        assert_eq!(
            from_headers(&headers),
            Some(identity("bob", &["media", "kids"]))
        );
    }

    #[test]
    fn prefers_forwarded_user_over_auth_request_user() {
        let headers = headers(&[
            ("X-Auth-Request-User", "fallback"),
            ("X-Forwarded-User", "preferred"),
        ]);

        assert_eq!(
            from_headers(&headers).map(|it| it.user),
            Some("preferred".to_owned())
        );
    }

    #[test]
    fn missing_groups_header_yields_empty_groups() {
        let headers = headers(&[("X-Forwarded-User", "alice")]);

        assert_eq!(from_headers(&headers), Some(identity("alice", &[])));
    }

    #[test]
    fn blank_groups_header_yields_empty_groups() {
        let headers = headers(&[("X-Forwarded-User", "alice"), ("X-Forwarded-Groups", " , ")]);

        assert_eq!(from_headers(&headers), Some(identity("alice", &[])));
    }

    #[test]
    fn missing_identity_headers_yield_none() {
        let headers = headers(&[("Content-Type", "application/json")]);

        assert_eq!(from_headers(&headers), None);
        assert_eq!(from_headers(&[]), None);
    }

    #[test]
    fn blank_user_header_yields_none() {
        let headers = headers(&[
            ("X-Forwarded-User", "   "),
            ("X-Forwarded-Groups", "admins"),
        ]);

        assert_eq!(from_headers(&headers), None);
    }

    #[test]
    fn reads_bearer_token_sub_and_groups() {
        let token = token_with(r#"{"sub":"alice","groups":["admins","users"]}"#);

        assert_eq!(
            from_bearer(&token),
            Some(identity("alice", &["admins", "users"]))
        );
    }

    #[test]
    fn accepts_bearer_prefix() {
        let token = token_with(r#"{"sub":"alice"}"#);
        let upper = format!("Bearer {token}");
        let lower = format!("bearer  {token}");

        assert_eq!(from_bearer(&upper), Some(identity("alice", &[])));
        assert_eq!(from_bearer(&lower), Some(identity("alice", &[])));
    }

    #[test]
    fn falls_back_to_preferred_username_then_name() {
        let preferred = token_with(r#"{"preferred_username":"bob","name":"Robert"}"#);
        let name = token_with(r#"{"name":"Robert"}"#);

        assert_eq!(
            from_bearer(&preferred).map(|it| it.user),
            Some("bob".to_owned())
        );
        assert_eq!(
            from_bearer(&name).map(|it| it.user),
            Some("Robert".to_owned())
        );
    }

    #[test]
    fn skips_blank_claims_and_ignores_non_string_groups() {
        let token =
            token_with(r#"{"sub":"  ","preferred_username":"bob","groups":["admins",7,""]}"#);

        assert_eq!(from_bearer(&token), Some(identity("bob", &["admins"])));
    }

    #[test]
    fn malformed_tokens_yield_none() {
        let not_a_token = "not-a-token";
        let two_segments = "header.payload";
        let four_segments = "a.b.c.d";
        let bad_base64 = "a.!!!.c";
        let not_json = format!(
            "{}.{}.{}",
            encode_base64url(b"header"),
            encode_base64url(b"not json"),
            encode_base64url(b"signature"),
        );
        let no_identity = token_with(r#"{"groups":["admins"]}"#);

        assert_eq!(from_bearer(not_a_token), None);
        assert_eq!(from_bearer(two_segments), None);
        assert_eq!(from_bearer(four_segments), None);
        assert_eq!(from_bearer(bad_base64), None);
        assert_eq!(from_bearer(&not_json), None);
        assert_eq!(from_bearer(&no_identity), None);
        assert_eq!(from_bearer(""), None);
    }

    #[test]
    fn decodes_padding_and_standard_alphabet() {
        assert_eq!(decode_base64url("YWxpY2U"), Some(b"alice".to_vec()));
        assert_eq!(decode_base64url("YWxpY2U="), Some(b"alice".to_vec()));
        assert_eq!(decode_base64url("-_8"), Some(vec![0xfb, 0xff]));
        assert_eq!(decode_base64url("+/8"), Some(vec![0xfb, 0xff]));
        assert_eq!(decode_base64url("YQ=="), Some(b"a".to_vec()));
        assert_eq!(decode_base64url("Y"), None);
        assert_eq!(decode_base64url("A"), None);
        assert_eq!(decode_base64url("a$b"), None);
    }
}
