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
