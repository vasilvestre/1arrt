//! Tear model for concurrent import scans.
//!
//! The real API router runs in-process over a fresh SQLite database and a
//! temporary library. A step runs one or two `POST /api/v1/import/scan` calls,
//! which is what the webhook and the poller both trigger. The invariant: one
//! completed file yields one `imported` history row and never a `failed` row.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use onerarrt::api::{AppState, router_with_state};
use onerarrt::config::{Config, Database, Downloads, Roots};
use onerarrt::db::{self, SqlitePool};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;
use tear_host::{
    Choice, Failure, Host, HostCtx, Hosts, Sent, Test, TestInfo, World, serve_tests,
};
use tempfile::TempDir;
use tower::ServiceExt;

const FILE_NAME: &str = "Movie Name (2024) 1080p.mkv";
const CONTENT: &[u8] = b"pilot video bytes";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ScanAction {
    Scan,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ScanReply {
    Reports { statuses: Vec<String> },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ScanState {
    pub scans: usize,
}

pub struct PilotApp {
    rt: tokio::runtime::Runtime,
    router: Router,
    pool: SqlitePool,
    dir: TempDir,
}

fn failure(what: impl std::fmt::Display) -> Failure {
    Failure::assert("pilot", what.to_string())
}

impl PilotApp {
    fn open() -> Result<Self, Failure> {
        let dir = TempDir::new().map_err(failure)?;
        let completed = dir.path().join("completed");
        let movies = dir.path().join("movies");
        let tv = dir.path().join("tv");
        std::fs::create_dir_all(&completed).map_err(failure)?;
        std::fs::create_dir_all(&movies).map_err(failure)?;
        std::fs::create_dir_all(&tv).map_err(failure)?;
        std::fs::write(completed.join(FILE_NAME), CONTENT).map_err(failure)?;

        let config = Config {
            bind: "127.0.0.1:0".into(),
            roots: Roots {
                movies: Some(movies),
                tv: Some(tv),
                ..Roots::default()
            },
            database: Database {
                path: dir.path().join("pilot.db"),
            },
            downloads: Downloads::default(),
            tmdb_api_key: None,
            access: None,
            url_base: String::new(),
            completed_downloads: Some(completed),
        };
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .enable_all()
            .build()
            .map_err(failure)?;
        let (pool, router) = rt.block_on(async {
            db::migrate(&config).await.map_err(failure)?;
            let pool = db::connect(&config).await.map_err(failure)?;
            let state = AppState::from_pool_with_config(pool.clone(), &config)
                .await
                .map_err(failure)?;
            Ok::<_, Failure>((pool, router_with_state(state)))
        })?;
        Ok(Self {
            rt,
            router,
            pool,
            dir,
        })
    }

    fn scan_request() -> Request<Body> {
        Request::builder()
            .method("POST")
            .uri("/api/v1/import/scan")
            .body(Body::empty())
            .unwrap()
    }

    fn scan_one(&self) -> Result<Vec<String>, Failure> {
        let body = self.rt.block_on(async {
            let response = self
                .router
                .clone()
                .oneshot(Self::scan_request())
                .await
                .map_err(failure)?;
            if response.status() != StatusCode::OK {
                return Err(failure(format!("scan returned {}", response.status())));
            }
            let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .map_err(failure)?;
            serde_json::from_slice::<Value>(&bytes).map_err(failure)
        })?;
        let statuses = body
            .as_array()
            .map(|reports| {
                reports
                    .iter()
                    .filter_map(|r| r.get("status").and_then(Value::as_str).map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        Ok(statuses)
    }

    fn scan_both(&self) -> Result<Vec<Vec<String>>, Failure> {
        self.rt.block_on(async {
            let a = tokio::spawn({
                let router = self.router.clone();
                async move {
                    let response = router
                        .oneshot(Self::scan_request())
                        .await
                        .map_err(|e| format!("{e:?}"))?;
                    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
                        .await
                        .map_err(|e| e.to_string())?;
                    serde_json::from_slice::<Value>(&bytes).map_err(|e| e.to_string())
                }
            });
            let b = tokio::spawn({
                let router = self.router.clone();
                async move {
                    let response = router
                        .oneshot(Self::scan_request())
                        .await
                        .map_err(|e| format!("{e:?}"))?;
                    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
                        .await
                        .map_err(|e| e.to_string())?;
                    serde_json::from_slice::<Value>(&bytes).map_err(|e| e.to_string())
                }
            });
            let mut out = Vec::new();
            for task in [a, b] {
                let value = task
                    .await
                    .map_err(|e| failure(e))?
                    .map_err(failure)?;
                let statuses = value
                    .as_array()
                    .map(|reports| {
                        reports
                            .iter()
                            .filter_map(|r| {
                                r.get("status").and_then(Value::as_str).map(str::to_owned)
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                out.push(statuses);
            }
            Ok(out)
        })
    }

    fn history_counts(&self) -> Result<(i64, i64, i64), Failure> {
        self.rt.block_on(async {
            let rows: Vec<(String, i64)> =
                sqlx::query_as("SELECT status, COUNT(*) FROM imports GROUP BY status")
                    .fetch_all(&self.pool)
                    .await
                    .map_err(failure)?;
            let mut imported = 0;
            let mut duplicate = 0;
            let mut failed = 0;
            for (status, count) in rows {
                match status.as_str() {
                    "imported" => imported = count,
                    "duplicate" => duplicate = count,
                    "failed" => failed = count,
                    _ => {}
                }
            }
            Ok((imported, duplicate, failed))
        })
    }

    fn destination_ok(&self) -> Result<bool, Failure> {
        let imported: Option<String> = self.rt.block_on(async {
            sqlx::query_scalar("SELECT destination FROM imports WHERE status = 'imported' LIMIT 1")
                .fetch_optional(&self.pool)
                .await
                .map_err(failure)
        })?;
        let Some(path) = imported else {
            return Ok(true);
        };
        let path = Path::new(&path);
        if !path.exists() {
            return Ok(false);
        }
        Ok(std::fs::read(path).map(|bytes| bytes == CONTENT).unwrap_or(false))
    }

    fn snapshot(&self) -> Value {
        let (imported, duplicate, failed) = self.history_counts().unwrap_or((-1, -1, -1));
        json!({
            "imported": imported,
            "duplicate": duplicate,
            "failed": failed,
            "destinationOk": self.destination_ok().unwrap_or(false),
            "dir": self.dir.path().display().to_string(),
        })
    }
}

struct PilotHost;

impl Host for PilotHost {
    type App = PilotApp;
    type Action = ScanAction;
    type Reply = ScanReply;
    type Snap = Value;

    fn open(&self, _ctx: &HostCtx) -> Result<PilotApp, Failure> {
        PilotApp::open()
    }

    fn act(
        &self,
        app: &mut PilotApp,
        action: ScanAction,
        _ctx: &HostCtx,
    ) -> Result<ScanReply, Failure> {
        match action {
            ScanAction::Scan => Ok(ScanReply::Reports {
                statuses: app.scan_one()?,
            }),
        }
    }

    fn round(
        &self,
        app: &mut PilotApp,
        actions: Vec<ScanAction>,
        _ctx: &HostCtx,
    ) -> Result<Vec<ScanReply>, Failure> {
        let count = actions.len();
        if count == 1 {
            return Ok(vec![self.act(app, actions.into_iter().next().unwrap(), _ctx)?]);
        }
        let replies = app.scan_both()?;
        Ok(replies
            .into_iter()
            .take(count)
            .map(|statuses| ScanReply::Reports { statuses })
            .collect())
    }

    fn observe(&self, app: &PilotApp, _ctx: &HostCtx) -> Option<Value> {
        Some(app.snapshot())
    }
}

struct PilotTest;

impl Test for PilotTest {
    type State = ScanState;
    type Action = ScanAction;

    fn info(&self) -> TestInfo {
        TestInfo {
            id: "import-scan-race".to_owned(),
            description: Some(
                "two concurrent import scans over one completed file".to_owned(),
            ),
            max_steps: Some(4),
            bug: None,
            services: None,
            hosts: vec!["pilot".to_owned()],
            concurrency: Some(2),
            allow_pending: None,
            processes: None,
        }
    }

    fn hosts(&self) -> Hosts {
        Hosts::new().host("pilot", PilotHost)
    }

    fn state(&self) -> ScanState {
        ScanState::default()
    }

    fn choices(&self, _w: &World<'_, ScanState>) -> Vec<Choice<ScanAction>> {
        vec![Choice::exact(ScanAction::Scan).weight(1)]
    }

    fn act(&self, w: &mut World<'_, ScanState>, action: ScanAction) -> Result<(), Failure> {
        match action {
            ScanAction::Scan => {
                w.state.scans += 1;
                w.send("pilot", ScanAction::Scan);
            }
        }
        Ok(())
    }

    fn reply(
        &self,
        _w: &mut World<'_, ScanState>,
        _sent: &Sent,
        reply: Value,
    ) -> Result<(), Failure> {
        let ScanReply::Reports { statuses } =
            serde_json::from_value::<ScanReply>(reply).map_err(failure)?;
        for status in statuses {
            if status == "Failed" || status == "failed" {
                return Err(Failure::assert(
                    "scan-status",
                    format!("a concurrent scan reported {status}"),
                ));
            }
        }
        Ok(())
    }

    fn check(&self, w: &World<'_, ScanState>) -> Result<(), Failure> {
        if w.state.scans == 0 {
            return Ok(());
        }
        let app = w.app::<PilotApp>("pilot");
        let (imported, duplicate, failed) = app.history_counts()?;
        if failed != 0 {
            return Err(Failure::assert(
                "no-failed-imports",
                format!("{failed} failed import rows after {} scans", w.state.scans),
            ));
        }
        if imported != 1 {
            return Err(Failure::assert(
                "one-imported-row",
                format!(
                    "{imported} imported rows (and {duplicate} duplicate) after {} scans; expected 1",
                    w.state.scans
                ),
            ));
        }
        if !app.destination_ok()? {
            return Err(Failure::assert(
                "destination-content",
                "the imported destination is missing or differs from the source",
            ));
        }
        Ok(())
    }
}

fn main() {
    let tests: Vec<Box<dyn tear_host::ErasedTest>> = vec![Box::new(PilotTest)];
    if let Err(err) = serve_tests(tests) {
        eprintln!("pilot host error: {err}");
        std::process::exit(1);
    }
}
