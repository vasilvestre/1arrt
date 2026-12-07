use clap::{Parser, Subcommand};
use std::path::PathBuf;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::prelude::*;

#[cfg(feature = "jemalloc")]
#[global_allocator]
static GLOBAL: tikv_jemallocator::Jemalloc = tikv_jemallocator::Jemalloc;

#[cfg(feature = "media")]
use onerarrt::import;
#[cfg(feature = "media")]
use onerarrt::media;
use onerarrt::{config, db, web};

#[derive(Parser)]
#[command(name = "onerarrt", version, about = "All-in-one media server")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Run the HTTP server.
    Serve {
        #[arg(long)]
        config: Option<String>,
        /// Comma-separated feature flags to enable at runtime (media, arr, platform).
        #[arg(long, value_delimiter = ',')]
        features: Vec<String>,
    },
    #[cfg(feature = "media")]
    /// Scan configured roots and update the index.
    Scan {
        #[arg(long)]
        config: Option<String>,
        #[arg(long)]
        json: bool,
    },
    #[cfg(feature = "media")]
    /// Rebuild the entire catalog from disk.
    RebuildIndex {
        #[arg(long)]
        config: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Run pending database migrations.
    Migrate {
        #[arg(long)]
        config: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Back up the database and config to a directory.
    Backup {
        #[arg(long)]
        config: Option<String>,
        /// Destination directory for the snapshot.
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Replace the database with a backup file, then run migrations.
    Restore {
        #[arg(long)]
        config: Option<String>,
        /// Backup database file to restore.
        #[arg(long)]
        from: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Import a Sonarr, Radarr, Prowlarr or Jellyfin export or database.
    #[cfg(feature = "media")]
    ImportLegacy {
        #[arg(long)]
        config: Option<String>,
        /// Source app: sonarr, radarr, prowlarr or jellyfin.
        #[arg(long)]
        source: String,
        /// JSON export, SQLite database, or Jellyfin's Jellyfin.Plugin.Tmdb.xml.
        #[arg(long)]
        file: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Run health checks and print a JSON report.
    Doctor {
        #[arg(long)]
        config: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Print the loaded configuration with secrets redacted.
    Config {
        #[arg(long)]
        config: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Print the HTTP route table.
    Routes {
        #[arg(long)]
        config: Option<String>,
    },
    /// Query the SQLite database.
    Db {
        #[arg(long)]
        config: Option<String>,
        /// SQL to run. Defaults to listing tables.
        #[arg(long)]
        sql: Option<String>,
        #[arg(long, default_value_t = 100)]
        limit: usize,
        #[arg(long)]
        write: bool,
    },
    /// Run an MCP server over stdio.
    Mcp {
        #[arg(long)]
        config: Option<String>,
        #[arg(long)]
        allow_writes: bool,
        /// Talk to a running server instead of opening the database.
        #[arg(long)]
        url: Option<String>,
        /// API key for `--url`; defaults to ONERARRT_API_KEY.
        #[arg(long)]
        api_key: Option<String>,
    },
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let filter = EnvFilter::from_default_env().add_directive("info".parse()?);
    // The buffer layer runs alongside the normal stdout formatter: both see
    // every event, so `GET /api/v1/debug/logs` is additive, not a replacement.
    let buffer_layer = onerarrt::logs::BufferLayer::new(onerarrt::logs::LogBuffer::global());
    if std::env::var("ONERARRT_LOG_FORMAT").as_deref() == Ok("json") {
        tracing_subscriber::registry()
            .with(filter)
            .with(tracing_subscriber::fmt::layer().json())
            .with(buffer_layer)
            .init();
    } else {
        tracing_subscriber::registry()
            .with(filter)
            .with(tracing_subscriber::fmt::layer())
            .with(buffer_layer)
            .init();
    }

    let cli = Cli::parse();
    match cli.command {
        Commands::Serve { config, features } => {
            if !features.is_empty() {
                unsafe {
                    std::env::set_var("ONERARRT_FEATURES", features.join(","));
                }
            }
            let cfg = config::load(config.as_deref())?;
            db::migrate(&cfg).await?;
            web::serve(cfg).await
        }
        #[cfg(feature = "media")]
        Commands::Scan { config, json } => {
            let cfg = config::load(config.as_deref())?;
            db::migrate(&cfg).await?;
            let pool = db::connect(&cfg).await?;
            media::scan::run(&pool, &cfg, false).await?;
            if json {
                println!("{}", serde_json::json!({"ok": true, "action": "scan"}));
            }
            Ok(())
        }
        #[cfg(feature = "media")]
        Commands::RebuildIndex { config, json } => {
            let cfg = config::load(config.as_deref())?;
            db::migrate(&cfg).await?;
            let pool = db::connect(&cfg).await?;
            // disposable index: drop tables then rebuild
            db::reset_catalog(&pool).await?;
            media::scan::run(&pool, &cfg, true).await?;
            if json {
                println!(
                    "{}",
                    serde_json::json!({"ok": true, "action": "rebuild_index"})
                );
            }
            Ok(())
        }
        Commands::Migrate { config, json } => {
            let cfg = config::load(config.as_deref())?;
            db::migrate(&cfg).await?;
            if json {
                println!("{}", serde_json::json!({"ok": true, "action": "migrate"}));
            }
            Ok(())
        }
        Commands::Backup { config, out, json } => {
            let cfg = config::load(config.as_deref())?;
            db::migrate(&cfg).await?;
            let snapshot = db::backup(&cfg, &out).await?;
            if json {
                println!(
                    "{}",
                    serde_json::json!({"ok": true, "action": "backup", "path": snapshot})
                );
            } else {
                println!("backup written to {}", snapshot.display());
            }
            Ok(())
        }
        Commands::Restore { config, from, json } => {
            let cfg = config::load(config.as_deref())?;
            let safety = db::restore(&cfg, &from).await?;
            if json {
                println!(
                    "{}",
                    serde_json::json!({"ok": true, "action": "restore", "from": from, "safety_copy": safety})
                );
            } else {
                if let Some(path) = &safety {
                    println!("previous database saved to {}", path.display());
                }
                println!("restored database from {}", from.display());
            }
            Ok(())
        }
        #[cfg(feature = "media")]
        Commands::ImportLegacy {
            config,
            source,
            file,
            json,
        } => {
            let cfg = config::load(config.as_deref())?;
            db::migrate(&cfg).await?;
            let pool = db::connect(&cfg).await?;
            let kind = match source.to_ascii_lowercase().as_str() {
                "sonarr" => import::legacy::LegacyKind::Sonarr,
                "radarr" => import::legacy::LegacyKind::Radarr,
                "prowlarr" => import::legacy::LegacyKind::Prowlarr,
                "jellyfin" => import::legacy::LegacyKind::Jellyfin,
                other => anyhow::bail!(
                    "unknown source '{other}': use sonarr, radarr, prowlarr or jellyfin"
                ),
            };
            let summary = import::legacy::import(&pool, kind, &file).await?;
            if json {
                println!(
                    "{}",
                    serde_json::json!({
                        "ok": true,
                        "action": "import_legacy",
                        "source": source,
                        "items": summary.items,
                        "indexers": summary.indexers,
                        "profiles": summary.profiles,
                        "custom_formats": summary.custom_formats,
                        "users": summary.users,
                        "watched": summary.watched,
                        "download_clients": summary.download_clients,
                        "root_folders": summary.root_folders,
                        "settings": summary.settings,
                        "skipped": summary.skipped
                    })
                );
            } else {
                println!(
                    "imported {} items, {} indexers, {} profiles, {} custom formats, {} users, {} watched states, {} download clients, {} root folders, {} settings and {} skipped rows from {}",
                    summary.items,
                    summary.indexers,
                    summary.profiles,
                    summary.custom_formats,
                    summary.users,
                    summary.watched,
                    summary.download_clients,
                    summary.root_folders,
                    summary.settings,
                    summary.skipped,
                    source
                );
            }
            Ok(())
        }
        Commands::Doctor { config, json: _ } => {
            let cfg = config::load(config.as_deref())?;
            let mut checks = serde_json::Map::new();

            // database
            let db_ok = match db::connect(&cfg).await {
                Ok(pool) => sqlx::query_scalar::<_, i64>("SELECT 1")
                    .fetch_one(&pool)
                    .await
                    .is_ok(),
                Err(_) => false,
            };
            checks.insert("database".into(), serde_json::json!(db_ok));

            // roots
            let mut roots = serde_json::Map::new();
            for (name, path) in [
                ("movies", cfg.roots.movies.clone()),
                ("tv", cfg.roots.tv.clone()),
                ("anime", cfg.roots.anime.clone()),
                ("music", cfg.roots.music.clone()),
                ("trash", cfg.roots.trash.clone()),
            ] {
                roots.insert(
                    name.into(),
                    serde_json::json!(path.map(|p| p.exists()).unwrap_or(false)),
                );
            }
            checks.insert("roots".into(), serde_json::Value::Object(roots));

            let ffmpeg_ok = std::process::Command::new(onerarrt::ffmpeg::program())
                .arg("-version")
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            checks.insert("ffmpeg".into(), serde_json::json!(ffmpeg_ok));

            checks.insert(
                "tmdb_configured".into(),
                serde_json::json!(cfg.tmdb_api_key.is_some()),
            );
            checks.insert(
                "qbittorrent_configured".into(),
                serde_json::json!(cfg.downloads.qbittorrent.is_some()),
            );

            let report = serde_json::json!({ "checks": checks });
            println!("{}", serde_json::to_string_pretty(&report).unwrap());
            Ok(())
        }
        Commands::Config { config, json: _ } => {
            let cfg = config::load(config.as_deref())?;
            let report = serde_json::json!({
                "bind": cfg.bind,
                "url_base": cfg.url_base,
                "access": cfg.access.as_ref().map(|a| serde_json::json!({
                    "listen": a.listen,
                    "allow_ips": a.allow_ips,
                    "trusted_proxies": a.trusted_proxies,
                    "basic_user": a.basic_user,
                    "basic_hash": a.basic_hash.as_ref().map(|_| "***redacted***"),
                    "basic_jellyfin": a.basic_jellyfin,
                })),
                "database": { "path": cfg.database.path },
                "roots": cfg.roots,
                "completed_downloads": cfg.completed_downloads,
                "tmdb_api_key": cfg.tmdb_api_key.as_ref().map(|_| "***redacted***"),
                "downloads": {
                    "qbittorrent": cfg.downloads.qbittorrent.as_ref().map(|q| serde_json::json!({
                        "url": q.url,
                        "username": q.username,
                        "password": "***redacted***",
                    }))
                }
            });
            println!("{}", serde_json::to_string_pretty(&report).unwrap());
            Ok(())
        }
        Commands::Routes { config: _ } => {
            let routes = vec![
                "GET /healthz",
                "GET /readyz",
                "GET /metrics",
                "GET /api/v1/version",
                "GET /api/v1/whoami",
                "GET /api/v1/capabilities",
                "GET /api/v1/debug/config",
                "GET /api/v1/settings/access",
                "POST /api/v1/settings/access",
                "POST /api/v1/settings/access/reset",
                "GET /api/v1/debug/routes",
                "GET /api/v1/debug/schema",
                "GET /api/v1/debug/logs",
            ];
            for route in routes {
                println!("{}", route);
            }
            Ok(())
        }
        Commands::Db {
            config,
            sql,
            limit,
            write,
        } => {
            let cfg = config::load(config.as_deref())?;
            db::migrate(&cfg).await?;
            let pool = db::connect(&cfg).await?;
            let sql = sql.unwrap_or_else(|| {
                "SELECT name, sql FROM sqlite_master WHERE type='table' ORDER BY name".to_string()
            });
            let upper = sql.trim_start().to_uppercase();
            let read_only = upper.starts_with("SELECT")
                || upper.starts_with("PRAGMA")
                || upper.starts_with("WITH")
                || upper.starts_with("EXPLAIN");
            if !write && !read_only {
                anyhow::bail!("refusing write SQL without --write");
            }
            let rows = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
                .fetch_all(&pool)
                .await?;
            let mut out = Vec::new();
            for row in rows.into_iter().take(limit) {
                out.push(row_to_json(&row));
            }
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!(out)).unwrap()
            );
            Ok(())
        }
        Commands::Mcp {
            config,
            allow_writes,
            url,
            api_key,
        } => {
            let cfg = config::load(config.as_deref())?;
            onerarrt::mcp::serve(cfg, allow_writes, url, api_key).await
        }
    }
}

fn row_to_json(row: &sqlx::sqlite::SqliteRow) -> serde_json::Value {
    use sqlx::{Column, Row};
    let mut obj = serde_json::Map::new();
    for col in row.columns() {
        let name = col.name().to_string();
        let value = if let Ok(v) = row.try_get::<i64, _>(name.as_str()) {
            serde_json::json!(v)
        } else if let Ok(v) = row.try_get::<f64, _>(name.as_str()) {
            serde_json::json!(v)
        } else if let Ok(v) = row.try_get::<String, _>(name.as_str()) {
            serde_json::json!(v)
        } else if let Ok(v) = row.try_get::<bool, _>(name.as_str()) {
            serde_json::json!(v)
        } else {
            serde_json::Value::Null
        };
        obj.insert(name, value);
    }
    serde_json::Value::Object(obj)
}
