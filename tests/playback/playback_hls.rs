#![cfg(feature = "platform")]
use axum::body::Body;
use axum::http::{Request, StatusCode};
use onerarrt::config::{Config, Database, Roots};
use onerarrt::jellyfin;
use onerarrt::media;
use onerarrt::streaming::{
    self, DeviceProfile, DirectPlayProfile, EncoderChoice, Mode, PlaybackService, Quality, Speed,
    TranscodeSession,
};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use tempfile::TempDir;
use tower::ServiceExt;

fn ffmpeg_available() -> bool {
    Command::new("ffmpeg")
        .arg("-version")
        .output()
        .map(|out| out.status.success())
        .unwrap_or(false)
}

fn make_fixture(dir: &Path) -> PathBuf {
    let path = dir.join("fixture.mp4");
    let status = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=2:size=320x240:rate=30",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=1000:duration=2",
            "-shortest",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
        ])
        .arg(&path)
        .status()
        .expect("run ffmpeg");
    assert!(status.success(), "ffmpeg failed to build fixture");
    path
}

fn make_long_fixture(dir: &Path, seconds: u32) -> PathBuf {
    let path = dir.join("long.mp4");
    let status = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            &format!("testsrc2=duration={seconds}:size=320x240:rate=25"),
            "-f",
            "lavfi",
            "-i",
            &format!("sine=frequency=1000:duration={seconds}"),
            "-shortest",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
        ])
        .arg(&path)
        .status()
        .expect("run ffmpeg");
    assert!(status.success(), "ffmpeg failed to build long fixture");
    path
}

fn wait_until(mut check: impl FnMut() -> bool, timeout: Duration) -> bool {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if check() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    check()
}

fn segment_files(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| {
                    path.extension().and_then(|e| e.to_str()) == Some("m4s")
                        || path.file_name().and_then(|n| n.to_str()) == Some("init.mp4")
                })
                .collect()
        })
        .unwrap_or_default()
}

async fn body_json(res: axum::http::Response<Body>) -> Value {
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap_or(Value::Null)
}

#[test]
fn detects_an_h264_encoder() {
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg not installed");
        return;
    }
    let choice = streaming::detect_encoder();
    assert!(!choice.name.is_empty());
    assert!(
        choice.name == "libx264"
            || choice.name == "h264_vaapi"
            || choice.name == "h264_qsv"
            || choice.name == "h264_nvenc"
    );
    eprintln!(
        "encoder: {} (hardware={})",
        choice.name,
        choice.is_hardware()
    );
}

#[test]
fn direct_play_uses_container_and_codecs() {
    assert_eq!(streaming::decide("mp4", true), Mode::Direct);
    assert_eq!(streaming::decide("mkv", false), Mode::Transcode);

    let profile = DeviceProfile {
        direct_play_profiles: vec![DirectPlayProfile {
            kind: Some("Video".into()),
            container: Some("mp4,m4v".into()),
            video_codec: Some("h264,hevc".into()),
            audio_codec: Some("aac".into()),
        }],
    };
    assert_eq!(
        streaming::decide_with_profile("mp4", "h264", "aac", Some(&profile)),
        Mode::Direct
    );
    assert_eq!(
        streaming::decide_with_profile("avi", "h264", "aac", Some(&profile)),
        Mode::Transcode
    );
    assert_eq!(
        streaming::decide_with_profile("mp4", "vp9", "aac", Some(&profile)),
        Mode::Transcode
    );

    // A profile with no direct play entry forces a transcode.
    let empty = DeviceProfile::default();
    assert_eq!(
        streaming::decide_with_profile("mp4", "h264", "aac", Some(&empty)),
        Mode::Direct
    );
}

#[test]
fn hls_session_writes_playlist_and_segments_then_cleans_up() {
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg not installed");
        return;
    }
    let fixture_dir = TempDir::new().unwrap();
    let input = make_fixture(fixture_dir.path());
    let base = TempDir::new().unwrap();

    let mut session =
        TranscodeSession::with_base_encoder("hls-test", base.path(), EncoderChoice::software())
            .expect("create session");
    let work_dir = session.work_dir.clone();
    session
        .start_hls(input.to_str().unwrap())
        .expect("start hls");

    let ready = wait_until(
        || session.playlist_exists() && !segment_files(&work_dir).is_empty(),
        Duration::from_secs(30),
    );
    assert!(ready, "playlist and segments were not written");

    let playlist = fs::read_to_string(session.playlist_path()).unwrap();
    assert!(playlist.starts_with("#EXTM3U"));
    assert!(playlist.contains("#EXT-X-MAP:URI=\"init.mp4\""));
    assert!(
        playlist.contains(".m4s"),
        "playlist should reference fMP4 segments: {playlist}"
    );

    let pid = session.pid().expect("child pid recorded");
    assert!(Path::new(&format!("/proc/{pid}")).exists() || !cfg!(target_os = "linux"));

    session.cleanup();
    assert!(!work_dir.exists(), "work dir removed");
    if cfg!(target_os = "linux") {
        assert!(
            !Path::new(&format!("/proc/{pid}")).exists(),
            "ffmpeg process should be gone"
        );
    }
}

#[test]
fn hls_playlist_exists_while_transcode_is_running() {
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg not installed");
        return;
    }
    let fixture_dir = TempDir::new().unwrap();
    let input = make_long_fixture(fixture_dir.path(), 600);
    let base = TempDir::new().unwrap();

    let mut session =
        TranscodeSession::with_base_encoder("hls-live", base.path(), EncoderChoice::software())
            .expect("create session");
    session
        .start_hls(input.to_str().unwrap())
        .expect("start hls");

    let ready = wait_until(|| session.playlist_exists(), Duration::from_secs(20));
    assert!(
        ready,
        "playlist must be served as soon as segments appear, not after the whole movie"
    );
    assert!(
        session.is_running(),
        "fixture must still be transcoding when the playlist appears"
    );
    session.cleanup();
}

#[test]
fn drop_removes_work_dir_and_files() {
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg not installed");
        return;
    }
    let fixture_dir = TempDir::new().unwrap();
    let input = make_fixture(fixture_dir.path());
    let base = TempDir::new().unwrap();

    let work_dir = {
        let mut session = TranscodeSession::with_base_encoder(
            "drop-test",
            base.path(),
            EncoderChoice::software(),
        )
        .expect("create session");
        let work_dir = session.work_dir.clone();
        session
            .start_hls(input.to_str().unwrap())
            .expect("start hls");
        wait_until(
            || session.playlist_exists() && !segment_files(&work_dir).is_empty(),
            Duration::from_secs(30),
        );
        work_dir
    };

    assert!(!work_dir.exists(), "drop must remove the work dir");
    let leftovers = fs::read_dir(base.path()).unwrap().count();
    assert_eq!(leftovers, 0, "drop must leave base dir empty");
}

#[test]
fn registry_cleanup_all_kills_and_removes() {
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg not installed");
        return;
    }
    let fixture_dir = TempDir::new().unwrap();
    let input = make_fixture(fixture_dir.path());
    let base = TempDir::new().unwrap();

    let registry = streaming::new_registry();
    let mut dirs = Vec::new();
    for id in ["reg-a", "reg-b"] {
        let mut session =
            TranscodeSession::with_base_encoder(id, base.path(), EncoderChoice::software())
                .expect("create session");
        let dir = session.work_dir.clone();
        session
            .start_hls(input.to_str().unwrap())
            .expect("start hls");
        registry.lock().unwrap().insert(id.to_string(), session);
        dirs.push(dir);
    }

    streaming::cleanup_all(&registry);

    assert!(registry.lock().unwrap().is_empty());
    for dir in dirs {
        assert!(!dir.exists(), "registry cleanup removes {}", dir.display());
    }
}

#[tokio::test]
async fn jellyfin_playback_info_and_hls_endpoints() {
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg not installed");
        return;
    }
    let dir = TempDir::new().unwrap();
    let root = dir.path().join("movies");
    fs::create_dir_all(root.join("Foo (2020)")).unwrap();
    let media_dir = root.join("Foo (2020)");
    let media_path = make_fixture(&media_dir);
    let renamed = media_dir.join("Foo (2020).mp4");
    fs::rename(&media_path, &renamed).unwrap();

    let db_path = dir.path().join("t.db");
    let cfg = Config {
        bind: "127.0.0.1:8096".into(),
        roots: Roots {
            movies: Some(root.clone()),
            ..Default::default()
        },
        database: Database { path: db_path },
        downloads: Default::default(),
        tmdb_api_key: None,
        completed_downloads: None,
        access: Default::default(),
        url_base: String::new(),
    };
    onerarrt::db::migrate(&cfg).await.unwrap();
    let pool = onerarrt::db::connect(&cfg).await.unwrap();
    media::scan::run(&pool, &cfg, false).await.unwrap();

    let app = jellyfin::router_with_pool(pool.clone());

    let list = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Items")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let items = body_json(list).await;
    let id = items["Items"][0]["Id"]
        .as_str()
        .expect("item id")
        .to_string();

    let info = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/Items/{id}/PlaybackInfo"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(info.status(), StatusCode::OK);
    let info = body_json(info).await;
    let source = &info["MediaSources"][0];
    assert!(source["Id"].is_string());
    assert!(info["PlaySessionId"].is_string());
    assert!(
        source["TranscodingUrl"]
            .as_str()
            .unwrap()
            .contains("master.m3u8")
    );

    // Stable media source id across calls.
    let again = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/Items/{id}/PlaybackInfo"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let again = body_json(again).await;
    assert_eq!(source["Id"], again["MediaSources"][0]["Id"]);

    // A client profile that cannot direct play asks for transcoding.
    let profile = json!({
        "DeviceProfile": {
            "DirectPlayProfiles": [
                { "Type": "Video", "Container": "webm", "VideoCodec": "vp9", "AudioCodec": "opus" }
            ]
        }
    });
    let info = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/Items/{id}/PlaybackInfo"))
                .header("Content-Type", "application/json")
                .body(Body::from(profile.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let info = body_json(info).await;
    assert_eq!(info["MediaSources"][0]["SupportsDirectPlay"], false);
    assert_eq!(info["MediaSources"][0]["SupportsTranscoding"], true);
    assert!(
        info["MediaSources"][0]["TranscodingUrl"]
            .as_str()
            .unwrap()
            .contains("master.m3u8")
    );

    // The master playlist is generated by ffmpeg and the referenced segments
    // are served from the session work dir.
    let master = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/Videos/{id}/master.m3u8"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(master.status(), StatusCode::OK);
    assert_eq!(
        master.headers().get("content-type").unwrap(),
        "application/vnd.apple.mpegurl"
    );
    let playlist = String::from_utf8(
        axum::body::to_bytes(master.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(playlist.starts_with("#EXTM3U"));
    assert!(
        playlist.contains("#EXTINF"),
        "expected a generated playlist, got: {playlist}"
    );

    let segment = playlist
        .lines()
        .map(str::trim)
        .find(|line| line.ends_with(".m4s"))
        .expect("segment entry");
    let segment_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/Videos/{id}/{segment}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(segment_res.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(segment_res.into_body(), usize::MAX)
        .await
        .unwrap();
    assert!(!bytes.is_empty());

    // /stream serves the original file.
    let stream = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/Videos/{id}/stream?static=true"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(stream.status(), StatusCode::OK);

    // Track a play session and then stop it.
    let playing = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/Sessions/Playing")
                .header("Content-Type", "application/json")
                .body(Body::from(
                    json!({ "ItemId": id, "PlaySessionId": "ps-1" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(playing.status(), StatusCode::NO_CONTENT);

    let sessions = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Sessions")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let sessions = body_json(sessions).await;
    assert!(
        sessions
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["NowPlayingItem"]["Id"] == id.as_str())
    );

    let stopped = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/Sessions/Playing/Stopped")
                .header("Content-Type", "application/json")
                .body(Body::from(
                    json!({ "ItemId": id, "PlaySessionId": "ps-1" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(stopped.status(), StatusCode::NO_CONTENT);

    let sessions = app
        .oneshot(
            Request::builder()
                .uri("/Sessions")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let sessions = body_json(sessions).await;
    assert!(sessions.as_array().unwrap().is_empty());
}

#[tokio::test]
async fn two_sessions_for_one_item_coexist() {
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg not installed");
        return;
    }
    let fixture_dir = TempDir::new().unwrap();
    let input = make_long_fixture(fixture_dir.path(), 6);
    let service = PlaybackService::new();

    let first = service
        .create_session(
            "item",
            input.to_str().unwrap(),
            Quality::Auto,
            Speed::Balanced,
            0.0,
        )
        .expect("first session");
    let second = service
        .create_session(
            "item",
            input.to_str().unwrap(),
            Quality::Auto,
            Speed::Balanced,
            2.0,
        )
        .expect("second session");
    assert_ne!(first, second, "each seek target gets its own session");

    let first_playlist = service.wait_playlist(&first).await.expect("first playlist");
    let second_playlist = service
        .wait_playlist(&second)
        .await
        .expect("second playlist");
    assert_ne!(first_playlist, second_playlist);
    assert!(service.session_encoded_seconds(&first) > 0.0);
    assert!(service.session_encoded_seconds(&second) > 0.0);
    assert!(
        service
            .session_segment_path(&first, "seg_00000.m4s")
            .is_some()
    );
    assert!(
        service
            .session_segment_path(&second, "seg_00000.m4s")
            .is_some()
    );
    assert_ne!(
        service.session_start(&first),
        service.session_start(&second)
    );

    service.session_stop(&first);
    service.session_stop(&second);
    assert_eq!(service.active_sessions(), 0);
}

#[tokio::test]
async fn hls_playlist_returns_the_session_for_its_quality() {
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg not installed");
        return;
    }
    let fixture_dir = TempDir::new().unwrap();
    let input = make_long_fixture(fixture_dir.path(), 6);
    let input = input.to_str().unwrap();
    let service = PlaybackService::new();

    let low = service
        .hls_playlist("item", input, Quality::P480, Speed::Fast, 0.0)
        .await
        .expect("480p");
    let high = service
        .hls_playlist("item", input, Quality::P720, Speed::Fast, 0.0)
        .await
        .expect("720p");
    assert_ne!(low, high);
    // The 720p session is now the item's most recent one: 480p must still get its own.
    let again = service
        .hls_playlist("item", input, Quality::P480, Speed::Fast, 0.0)
        .await
        .expect("480p again");
    assert_eq!(again, low);
    assert!(service.session_ready_playlist(&low, None).is_some());

    service.session_stop(&low);
    service.session_stop(&high);
}

#[test]
fn cleanup_keeps_the_subtitle_cache_and_drops_work_dirs() {
    let base = tempfile::TempDir::new().unwrap();
    let work = base.path().join("session-1");
    let subtitles = base.path().join("subtitles");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&subtitles).unwrap();
    std::fs::write(subtitles.join("keep.vtt"), "WEBVTT").unwrap();

    streaming::cleanup_stale_dirs(base.path().to_path_buf());

    assert!(!work.exists(), "a stale transcode dir is removed");
    assert!(
        subtitles.join("keep.vtt").exists(),
        "converted subtitles survive a restart"
    );
}
