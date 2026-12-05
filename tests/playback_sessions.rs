use onerarrt::streaming::{PlaybackService, Quality, Speed};
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;

fn ffmpeg_available() -> bool {
    Command::new("ffmpeg")
        .arg("-version")
        .output()
        .map(|output| output.status.success())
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
            "testsrc=duration=6:size=320x240:rate=30",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=1000:duration=6",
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

#[tokio::test]
async fn two_sessions_for_one_item_coexist() {
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg not installed");
        return;
    }
    let fixture_dir = TempDir::new().unwrap();
    let input = make_fixture(fixture_dir.path());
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
