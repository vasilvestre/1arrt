//! BitTorrent info hashes, computed before a release reaches the download client.
//!
//! Clients such as qBittorrent answer an add with "Ok." and no hash, so the grab
//! could not be found again in their torrent list. The hash is the SHA-1 of the
//! bencoded `info` dictionary, or the `btih` of a magnet link.

use sha1::{Digest, Sha1};

/// The lowercase hex info hash of a magnet link or a `.torrent` URL, or `None` for
/// anything else (an NZB, an unreachable URL, a v2-only torrent).
pub async fn resolve(url: &str) -> Option<String> {
    if url.starts_with("magnet:") {
        return from_magnet(url);
    }
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return None;
    }
    // ponytail: the client downloads the .torrent a second time; pass these bytes to
    // `DownloadClient::add` if an indexer ever rate-limits it.
    let bytes = reqwest::Client::new()
        .get(url)
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .bytes()
        .await
        .ok()?;
    from_torrent(&bytes)
}

/// `xt=urn:btih:<40 hex>` or `<32 base32>`.
pub fn from_magnet(magnet: &str) -> Option<String> {
    let query = magnet.strip_prefix("magnet:?")?;
    let value = query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(key, value)| *key == "xt" && value.to_ascii_lowercase().starts_with("urn:btih:"))?
        .1;
    let hash = &value["urn:btih:".len()..];
    match hash.len() {
        40 if hash.chars().all(|c| c.is_ascii_hexdigit()) => Some(hash.to_ascii_lowercase()),
        32 => base32_to_hex(hash),
        _ => None,
    }
}

/// SHA-1 of the `info` value of a bencoded torrent file.
pub fn from_torrent(bytes: &[u8]) -> Option<String> {
    let (start, end) = info_span(bytes)?;
    Some(hex(&Sha1::digest(&bytes[start..end])))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn base32_to_hex(input: &str) -> Option<String> {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let (mut bits, mut acc, mut out) = (0u32, 0u64, Vec::with_capacity(20));
    for c in input.to_ascii_uppercase().bytes() {
        let value = ALPHABET.iter().position(|&a| a == c)? as u64;
        acc = (acc << 5) | value;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    (out.len() == 20).then(|| hex(&out))
}

/// Byte range of the value stored under `info` in the top-level dictionary.
fn info_span(bytes: &[u8]) -> Option<(usize, usize)> {
    if bytes.first() != Some(&b'd') {
        return None;
    }
    let mut at = 1;
    while bytes.get(at)? != &b'e' {
        let key_end = skip(bytes, at)?;
        let key = string_value(bytes, at)?;
        let value_end = skip(bytes, key_end)?;
        if key == b"info" {
            return Some((key_end, value_end));
        }
        at = value_end;
    }
    None
}

fn string_value(bytes: &[u8], at: usize) -> Option<&[u8]> {
    let colon = at + bytes[at..].iter().position(|&b| b == b':')?;
    let len: usize = std::str::from_utf8(&bytes[at..colon]).ok()?.parse().ok()?;
    bytes.get(colon + 1..colon + 1 + len)
}

/// Index just past the bencoded value that starts at `at`.
fn skip(bytes: &[u8], at: usize) -> Option<usize> {
    match *bytes.get(at)? {
        b'i' => Some(at + bytes[at..].iter().position(|&b| b == b'e')? + 1),
        b'l' | b'd' => {
            let mut next = at + 1;
            while *bytes.get(next)? != b'e' {
                next = skip(bytes, next)?;
            }
            Some(next + 1)
        }
        b'0'..=b'9' => {
            let colon = at + bytes[at..].iter().position(|&b| b == b':')?;
            let len: usize = std::str::from_utf8(&bytes[at..colon]).ok()?.parse().ok()?;
            let end = colon + 1 + len;
            (end <= bytes.len()).then_some(end)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_the_info_dictionary_bytes() {
        let info = b"d6:lengthi5e4:name5:a.mkv12:piece lengthi16384e6:pieces0:e";
        let mut torrent = b"d8:announce14:http://t.test/4:info".to_vec();
        torrent.extend_from_slice(info);
        torrent.extend_from_slice(b"7:comment2:hie");
        assert_eq!(from_torrent(&torrent), Some(hex(&Sha1::digest(info))));
        assert_eq!(from_torrent(b"d4:infod"), None, "truncated input");
        assert_eq!(from_torrent(b"<html>"), None);
    }

    #[test]
    fn reads_magnet_hashes_in_hex_and_base32() {
        let hex_hash = "d050434cf9abd94cec3edb2c225c06229d401d7f";
        assert_eq!(
            from_magnet(&format!(
                "magnet:?xt=urn:btih:{}&dn=x",
                hex_hash.to_uppercase()
            )),
            Some(hex_hash.to_string())
        );
        // Same hash, base32.
        assert_eq!(
            from_magnet("magnet:?dn=x&xt=urn:btih:2BIEGTHZVPMUZ3B63MWCEXAGEKOUAHL7"),
            Some(hex_hash.to_string())
        );
        assert_eq!(from_magnet("magnet:?xt=urn:sha1:abc"), None);
    }
}
