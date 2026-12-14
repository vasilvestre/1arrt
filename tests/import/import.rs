#![cfg(feature = "media")]
use onerarrt::domain::MediaKind;
use onerarrt::import::{self, Claim, Mode};
use onerarrt::importer::{self, ImportMetadata, ImportRequest, ImportStatus};
use std::fs;
use std::sync::{Arc, Barrier};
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
fn claim_destination_has_one_winner() {
    let dir = TempDir::new().unwrap();
    let src = dir.path().join("src.txt");
    let dst = dir.path().join("dst.txt");
    fs::write(&src, b"new").unwrap();
    let barrier = Arc::new(Barrier::new(2));
    let handles: Vec<_> = (0..2)
        .map(|_| {
            let (src, dst, barrier) = (src.clone(), dst.clone(), barrier.clone());
            std::thread::spawn(move || {
                barrier.wait();
                import::claim_destination(&src, &dst, Mode::HardlinkPreferred).unwrap()
            })
        })
        .collect();
    let claims: Vec<Claim> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    assert_eq!(
        claims
            .iter()
            .filter(|c| matches!(c, Claim::Written(_)))
            .count(),
        1
    );
    assert_eq!(
        claims
            .iter()
            .filter(|c| matches!(c, Claim::Occupied))
            .count(),
        1
    );
}

#[test]
fn concurrent_identical_imports_yield_one_import_one_duplicate() {
    for _ in 0..10 {
        let dir = TempDir::new().unwrap();
        let completed = dir.path().join("completed");
        let root = dir.path().join("movies");
        fs::create_dir_all(&completed).unwrap();
        let source = completed.join("Movie Name (2024) 1080p.mkv");
        fs::write(&source, b"video bytes").unwrap();
        let metadata = ImportMetadata {
            title: "Movie Name".to_string(),
            year: Some(2024),
            ..Default::default()
        };
        let barrier = Arc::new(Barrier::new(2));
        let handles: Vec<_> = (0..2)
            .map(|_| {
                let (source, root, metadata, barrier) = (
                    source.clone(),
                    root.clone(),
                    metadata.clone(),
                    barrier.clone(),
                );
                std::thread::spawn(move || {
                    let request = ImportRequest::new(&source, &root, MediaKind::Movie, &metadata);
                    barrier.wait();
                    importer::import(&request)
                })
            })
            .collect();
        let reports: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        let imported = reports
            .iter()
            .filter(|r| r.status == ImportStatus::Imported)
            .count();
        let duplicates = reports
            .iter()
            .filter(|r| r.status == ImportStatus::Duplicate)
            .count();
        assert_eq!((imported, duplicates), (1, 1), "reports: {reports:?}");
        let mut files = Vec::new();
        for entry in walkdir(&root) {
            files.push(entry);
        }
        assert_eq!(files.len(), 1, "unexpected extra files: {files:?}");
        assert_eq!(fs::read(&files[0]).unwrap(), b"video bytes");
    }
}

/// Collect regular files under `root` without a dependency.
fn walkdir(root: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(root) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(walkdir(&path));
        } else {
            out.push(path);
        }
    }
    out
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
