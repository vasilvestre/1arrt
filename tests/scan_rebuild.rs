use onerarrt::config::{Config, Roots};
use onerarrt::db;
use onerarrt::media;
use std::fs;
use tempfile::TempDir;

#[tokio::test]
async fn rebuild_index_identical() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().join("movies");
    fs::create_dir_all(root.join("Foo (2020)")).unwrap();
    fs::write(root.join("Foo (2020)/Foo (2020).mkv"), b"data").unwrap();

    let db_path = dir.path().join("t.db");
    let cfg = Config {
        bind: "127.0.0.1:8096".into(),
        roots: Roots {
            movies: Some(root.clone()),
            ..Default::default()
        },
        database: onerarrt::config::Database {
            path: db_path.clone(),
        },
        downloads: Default::default(),
        tmdb_api_key: None,
        completed_downloads: None,
    };
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    media::scan::run(&pool, &cfg, false).await.unwrap();

    let count1: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM media_items")
        .fetch_one(&pool)
        .await
        .unwrap();

    // delete db
    drop(pool);
    let _ = fs::remove_file(&db_path);
    let _ = fs::remove_file(dir.path().join("t.db-wal"));
    let _ = fs::remove_file(dir.path().join("t.db-shm"));

    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    // rebuild
    db::reset_catalog(&pool).await.unwrap();
    media::scan::run(&pool, &cfg, true).await.unwrap();

    let count2: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM media_items")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count1, count2);
    assert_eq!(count1, 1);
}
