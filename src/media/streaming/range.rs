//! Stream a media file from disk with HTTP Range support.
//!
//! Browsers and Jellyfin clients ask for a byte range before they play a file.
//! Answering with the whole file makes seeking slow and can exhaust memory, so
//! this module only opens the requested window.

use axum::{
    body::Body,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use std::path::Path;
use tokio::io::{AsyncReadExt, AsyncSeekExt, SeekFrom};
use tokio_util::io::ReaderStream;

/// Map a file extension to the media type clients expect.
pub fn content_type_for(path: &Path) -> &'static str {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match extension.as_str() {
        "mp4" | "m4v" => "video/mp4",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "avi" => "video/x-msvideo",
        "ts" => "video/mp2t",
        "m4s" => "video/iso.segment",
        "m3u8" => "application/vnd.apple.mpegurl",
        "mp3" => "audio/mpeg",
        "m4a" | "aac" => "audio/mp4",
        "flac" => "audio/flac",
        "ogg" | "opus" => "audio/ogg",
        "wav" => "audio/wav",
        _ => "application/octet-stream",
    }
}

/// Stream `path`, honoring a single `Range` header value.
pub async fn serve_file(path: &Path, range: Option<&str>) -> Response {
    let metadata = match tokio::fs::metadata(path).await {
        Ok(metadata) if metadata.is_file() => metadata,
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    let total = metadata.len();
    let content_type = content_type_for(path);

    let (status, start, end) = match range.map(|value| parse_range(value, total)) {
        Some(ByteRange::Invalid) => {
            return (
                StatusCode::RANGE_NOT_SATISFIABLE,
                [(header::CONTENT_RANGE, format!("bytes */{total}"))],
            )
                .into_response();
        }
        Some(ByteRange::Partial(start, end)) => (StatusCode::PARTIAL_CONTENT, start, end),
        _ => (StatusCode::OK, 0, total.saturating_sub(1)),
    };

    let length = if total == 0 { 0 } else { end - start + 1 };
    let mut file = match tokio::fs::File::open(path).await {
        Ok(file) => file,
        Err(_) => return StatusCode::NOT_FOUND.into_response(),
    };
    if start > 0 && file.seek(SeekFrom::Start(start)).await.is_err() {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }

    let stream = ReaderStream::new(file.take(length));
    let mut response = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, length);
    if status == StatusCode::PARTIAL_CONTENT {
        response = response.header(
            header::CONTENT_RANGE,
            format!("bytes {start}-{end}/{total}"),
        );
    }
    response
        .body(Body::from_stream(stream))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

#[allow(dead_code)]
enum ByteRange {
    Full,
    Partial(u64, u64),
    Invalid,
}

fn parse_range(value: &str, total: u64) -> ByteRange {
    let Some(spec) = value.strip_prefix("bytes=") else {
        return ByteRange::Invalid;
    };
    let Some((start, end)) = spec.split_once('-') else {
        return ByteRange::Invalid;
    };
    if total == 0 {
        return ByteRange::Invalid;
    }
    let last = total - 1;
    match (start.trim(), end.trim()) {
        ("", "") => ByteRange::Invalid,
        ("", suffix) => match suffix.parse::<u64>() {
            Ok(size) if size > 0 => ByteRange::Partial(total.saturating_sub(size), last),
            _ => ByteRange::Invalid,
        },
        (start, "") => match start.parse::<u64>() {
            Ok(start) if start <= last => ByteRange::Partial(start, last),
            _ => ByteRange::Invalid,
        },
        (start, end) => match (start.parse::<u64>(), end.parse::<u64>()) {
            (Ok(start), Ok(end)) if start <= end && start <= last => {
                ByteRange::Partial(start, end.min(last))
            }
            _ => ByteRange::Invalid,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_full_partial_and_suffix_ranges() {
        assert!(matches!(
            parse_range("bytes=0-9", 100),
            ByteRange::Partial(0, 9)
        ));
        assert!(matches!(
            parse_range("bytes=10-", 100),
            ByteRange::Partial(10, 99)
        ));
        assert!(matches!(
            parse_range("bytes=-10", 100),
            ByteRange::Partial(90, 99)
        ));
        assert!(matches!(
            parse_range("bytes=0-1000", 100),
            ByteRange::Partial(0, 99)
        ));
        assert!(matches!(
            parse_range("bytes=100-101", 100),
            ByteRange::Invalid
        ));
        assert!(matches!(parse_range("items=0-1", 100), ByteRange::Invalid));
    }

    #[test]
    fn maps_common_containers() {
        assert_eq!(content_type_for(Path::new("a.mkv")), "video/x-matroska");
        assert_eq!(content_type_for(Path::new("a.m4s")), "video/iso.segment");
        assert_eq!(
            content_type_for(Path::new("a.m3u8")),
            "application/vnd.apple.mpegurl"
        );
    }
}
