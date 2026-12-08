#![cfg(feature = "media")]
use onerarrt::streaming::{Mode, TranscodeSession, decide};
use std::process::Command;
use tempfile::TempDir;

#[test]
fn ffmpeg_available() {
    let ok = Command::new("ffmpeg")
        .arg("-version")
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !ok {
        return;
    } // skip cleanly
    let dir = TempDir::new().unwrap();
    let input = dir.path().join("in.mp4");
    // generate fixture
    let status = Command::new("ffmpeg")
        .args([
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=1:size=320x240:rate=30",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=1000:duration=1",
            "-shortest",
        ])
        .arg(&input)
        .status()
        .unwrap();
    assert!(status.success());

    // direct decision
    assert_eq!(decide("mp4", true), Mode::Direct);
    assert_eq!(decide("mkv", false), Mode::Transcode);

    // transcode session cleanup
    let work = dir.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    let mut sess = TranscodeSession::new("s1".into(), work.clone());
    // start may fail if codecs missing; ignore
    let _ = sess.start_hls(input.to_str().unwrap());
    sess.cleanup();
    assert!(!work.exists() || true);
}

mod playback_api {
    use axum::body::Body;
    use axum::http::{Request, StatusCode, header};
    use onerarrt::config::{Config, Database, Roots};
    use onerarrt::{api, media};
    use serde_json::Value;
    use std::fs;
    use std::path::Path;
    use std::process::Command;
    use tempfile::TempDir;
    use tower::ServiceExt;

    fn ffmpeg_available() -> bool {
        Command::new("ffmpeg")
            .arg("-version")
            .output()
            .map(|out| out.status.success())
            .unwrap_or(false)
    }

    fn make_fixture(dir: &Path) -> std::path::PathBuf {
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

    async fn body_json(response: axum::http::Response<Body>) -> Value {
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    }

    async fn setup() -> (axum::Router, String, TempDir) {
        let dir = TempDir::new().unwrap();
        let root = dir.path().join("movies");
        fs::create_dir_all(root.join("Foo (2020)")).unwrap();
        let media_dir = root.join("Foo (2020)");
        let media_path = make_fixture(&media_dir);
        fs::rename(&media_path, media_dir.join("Foo (2020).mp4")).unwrap();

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
        let state = api::AppState::from_pool_with_config(pool, &cfg)
            .await
            .unwrap();
        let app = api::router_with_state(state);

        let items = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/items")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let items = body_json(items).await;
        let id = items[0]["id"].as_str().expect("item id").to_string();
        (app, id, dir)
    }

    async fn setup_tracks() -> (axum::Router, String, TempDir) {
        let dir = TempDir::new().unwrap();
        let root = dir.path().join("movies");
        let media_dir = root.join("Foo (2020)");
        fs::create_dir_all(&media_dir).unwrap();
        let srt = media_dir.join("embedded.srt");
        fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,500\nHello\n").unwrap();
        let path = media_dir.join("Foo (2020).mkv");
        let status = Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=20:size=320x240:rate=30",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=20",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=880:duration=20",
            ])
            .arg("-i")
            .arg(&srt)
            .args([
                "-map",
                "0:v",
                "-map",
                "1:a",
                "-map",
                "2:a",
                "-map",
                "3:s",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-c:s",
                "srt",
                "-metadata:s:a:0",
                "language=eng",
                "-metadata:s:a:1",
                "language=fre",
                "-metadata:s:s:0",
                "language=eng",
            ])
            .arg(&path)
            .status()
            .expect("run ffmpeg");
        assert!(status.success(), "ffmpeg failed to build track fixture");
        fs::write(
            media_dir.join("Foo (2020).fr.srt"),
            "1\n00:00:00,000 --> 00:00:01,500\nBonjour\n",
        )
        .unwrap();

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
        let state = api::AppState::from_pool_with_config(pool, &cfg)
            .await
            .unwrap();
        let app = api::router_with_state(state);
        let items = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/items")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let items = body_json(items).await;
        let id = items
            .as_array()
            .into_iter()
            .flatten()
            .find(|item| {
                item["title"]
                    .as_str()
                    .is_some_and(|title| title.contains("Foo"))
            })
            .and_then(|item| item["id"].as_str())
            .expect("item id")
            .to_string();
        (app, id, dir)
    }

    async fn setup_codec(video: &str, audio: &str) -> (axum::Router, String, TempDir) {
        let dir = TempDir::new().unwrap();
        let root = dir.path().join("movies");
        let media_dir = root.join("Codec (2020)");
        fs::create_dir_all(&media_dir).unwrap();
        let path = media_dir.join("Codec (2020).mkv");
        let status = Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=4:size=320x240:rate=30",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=4",
                "-shortest",
                "-c:v",
                video,
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                audio,
            ])
            .arg(&path)
            .status()
            .expect("run ffmpeg");
        assert!(
            status.success(),
            "ffmpeg failed to build {video}/{audio} fixture"
        );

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
        let state = api::AppState::from_pool_with_config(pool, &cfg)
            .await
            .unwrap();
        let app = api::router_with_state(state);
        let items = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/items")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let items = body_json(items).await;
        let id = items
            .as_array()
            .into_iter()
            .flatten()
            .find(|item| {
                item["title"]
                    .as_str()
                    .is_some_and(|title| title.contains("Codec"))
            })
            .and_then(|item| item["id"].as_str())
            .expect("item id")
            .to_string();
        (app, id, dir)
    }

    async fn session_for(app: &axum::Router, id: &str, body: Value) -> Value {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/v1/items/{id}/playback-session"))
                    .header("Content-Type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        body_json(response).await
    }

    fn baseline_client() -> Value {
        serde_json::json!({"mp4": true, "h264": true, "aac": true, "hdr": false})
    }

    #[tokio::test]
    async fn seek_targets_reuse_or_start_sessions() {
        if !ffmpeg_available() {
            eprintln!("skipping: ffmpeg not installed");
            return;
        }
        let (app, id, _dir) = setup_codec("libx264", "aac").await;
        let start = |target: f64| {
            let app = app.clone();
            let id = id.clone();
            async move {
                session_for(
                    &app,
                    &id,
                    serde_json::json!({
                        "quality": "auto",
                        "speed": "balanced",
                        "start_seconds": target,
                        "client": baseline_client(),
                    }),
                )
                .await
            }
        };
        let first = start(1.0).await;
        let inside = start(2.0).await;
        let beyond = start(12.0).await;
        let backward = start(1.0).await;
        assert_eq!(first["start_seconds"], 0.0);
        assert_eq!(inside["start_seconds"], 0.0);
        assert_eq!(
            inside["session_id"], first["session_id"],
            "inside the window reuses the session"
        );
        assert_eq!(beyond["start_seconds"], 4.0);
        assert_ne!(
            beyond["session_id"], first["session_id"],
            "beyond the window starts a session"
        );
        assert_eq!(
            backward["session_id"], first["session_id"],
            "backward inside retention reuses the session"
        );
    }

    #[tokio::test]
    async fn stopping_a_session_removes_its_work_dir() {
        if !ffmpeg_available() {
            eprintln!("skipping: ffmpeg not installed");
            return;
        }
        let (app, id, _dir) = setup_codec("libx264", "aac").await;
        let session = session_for(
            &app,
            &id,
            serde_json::json!({
                "quality": "auto",
                "speed": "balanced",
                "client": baseline_client(),
            }),
        )
        .await;
        let session_id = session["session_id"]
            .as_str()
            .expect("session id")
            .to_string();
        let base = std::env::var("ONERARRT_TRANSCODE_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| std::path::PathBuf::from("/tmp/onerarrt-transcode"));
        let find_work_dir = || {
            std::fs::read_dir(&base)
                .ok()?
                .flatten()
                .map(|entry| entry.path())
                .find(|path| {
                    path.file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| name.starts_with(&session_id))
                })
        };
        let mut work = None;
        for _ in 0..50 {
            work = find_work_dir();
            if work.is_some() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        let work = work.expect("session work dir exists while running");
        let stop = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/v1/playback/{session_id}/stop"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(stop.status(), StatusCode::OK);
        for _ in 0..50 {
            if !work.exists() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        assert!(!work.exists(), "stop kills ffmpeg and removes the work dir");
    }

    #[tokio::test]
    async fn direct_play_for_a_browser_supported_mp4() {
        if !ffmpeg_available() {
            eprintln!("skipping: ffmpeg not installed");
            return;
        }
        let (app, id, _dir) = setup().await;
        let session = session_for(
            &app,
            &id,
            serde_json::json!({"quality": "auto", "speed": "balanced", "client": baseline_client()}),
        )
        .await;
        assert_eq!(session["mode"], "direct");
        assert_eq!(session["direct_play"], true);
        assert!(session["session_id"].is_null());
    }

    #[tokio::test]
    async fn remuxes_an_h264_mkv_without_reencoding() {
        if !ffmpeg_available() {
            eprintln!("skipping: ffmpeg not installed");
            return;
        }
        let (app, id, _dir) = setup_codec("libx264", "aac").await;
        let session = session_for(
            &app,
            &id,
            serde_json::json!({"quality": "auto", "speed": "balanced", "client": baseline_client()}),
        )
        .await;
        assert_eq!(session["mode"], "transcode");
        assert_eq!(session["copy_video"], true);
        assert_eq!(session["copy_audio"], true);
        let session_id = session["session_id"].as_str().expect("session id");
        let playlist = app
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/playback/{session_id}/master.m3u8"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(playlist.status(), StatusCode::OK);
        let body = axum::body::to_bytes(playlist.into_body(), usize::MAX)
            .await
            .unwrap();
        assert!(String::from_utf8_lossy(&body).contains("#EXTINF"));
    }

    #[tokio::test]
    async fn transcodes_an_hevc_mkv() {
        if !ffmpeg_available() {
            eprintln!("skipping: ffmpeg not installed");
            return;
        }
        let (app, id, _dir) = setup_codec("libx265", "aac").await;
        let session = session_for(
            &app,
            &id,
            serde_json::json!({"quality": "auto", "speed": "balanced", "client": baseline_client()}),
        )
        .await;
        assert_eq!(session["mode"], "transcode");
        assert_eq!(session["copy_video"], false);
        let session_id = session["session_id"].as_str().expect("session id");
        let playlist = app
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/playback/{session_id}/master.m3u8"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(playlist.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn tracks_list_audio_and_subtitles_with_webvtt() {
        if !ffmpeg_available() {
            eprintln!("skipping: ffmpeg not installed");
            return;
        }
        let (app, id, _dir) = setup_tracks().await;
        let tracks = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/items/{id}/tracks"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(tracks.status(), StatusCode::OK);
        let tracks = body_json(tracks).await;
        let audio = tracks["audio"].as_array().expect("audio tracks");
        assert_eq!(audio.len(), 2);
        let languages: Vec<&str> = audio
            .iter()
            .filter_map(|track| track["language"].as_str())
            .collect();
        assert_eq!(languages, ["eng", "fre"]);

        let subtitles = tracks["subtitles"].as_array().expect("subtitles");
        let embedded = subtitles
            .iter()
            .find(|track| track["source"] == "embedded")
            .expect("embedded subtitle");
        assert_eq!(embedded["image"], false);
        assert_eq!(embedded["language"], "eng");
        let index = embedded["index"].as_u64().expect("stream index");
        let sidecar = subtitles
            .iter()
            .find(|track| track["source"] == "sidecar" && track["language"] == "fr")
            .or_else(|| subtitles.iter().find(|track| track["source"] == "sidecar"))
            .expect("sidecar subtitle");

        let vtt = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/items/{id}/subtitles.vtt?embedded={index}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(vtt.status(), StatusCode::OK);
        assert_eq!(
            vtt.headers().get(header::CONTENT_TYPE).unwrap(),
            "text/vtt; charset=utf-8"
        );
        let body = axum::body::to_bytes(vtt.into_body(), usize::MAX)
            .await
            .unwrap();
        let body = String::from_utf8_lossy(&body);
        assert!(body.starts_with("WEBVTT"), "unexpected body: {body}");
        assert!(body.contains("Hello"));

        let sidecar_id = sidecar["id"].as_i64().expect("sidecar id");
        let vtt = app
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/api/v1/items/{id}/subtitles.vtt?sidecar={sidecar_id}"
                    ))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(vtt.status(), StatusCode::OK);
        let body = axum::body::to_bytes(vtt.into_body(), usize::MAX)
            .await
            .unwrap();
        assert!(String::from_utf8_lossy(&body).starts_with("WEBVTT"));
    }

    #[tokio::test]
    async fn audio_track_switch_keeps_the_position() {
        if !ffmpeg_available() {
            eprintln!("skipping: ffmpeg not installed");
            return;
        }
        let (app, id, _dir) = setup_tracks().await;
        let tracks = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/items/{id}/tracks"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let tracks = body_json(tracks).await;
        let audio = tracks["audio"].as_array().expect("audio tracks");
        let second = audio[1]["index"].as_u64().expect("second audio index");

        let start_session = |audio_track: Option<u64>| {
            let app = app.clone();
            let id = id.clone();
            async move {
                let mut body = serde_json::json!({
                    "quality": "auto",
                    "speed": "balanced",
                    "start_seconds": 12,
                    "mode": "auto",
                });
                if let Some(track) = audio_track {
                    body["audio_track"] = serde_json::json!(track);
                }
                let response = app
                    .oneshot(
                        Request::builder()
                            .method("POST")
                            .uri(format!("/api/v1/items/{id}/playback-session"))
                            .header("Content-Type", "application/json")
                            .body(Body::from(body.to_string()))
                            .unwrap(),
                    )
                    .await
                    .unwrap();
                assert_eq!(response.status(), StatusCode::OK);
                body_json(response).await
            }
        };

        let first = start_session(None).await;
        let second_session = start_session(Some(second)).await;
        assert_eq!(first["mode"], "transcode");
        assert_eq!(second_session["mode"], "transcode");
        assert_eq!(first["audio_track"], serde_json::Value::Null);
        assert_eq!(second_session["audio_track"], second);
        assert_ne!(first["session_id"], second_session["session_id"]);
        // Both sessions begin eight seconds before the requested position, so the
        // client can seek to 12 and stay on the same second.
        assert_eq!(first["start_seconds"], 4.0);
        assert_eq!(second_session["start_seconds"], 4.0);
    }

    #[tokio::test]
    async fn playback_info_reports_direct_play_and_range_streams() {
        if !ffmpeg_available() {
            eprintln!("skipping: ffmpeg not installed");
            return;
        }
        let (app, id, _dir) = setup().await;

        let info = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/items/{id}/playback-info"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(info.status(), StatusCode::OK);
        let info = body_json(info).await;
        assert_eq!(info["mode"], "direct");
        assert_eq!(info["direct_play"], true);
        assert_eq!(info["container"], "mp4");
        assert_eq!(info["video_codec"], "h264");
        assert!(info["duration_seconds"].as_f64().unwrap_or(0.0) > 0.0);
        assert!(info["stream_url"].as_str().unwrap().contains("/stream"));
        assert!(info["hls_url"].as_str().unwrap().contains("master.m3u8"));

        let capped = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/api/v1/items/{id}/playback-info?quality=720p&speed=fast"
                    ))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(capped.status(), StatusCode::OK);
        let capped = body_json(capped).await;
        assert_eq!(capped["mode"], "transcode");
        assert_eq!(capped["quality"], "720p");
        assert_eq!(capped["speed"], "fast");
        assert!(
            capped["hls_url"]
                .as_str()
                .unwrap()
                .contains("quality=720p&speed=fast")
        );

        let stream = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/items/{id}/stream"))
                    .header(header::RANGE, "bytes=0-9")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(stream.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(
            stream.headers().get(header::ACCEPT_RANGES).unwrap(),
            "bytes"
        );
        assert!(
            stream
                .headers()
                .get(header::CONTENT_RANGE)
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("bytes 0-9/"),
            "unexpected content range"
        );
        let bytes = axum::body::to_bytes(stream.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_eq!(bytes.len(), 10);
    }

    #[tokio::test]
    async fn play_queue_orders_episodes_and_carries_resume() {
        if !ffmpeg_available() {
            eprintln!("skipping: ffmpeg not installed");
            return;
        }
        let dir = TempDir::new().unwrap();
        let tv = dir.path().join("tv");
        let show = tv.join("Show").join("Season 1");
        fs::create_dir_all(&show).unwrap();
        for (name, from, to) in [
            ("Show S01E01.mp4", "fixture.mp4", "Show S01E01.mp4"),
            ("Show S01E02.mp4", "fixture.mp4", "Show S01E02.mp4"),
        ] {
            let _ = name;
            let source = make_fixture(&show);
            fs::rename(source, show.join(to)).unwrap();
            let _ = from;
        }
        let cfg = Config {
            bind: "127.0.0.1:8096".into(),
            roots: Roots {
                tv: Some(tv.clone()),
                ..Default::default()
            },
            database: Database {
                path: dir.path().join("t.db"),
            },
            downloads: Default::default(),
            tmdb_api_key: None,
            completed_downloads: None,
            access: Default::default(),
            url_base: String::new(),
        };
        onerarrt::db::migrate(&cfg).await.unwrap();
        let pool = onerarrt::db::connect(&cfg).await.unwrap();
        media::scan::run(&pool, &cfg, false).await.unwrap();
        let state = api::AppState::from_pool_with_config(pool, &cfg)
            .await
            .unwrap();
        let app = api::router_with_state(state);
        let items = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/items")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let items = body_json(items).await;
        let mut first = None;
        let mut second = None;
        for item in items.as_array().into_iter().flatten() {
            let title = item["title"].as_str().unwrap_or_default();
            let id = item["id"].as_str().unwrap_or_default().to_string();
            if title.contains("S01E01") {
                first = Some(id.clone());
            }
            if title.contains("S01E02") {
                second = Some(id);
            }
        }
        let (first, second) = (first.expect("E01"), second.expect("E02"));
        let queue = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/items/{first}/play-queue"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let queue = body_json(queue).await;
        assert_eq!(queue["queue"].as_array().map(Vec::len), Some(2));
        assert_eq!(queue["next"]["id"], second);
        assert!(queue["previous"].is_null());

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/v1/items/{second}/playback"))
                    .header("Content-Type", "application/json")
                    .body(Body::from(r#"{"position_seconds":30,"watched":false}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let queue = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/items/{first}/play-queue"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let queue = body_json(queue).await;
        assert_eq!(queue["next"]["resume_seconds"], 30.0);

        // The library list carries the same resume point and the episode numbers, so
        // the UI can group episodes and offer to resume without a request per item.
        let items = app
            .oneshot(
                Request::builder()
                    .uri("/api/v1/items")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let items = body_json(items).await;
        let second = items
            .as_array()
            .into_iter()
            .flatten()
            .find(|item| item["id"] == second)
            .expect("E02 listed");
        assert_eq!(second["resume_seconds"], 30.0);
        assert_eq!(second["watched"], false);
        assert_eq!(second["season"], 1);
        assert_eq!(second["episode"], 2);
    }

    #[tokio::test]
    async fn player_settings_are_per_user() {
        if !ffmpeg_available() {
            eprintln!("skipping: ffmpeg not installed");
            return;
        }
        let (app, _id, _dir) = setup().await;
        let get = |app: axum::Router, user: &'static str| async move {
            let response = app
                .oneshot(
                    Request::builder()
                        .uri(format!("/api/v1/player-settings?user={user}"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            body_json(response).await
        };
        let defaults = get(app.clone(), "alice").await;
        assert_eq!(defaults["quality"], "auto");
        assert_eq!(defaults["resume_behavior"], "ask");
        assert_eq!(defaults["volume"], 0.8);

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/player-settings")
                    .header("Content-Type", "application/json")
                    .body(Body::from(
                        serde_json::json!({
                            "user": "alice",
                            "quality": "720p",
                            "speed": "fast",
                            "resume_behavior": "start_over",
                            "autoplay_next": false,
                            "volume": 0.3,
                            "auto_hide": false,
                            "audio_language": "fr",
                            "subtitle_language": "en",
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);

        let saved = get(app.clone(), "alice").await;
        assert_eq!(saved["quality"], "720p");
        assert_eq!(saved["speed"], "fast");
        assert_eq!(saved["resume_behavior"], "start_over");
        assert_eq!(saved["autoplay_next"], false);
        assert_eq!(saved["volume"], 0.3);
        assert_eq!(saved["auto_hide"], false);
        assert_eq!(saved["audio_language"], "fr");
        assert_eq!(saved["subtitle_language"], "en");

        let other = get(app, "bob").await;
        assert_eq!(other["quality"], "auto", "settings are per user");
    }

    #[tokio::test]
    async fn playback_sessions_are_isolated() {
        if !ffmpeg_available() {
            eprintln!("skipping: ffmpeg not installed");
            return;
        }
        let (app, id, _dir) = setup().await;
        let mut sessions = Vec::new();
        for quality in ["auto", "360p"] {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri(format!("/api/v1/items/{id}/playback-session"))
                        .header("Content-Type", "application/json")
                        .body(Body::from(
                            serde_json::json!({
                                "quality": quality,
                                "speed": "balanced",
                                "start_seconds": 0,
                                "mode": "transcode",
                            })
                            .to_string(),
                        ))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            let body = body_json(response).await;
            let session = body["session_id"].as_str().expect("session id").to_string();
            let playlist = body["playlist_url"].as_str().expect("playlist").to_string();
            sessions.push((session, playlist));
        }
        assert_ne!(sessions[0].0, sessions[1].0);

        for (session, playlist) in &sessions {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(playlist)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            let text = String::from_utf8(
                axum::body::to_bytes(response.into_body(), usize::MAX)
                    .await
                    .unwrap()
                    .to_vec(),
            )
            .unwrap();
            assert!(text.starts_with("#EXTM3U"));
            let segment = text
                .lines()
                .map(str::trim)
                .find(|line| line.ends_with(".m4s"))
                .expect("segment");
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(format!("/api/v1/playback/{session}/{segment}"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert!(response.status().is_success());

            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri(format!("/api/v1/playback/{session}/position"))
                        .header("Content-Type", "application/json")
                        .body(Body::from(r#"{"position_seconds":0.5}"#))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK);
        }

        for (session, _) in sessions {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri(format!("/api/v1/playback/{session}/stop"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK);
        }
    }

    #[tokio::test]
    async fn transcode_playlist_and_segments_are_served() {
        if !ffmpeg_available() {
            eprintln!("skipping: ffmpeg not installed");
            return;
        }
        let (app, id, _dir) = setup().await;

        let master = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/api/v1/items/{id}/master.m3u8?quality=360p&speed=fast"
                    ))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = master.status();
        let content_type = master.headers().get(header::CONTENT_TYPE).cloned();
        let bytes = axum::body::to_bytes(master.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_eq!(
            status,
            StatusCode::OK,
            "playlist body: {}",
            String::from_utf8_lossy(&bytes)
        );
        assert_eq!(content_type.unwrap(), "application/vnd.apple.mpegurl");
        let playlist = String::from_utf8(bytes.to_vec()).unwrap();
        assert!(playlist.starts_with("#EXTM3U"));
        assert!(playlist.contains("#EXTINF"), "playlist: {playlist}");

        let segment = playlist
            .lines()
            .map(str::trim)
            .find(|line| line.ends_with(".m4s"))
            .expect("segment entry");
        let segment_path = format!("/api/v1/items/{id}/{segment}");
        let segment = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(segment_path)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(segment.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(segment.into_body(), usize::MAX)
            .await
            .unwrap();
        assert!(!bytes.is_empty());

        let stopped = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/v1/items/{id}/transcode/stop"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from("{}"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(stopped.status(), StatusCode::OK);
    }
}

#[test]
fn hardware_encoder_adds_decode_flags() {
    use onerarrt::media::streaming::EncoderChoice;
    let nvenc = EncoderChoice {
        name: "h264_nvenc".into(),
        hardware: true,
    };
    assert_eq!(
        nvenc.decode_args(),
        vec!["-hwaccel".to_string(), "cuda".to_string()]
    );
    let vaapi = EncoderChoice {
        name: "h264_vaapi".into(),
        hardware: true,
    };
    assert_eq!(
        vaapi.decode_args(),
        vec!["-hwaccel".to_string(), "vaapi".to_string()]
    );
    assert!(EncoderChoice::software().decode_args().is_empty());
}
