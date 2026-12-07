#![cfg(feature = "media")]
use onerarrt::import::{self, Mode};
use std::fs;
use tempfile::TempDir;

#[test]
fn atomic_transfer_no_overwrite() {
    let dir = TempDir::new().unwrap();
    let src = dir.path().join("src.txt");
    let dst = dir.path().join("dst.txt");
    fs::write(&src, b"new").unwrap();
    fs::write(&dst, b"old").unwrap();
    import::atomic_transfer(&src, &dst, Mode::Copy, false).unwrap();
    // dst unchanged, new file suffixed
    assert_eq!(fs::read_to_string(&dst).unwrap(), "old");
    assert!(dir.path().join("dst - 2.txt").exists());
}

#[test]
fn trash_moves() {
    let dir = TempDir::new().unwrap();
    let f = dir.path().join("x.txt");
    fs::write(&f, b"x").unwrap();
    let trash = dir.path().join("trash");
    let dest = import::trash(&f, &trash).unwrap();
    assert!(!f.exists());
    assert!(dest.exists());
}

#[test]
fn dry_run_no_file() {
    let dir = TempDir::new().unwrap();
    let src = dir.path().join("src.txt");
    let dst = dir.path().join("dst.txt");
    fs::write(&src, b"new").unwrap();
    import::atomic_transfer(&src, &dst, Mode::Copy, true).unwrap();
    assert!(!dst.exists());
}
