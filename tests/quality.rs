use onerarrt::indexers::Release;
use onerarrt::quality::{builtin_profile, rank};

fn release(title: &str) -> Release {
    Release {
        title: title.to_string(),
        download_url: "https://indexer.test/download/1".to_string(),
        size: 5_000_000_000,
        indexer: "test".to_string(),
        quality_hint: None,
        magnet: None,
    }
}

#[test]
fn deterministic_ranking() {
    let profile = builtin_profile("hd-1080p").unwrap();
    let releases = vec![
        release("Movie.2020.1080p.BluRay.x264-GROUP"),
        release("Movie.2020.1080p.BluRay.x265-GROUP"),
    ];
    let ranked = rank(&profile, &releases);
    assert_eq!(ranked[0].0.title, "Movie.2020.1080p.BluRay.x265-GROUP");
    assert!(ranked[0].1.rejected.is_none());
    assert_eq!(ranked[0].1.total, 25);
}
