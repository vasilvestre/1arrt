#![cfg(feature = "media")]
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
        access: None,
        url_base: String::new(),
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

#[tokio::test]
async fn scan_skips_excluded_paths() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().join("movies");
    fs::create_dir_all(root.join("Keep (2020)")).unwrap();
    fs::create_dir_all(root.join("Skip (2021)")).unwrap();
    fs::write(root.join("Keep (2020)/Keep (2020).mkv"), b"data").unwrap();
    fs::write(root.join("Skip (2021)/Skip (2021).mkv"), b"data").unwrap();

    let cfg = Config {
        bind: "127.0.0.1:8096".into(),
        roots: Roots {
            movies: Some(root.clone()),
            ..Default::default()
        },
        database: onerarrt::config::Database {
            path: dir.path().join("exclusions.db"),
        },
        downloads: Default::default(),
        tmdb_api_key: None,
        access: None,
        url_base: String::new(),
        completed_downloads: None,
    };
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    db::save_library_root(&pool, "movies", &root.to_string_lossy())
        .await
        .unwrap();
    sqlx::query("INSERT INTO exclusions (pattern) VALUES ('Skip')")
        .execute(&pool)
        .await
        .unwrap();
    media::scan::run(&pool, &cfg, false).await.unwrap();
    let titles: Vec<String> = sqlx::query_scalar("SELECT title FROM media_items")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(titles, vec!["Keep (2020)".to_string()]);
}

#[tokio::test]
async fn scan_records_subtitle_sidecars() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().join("movies");
    fs::create_dir_all(root.join("Sub (2020)")).unwrap();
    fs::write(root.join("Sub (2020)/Sub (2020).mkv"), b"data").unwrap();
    fs::write(
        root.join("Sub (2020)/Sub (2020).en.srt"),
        b"1\n00:00:00,000 --> 00:00:01,000\nhi\n",
    )
    .unwrap();

    let cfg = Config {
        bind: "127.0.0.1:8096".into(),
        roots: Roots {
            movies: Some(root.clone()),
            ..Default::default()
        },
        database: onerarrt::config::Database {
            path: dir.path().join("subs.db"),
        },
        downloads: Default::default(),
        tmdb_api_key: None,
        access: None,
        url_base: String::new(),
        completed_downloads: None,
    };
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    media::scan::run(&pool, &cfg, false).await.unwrap();
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM subtitles WHERE format='srt'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
    let media_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM media_items")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(media_count, 1);
}

#[tokio::test]
async fn scan_imports_nfo_genres_and_people() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().join("movies");
    fs::create_dir_all(root.join("Nfo (2020)")).unwrap();
    fs::write(root.join("Nfo (2020)/Nfo (2020).mkv"), b"data").unwrap();
    fs::write(
        root.join("Nfo (2020)/movie.nfo"),
        b"<movie><genre>Action</genre><actor><name>Keanu</name></actor></movie>",
    )
    .unwrap();

    let cfg = Config {
        bind: "127.0.0.1:8096".into(),
        roots: Roots {
            movies: Some(root.clone()),
            ..Default::default()
        },
        database: onerarrt::config::Database {
            path: dir.path().join("nfo.db"),
        },
        downloads: Default::default(),
        tmdb_api_key: None,
        access: None,
        url_base: String::new(),
        completed_downloads: None,
    };
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    media::scan::run(&pool, &cfg, false).await.unwrap();
    let genre_links: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM item_genres")
        .fetch_one(&pool)
        .await
        .unwrap();
    let person_links: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM item_persons")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(genre_links, 1);
    assert_eq!(person_links, 1);
}

#[tokio::test]
async fn watch_polling_triggers_scan() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().join("movies");
    fs::create_dir_all(&root).unwrap();
    let cfg = Config {
        bind: "127.0.0.1:8096".into(),
        roots: Roots {
            movies: Some(root.clone()),
            ..Default::default()
        },
        database: onerarrt::config::Database {
            path: dir.path().join("watch.db"),
        },
        downloads: Default::default(),
        tmdb_api_key: None,
        access: None,
        url_base: String::new(),
        completed_downloads: None,
    };
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    sqlx::query("UPDATE watch_state SET interval_seconds = 1, last_run = NULL WHERE id = 1")
        .execute(&pool)
        .await
        .unwrap();
    fs::write(root.join("Watched.mkv"), b"data").unwrap();
    media::watch::run_due(&pool, &cfg).await;
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM media_items")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
    let last_run: Option<String> =
        sqlx::query_scalar("SELECT last_run FROM watch_state WHERE id=1")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(last_run.is_some());

    sqlx::query("UPDATE watch_state SET interval_seconds = 0 WHERE id = 1")
        .execute(&pool)
        .await
        .unwrap();
    fs::write(root.join("Ignored.mkv"), b"data").unwrap();
    media::watch::run_due(&pool, &cfg).await;
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM media_items")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
}

#[tokio::test]
async fn a_second_file_in_a_movie_folder_becomes_a_copy_of_one_item() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().join("movies");
    let folder = root.join("Foo (2020)");
    fs::create_dir_all(&folder).unwrap();
    fs::write(
        folder.join("Foo (2020) [Bluray-1080p]-GROUP.mkv"),
        b"english",
    )
    .unwrap();
    fs::write(
        folder.join("Foo (2020) [Bluray-1080p]-GROUP 2.mkv"),
        b"latino",
    )
    .unwrap();

    let cfg = Config {
        bind: "127.0.0.1:8096".into(),
        roots: Roots {
            movies: Some(root.clone()),
            ..Default::default()
        },
        database: onerarrt::config::Database {
            path: dir.path().join("t.db"),
        },
        downloads: Default::default(),
        tmdb_api_key: None,
        access: None,
        url_base: String::new(),
        completed_downloads: None,
    };
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    media::scan::run(&pool, &cfg, false).await.unwrap();

    let items: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM media_items")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(items, 1, "one movie folder is one library entry");
    let copies: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM media_item_copies")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(copies, 1, "the second file is a copy of that entry");
}
