//! Contract checks against the published Jellyfin OpenAPI definition.
//!
//! The fixture in `jellyfin-openapi.json` comes from
//! `https://api.jellyfin.org/openapi/jellyfin-openapi-stable.json` through
//! `scripts/jellyfin-openapi.sh`.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use onerarrt::config::{Config, Database, Roots};
use onerarrt::db;
use onerarrt::jellyfin;
use onerarrt::media;
use serde_json::{Value, json};
use std::fs;
use std::sync::LazyLock;
use tempfile::TempDir;
use tower::ServiceExt;

static OPENAPI: LazyLock<Value> = LazyLock::new(|| {
    let spec: Value = serde_json::from_str(include_str!("jellyfin-openapi.json"))
        .expect("Jellyfin OpenAPI fixture is valid JSON");
    allow_nullable(spec)
});

/// OpenAPI 3.0 writes nullability as `nullable: true`; JSON Schema expects a
/// `null` type or an `anyOf`.
fn allow_nullable(value: Value) -> Value {
    match value {
        Value::Object(mut map) => {
            let nullable = map
                .remove("nullable")
                .and_then(|value| value.as_bool())
                .unwrap_or(false);
            let mut converted = serde_json::Map::new();
            for (key, item) in map {
                converted.insert(key, allow_nullable(item));
            }
            if !nullable {
                return Value::Object(converted);
            }
            if let Some(kind) = converted.get("type").cloned() {
                let kind = match kind {
                    Value::String(name) => json!([name, "null"]),
                    Value::Array(mut names) => {
                        if !names.contains(&json!("null")) {
                            names.push(json!("null"));
                        }
                        Value::Array(names)
                    }
                    other => other,
                };
                converted.insert("type".into(), kind);
                return Value::Object(converted);
            }
            let original = Value::Object(converted);
            json!({ "anyOf": [original, { "type": "null" }] })
        }
        Value::Array(items) => Value::Array(items.into_iter().map(allow_nullable).collect()),
        other => other,
    }
}

fn matches_spec_path(path: &str, template: &str) -> bool {
    let actual: Vec<&str> = path.trim_matches('/').split('/').collect();
    let expected: Vec<&str> = template.trim_matches('/').split('/').collect();
    actual.len() == expected.len()
        && actual.iter().zip(&expected).all(|(actual, template)| {
            (template.starts_with('{') && template.ends_with('}')) || actual == template
        })
}

fn validate_response(
    uri: &str,
    method: &str,
    status: StatusCode,
    body: &Value,
) -> Result<(), String> {
    let path = uri.split('?').next().unwrap_or(uri);
    let paths = OPENAPI["paths"].as_object().expect("OpenAPI paths");
    let Some((spec_path, path_item)) = paths
        .iter()
        .find(|(candidate, _)| candidate.as_str() == path)
        .or_else(|| {
            paths
                .iter()
                .find(|(candidate, _)| matches_spec_path(path, candidate))
        })
    else {
        return Err(format!("{method} {path}: no path in Jellyfin OpenAPI"));
    };
    let Some(operation) = path_item.get(method.to_ascii_lowercase()) else {
        return Err(format!(
            "{method} {spec_path}: no operation in Jellyfin OpenAPI"
        ));
    };
    let Some(response) = operation["responses"].get(status.as_str()) else {
        return Err(format!(
            "{method} {spec_path}: no {status} response in Jellyfin OpenAPI"
        ));
    };
    let Some(content) = response.get("content") else {
        return Ok(());
    };
    let Some(schema) = content
        .get("application/json")
        .or_else(|| {
            content
                .as_object()
                .and_then(|types| {
                    types
                        .iter()
                        .find(|(content_type, _)| content_type.starts_with("application/json"))
                })
                .map(|(_, value)| value)
        })
        .and_then(|value| value.get("schema"))
    else {
        return Ok(());
    };

    // Internal `$ref`s point at `#/components/schemas/...`; give the validator
    // that root so it can resolve them.
    let mut root = schema.clone();
    root["components"] = OPENAPI["components"].clone();
    let validator = jsonschema::validator_for(&root)
        .map_err(|error| format!("{method} {spec_path}: invalid OpenAPI schema: {error}"))?;
    let errors: Vec<String> = validator
        .iter_errors(body)
        .map(|error| format!("  {}: {error}", error.instance_path()))
        .collect();
    if errors.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{method} {spec_path} {status} does not match Jellyfin OpenAPI:\n{}\n  body: {body}",
            errors.join("\n")
        ))
    }
}

async fn call(app: &Router, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let mut request = Request::builder().method(method).uri(uri);
    let body = match body {
        Some(value) => {
            request = request.header("Content-Type", "application/json");
            Body::from(value.to_string())
        }
        None => Body::empty(),
    };
    let response = app
        .clone()
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, value)
}

async fn check(
    app: &Router,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> Result<Value, String> {
    let (status, value) = call(app, method, uri, body).await;
    if !status.is_success() {
        return Err(format!("{method} {uri} returned {status}: {value}"));
    }
    validate_response(uri, method, status, &value)?;
    Ok(value)
}

fn assert_no_failures(failures: Vec<String>) {
    assert!(
        failures.is_empty(),
        "Jellyfin OpenAPI contract failures:\n\n{}",
        failures.join("\n\n")
    );
}

#[tokio::test]
async fn login_handshake_matches_jellyfin_openapi() {
    let app = jellyfin::router();
    let mut failures = Vec::new();
    for (method, uri) in [
        ("GET", "/System/Info"),
        ("GET", "/System/Info/Public"),
        ("GET", "/System/Ping"),
        ("GET", "/QuickConnect/Enabled"),
        ("GET", "/System/Configuration"),
        ("GET", "/Branding/Configuration"),
        ("GET", "/Users/Public"),
        ("GET", "/Users"),
        ("GET", "/Users/Me"),
        (
            "GET",
            "/DisplayPreferences/usersettings?userId=40ff19dc-2944-5e7a-9d28-85942725f26d&client=emby",
        ),
        ("GET", "/Users/40ff19dc-2944-5e7a-9d28-85942725f26d"),
        ("GET", "/UserItems/Resume"),
        (
            "GET",
            "/UserItems/40ff19dc-2944-5e7a-9d28-85942725f26d/UserData",
        ),
        ("GET", "/Items"),
        ("GET", "/Items/Latest"),
        ("GET", "/Items/Counts"),
        ("GET", "/Shows/Upcoming"),
        ("GET", "/Genres"),
        ("GET", "/Persons"),
        ("GET", "/Studios"),
        ("GET", "/Library/MediaFolders"),
        ("GET", "/UserViews"),
        ("GET", "/Sessions"),
    ] {
        if let Err(failure) = check(&app, method, uri, None).await {
            failures.push(failure);
        }
    }
    if let Err(failure) = check(
        &app,
        "POST",
        "/Users/AuthenticateByName",
        Some(json!({ "Username": "alice", "Pw": "secret" })),
    )
    .await
    {
        failures.push(failure);
    }
    assert_no_failures(failures);
}

#[tokio::test]
async fn item_responses_match_jellyfin_openapi() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().join("movies");
    fs::create_dir_all(root.join("Foo (2020)")).unwrap();
    fs::write(root.join("Foo (2020)/Foo (2020).mkv"), b"data").unwrap();
    let cfg = Config {
        bind: "127.0.0.1:8096".into(),
        roots: Roots {
            movies: Some(root.clone()),
            ..Default::default()
        },
        database: Database {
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
    let app = jellyfin::router_with_pool(pool);

    let mut failures = Vec::new();
    let items = match check(&app, "GET", "/Items", None).await {
        Ok(items) => items,
        Err(failure) => {
            failures.push(failure);
            Value::Null
        }
    };
    let id = items["Items"][0]["Id"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    for uri in [
        format!("/Items/{id}"),
        format!("/Items/{id}/PlaybackInfo"),
        format!("/Items/{id}/Similar"),
        format!("/Items/{id}/Images"),
        format!("/Items/{id}/LocalTrailers"),
        format!("/Items/{id}/ThemeMedia"),
    ] {
        if let Err(failure) = check(&app, "GET", &uri, None).await {
            failures.push(failure);
        }
    }
    for uri in [
        "/Items/Latest",
        "/Items/Counts",
        "/Shows/Upcoming",
        "/Sessions",
    ] {
        if let Err(failure) = check(&app, "GET", uri, None).await {
            failures.push(failure);
        }
    }
    assert_no_failures(failures);
    drop(dir);
}

#[tokio::test]
async fn active_session_matches_jellyfin_openapi() {
    let app = jellyfin::router();
    let (status, value) = call(
        &app,
        "POST",
        "/Sessions/Playing",
        Some(json!({ "ItemId": "item1", "PlaySessionId": "ps1" })),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{value}");
    let result = check(&app, "GET", "/Sessions", None).await;
    assert_no_failures(result.err().into_iter().collect());
}
