use crate::config::Config;
use crate::db;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

pub async fn serve(cfg: Config, allow_writes: bool) -> anyhow::Result<()> {
    db::migrate(&cfg).await?;
    let pool = db::connect(&cfg).await?;

    let stdin = tokio::io::stdin();
    let mut reader = BufReader::new(stdin);
    let mut stdout = tokio::io::stdout();
    let mut line = String::new();

    loop {
        line.clear();
        let bytes = reader.read_line(&mut line).await?;
        if bytes == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let request: Value = match serde_json::from_str(trimmed) {
            Ok(value) => value,
            Err(error) => {
                let response = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": format!("parse error: {error}") }
                });
                write_response(&mut stdout, &response).await?;
                continue;
            }
        };

        let id = request.get("id").cloned().unwrap_or(Value::Null);
        let method = request.get("method").and_then(Value::as_str).unwrap_or("");
        let params = request.get("params").cloned().unwrap_or_else(|| json!({}));

        let response = match method {
            "initialize" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": "2024-11-05",
                    "capabilities": { "tools": {}, "resources": {} },
                    "serverInfo": { "name": "onerarrt", "version": env!("CARGO_PKG_VERSION") }
                }
            }),
            "notifications/initialized" => continue,
            "tools/list" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "tools": tool_list() }
            }),
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let result = call_tool(&cfg, &pool, name, &args, allow_writes).await;
                match result {
                    Ok(value) => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "content": [{ "type": "text", "text": value.to_string() }],
                            "isError": false
                        }
                    }),
                    Err(error) => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "content": [{ "type": "text", "text": error.to_string() }],
                            "isError": true
                        }
                    }),
                }
            }
            "resources/list" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "resources": resource_list() }
            }),
            "resources/read" => {
                let uri = params.get("uri").and_then(Value::as_str).unwrap_or("");
                match read_resource(&cfg, &pool, uri).await {
                    Ok(text) => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": { "contents": [{ "uri": uri, "mimeType": "application/json", "text": text }] }
                    }),
                    Err(error) => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": { "code": -32000, "message": error.to_string() }
                    }),
                }
            }
            "ping" => json!({ "jsonrpc": "2.0", "id": id, "result": {} }),
            _ => json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": format!("method not found: {method}") }
            }),
        };

        if method == "notifications/initialized" {
            continue;
        }
        write_response(&mut stdout, &response).await?;
    }
    Ok(())
}

async fn write_response(stdout: &mut tokio::io::Stdout, response: &Value) -> anyhow::Result<()> {
    let mut bytes = serde_json::to_vec(response)?;
    bytes.push(b'\n');
    stdout.write_all(&bytes).await?;
    stdout.flush().await?;
    Ok(())
}

fn tool_list() -> Value {
    json!([
        { "name": "version", "description": "Return server version", "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false } },
        { "name": "doctor", "description": "Run health checks", "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false } },
        { "name": "config_show", "description": "Show redacted configuration", "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false } },
        { "name": "stats", "description": "Return media item counts", "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false } },
        { "name": "list_items", "description": "List media items", "inputSchema": { "type": "object", "properties": { "kind": { "type": "string" }, "limit": { "type": "integer" } }, "additionalProperties": false } },
        { "name": "audit_list", "description": "List audit log entries", "inputSchema": { "type": "object", "properties": { "limit": { "type": "integer" } }, "additionalProperties": false } },
        { "name": "health", "description": "Show component health", "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false } },
        { "name": "scan", "description": "Run incremental scan", "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false } },
        { "name": "rebuild_index", "description": "Rebuild catalog from disk (requires confirm=true)", "inputSchema": { "type": "object", "properties": { "confirm": { "type": "boolean" } }, "required": ["confirm"], "additionalProperties": false } },
        { "name": "add_indexer", "description": "Add indexer", "inputSchema": { "type": "object", "properties": { "name": { "type": "string" }, "kind": { "type": "string" }, "url": { "type": "string" }, "api_key": { "type": "string" } }, "required": ["name", "url"], "additionalProperties": false } },
        { "name": "delete_indexer", "description": "Delete indexer by name", "inputSchema": { "type": "object", "properties": { "name": { "type": "string" } }, "required": ["name"], "additionalProperties": false } },
        { "name": "create_request", "description": "Create media request", "inputSchema": { "type": "object", "properties": { "title": { "type": "string" }, "year": { "type": "integer" }, "kind": { "type": "string" }, "requested_by": { "type": "string" } }, "required": ["title", "kind"], "additionalProperties": false } },
        { "name": "approve_request", "description": "Approve request by id", "inputSchema": { "type": "object", "properties": { "id": { "type": "integer" } }, "required": ["id"], "additionalProperties": false } },
        { "name": "decline_request", "description": "Decline request by id", "inputSchema": { "type": "object", "properties": { "id": { "type": "integer" } }, "required": ["id"], "additionalProperties": false } },
        { "name": "accept_confirmation", "description": "Accept confirmation by id", "inputSchema": { "type": "object", "properties": { "id": { "type": "integer" } }, "required": ["id"], "additionalProperties": false } },
        { "name": "dismiss_confirmation", "description": "Dismiss confirmation by id", "inputSchema": { "type": "object", "properties": { "id": { "type": "integer" } }, "required": ["id"], "additionalProperties": false } },
        { "name": "backup", "description": "Backup database to directory", "inputSchema": { "type": "object", "properties": { "out": { "type": "string" } }, "required": ["out"], "additionalProperties": false } },
        { "name": "restore", "description": "Restore database from file (requires confirm=true)", "inputSchema": { "type": "object", "properties": { "from": { "type": "string" }, "confirm": { "type": "boolean" } }, "required": ["from", "confirm"], "additionalProperties": false } },
        { "name": "db_query", "description": "Run SQL (read-only unless allow_writes)", "inputSchema": { "type": "object", "properties": { "sql": { "type": "string" }, "limit": { "type": "integer" } }, "required": ["sql"], "additionalProperties": false } }
    ])
}

async fn call_tool(
    cfg: &Config,
    pool: &sqlx::SqlitePool,
    name: &str,
    args: &Value,
    allow_writes: bool,
) -> anyhow::Result<Value> {
    match name {
        "version" => Ok(json!({ "name": "onerarrt", "version": env!("CARGO_PKG_VERSION") })),
        "doctor" => {
            let db_ok = sqlx::query_scalar::<_, i64>("SELECT 1")
                .fetch_one(pool)
                .await
                .is_ok();
            Ok(json!({ "database": db_ok, "bind": cfg.bind }))
        }
        "config_show" => Ok(json!({
            "bind": cfg.bind,
            "database": { "path": cfg.database.path },
            "roots": cfg.roots,
            "tmdb_configured": cfg.tmdb_api_key.is_some(),
            "qbittorrent_configured": cfg.downloads.qbittorrent.is_some(),
        })),
        "stats" => {
            let rows = sqlx::query("SELECT kind, COUNT(*) as n FROM media_items GROUP BY kind")
                .fetch_all(pool)
                .await?;
            let mut out = json!({ "movies": 0, "series": 0, "anime": 0, "music": 0, "total": 0 });
            let mut total = 0i64;
            for row in rows {
                use sqlx::Row;
                let kind: String = row.get("kind");
                let n: i64 = row.get("n");
                total += n;
                let key = match kind.as_str() {
                    "Movie" => "movies",
                    "Series" => "series",
                    "Anime" => "anime",
                    "Music" => "music",
                    _ => "total",
                };
                out[key] = json!(n);
            }
            out["total"] = json!(total);
            Ok(out)
        }
        "list_items" => {
            let kind = args.get("kind").and_then(Value::as_str);
            let limit = args
                .get("limit")
                .and_then(Value::as_i64)
                .unwrap_or(50)
                .clamp(1, 500);
            let rows = if let Some(kind) = kind {
                sqlx::query("SELECT id, kind, title, year, path, size, mtime FROM media_items WHERE lower(kind)=lower(?) ORDER BY title COLLATE NOCASE LIMIT ?")
                    .bind(kind)
                    .bind(limit)
                    .fetch_all(pool)
                    .await?
            } else {
                sqlx::query("SELECT id, kind, title, year, path, size, mtime FROM media_items ORDER BY title COLLATE NOCASE LIMIT ?")
                    .bind(limit)
                    .fetch_all(pool)
                    .await?
            };
            let items: Vec<Value> = rows
                .iter()
                .map(|row| {
                    use sqlx::Row;
                    json!({
                        "id": row.get::<String, _>("id"),
                        "kind": row.get::<String, _>("kind"),
                        "title": row.get::<String, _>("title"),
                        "year": row.try_get::<i64, _>("year").ok(),
                        "path": row.get::<String, _>("path"),
                        "size": row.get::<i64, _>("size"),
                        "mtime": row.get::<String, _>("mtime"),
                    })
                })
                .collect();
            Ok(json!(items))
        }
        "audit_list" => {
            let limit = args
                .get("limit")
                .and_then(Value::as_i64)
                .unwrap_or(100)
                .clamp(1, 500);
            let rows = sqlx::query(
                "SELECT id, action, target, actor, result, created_at FROM audit_log ORDER BY id DESC LIMIT ?",
            )
            .bind(limit)
            .fetch_all(pool)
            .await?;
            let items: Vec<Value> = rows
                .iter()
                .map(|row| {
                    use sqlx::Row;
                    json!({
                        "id": row.try_get::<i64, _>("id").ok(),
                        "action": row.try_get::<String, _>("action").ok(),
                        "target": row.try_get::<String, _>("target").ok(),
                        "actor": row.try_get::<String, _>("actor").ok(),
                        "result": row.try_get::<String, _>("result").ok(),
                        "created_at": row.try_get::<String, _>("created_at").ok(),
                    })
                })
                .collect();
            Ok(json!(items))
        }
        "health" => {
            let db_ok = sqlx::query_scalar::<_, i64>("SELECT 1")
                .fetch_one(pool)
                .await
                .is_ok();
            Ok(json!({
                "database": db_ok,
                "tmdb_configured": cfg.tmdb_api_key.is_some(),
                "qbittorrent_configured": cfg.downloads.qbittorrent.is_some(),
            }))
        }
        #[cfg(feature = "media")]
        "scan" => {
            crate::media::scan::run(pool, cfg, false).await?;
            crate::api::insert_audit(pool, "scan", None, "mcp", "ok").await;
            Ok(json!({ "ok": true }))
        }
        #[cfg(feature = "media")]
        "rebuild_index" => {
            let confirm = args
                .get("confirm")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if !confirm {
                anyhow::bail!("confirm must be true");
            }
            crate::db::reset_catalog(pool).await?;
            crate::media::scan::run(pool, cfg, true).await?;
            crate::api::insert_audit(pool, "rebuild_index", None, "mcp", "ok").await;
            Ok(json!({ "ok": true }))
        }
        #[cfg(feature = "arr")]
        "add_indexer" => {
            let name = args
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow::anyhow!("name required"))?;
            let kind_raw = args
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("torznab");
            let kind: crate::indexers::IndexerKind = kind_raw
                .parse()
                .unwrap_or(crate::indexers::IndexerKind::Torznab);
            let url = args
                .get("url")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow::anyhow!("url required"))?;
            let api_key = args
                .get("api_key")
                .and_then(Value::as_str)
                .map(str::to_string);
            let cfg_indexer = crate::indexers::IndexerConfig {
                name: name.to_string(),
                kind,
                url: url.to_string(),
                api_key,
                categories: Vec::new(),
            };
            crate::api::insert_indexer(pool, &cfg_indexer)
                .await
                .map_err(|e| anyhow::anyhow!(e.to_string()))?;
            crate::api::insert_audit(pool, "indexer.add", Some(name), "mcp", "ok").await;
            Ok(json!({ "ok": true, "name": name }))
        }
        "delete_indexer" => {
            let name = args
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow::anyhow!("name required"))?;
            sqlx::query("DELETE FROM indexers WHERE name = ?")
                .bind(name)
                .execute(pool)
                .await?;
            crate::api::insert_audit(pool, "indexer.delete", Some(name), "mcp", "ok").await;
            Ok(json!({ "ok": true }))
        }
        "create_request" => {
            let title = args
                .get("title")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow::anyhow!("title required"))?;
            let kind = args
                .get("kind")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow::anyhow!("kind required"))?;
            let year = args.get("year").and_then(Value::as_i64).map(|v| v as i32);
            let requested_by = args
                .get("requested_by")
                .and_then(Value::as_str)
                .unwrap_or("mcp");
            let result = sqlx::query(
                "INSERT INTO requests (title, year, kind, status, requested_by) VALUES (?, ?, ?, 'pending', ?)",
            )
            .bind(title)
            .bind(year)
            .bind(kind)
            .bind(requested_by)
            .execute(pool)
            .await?;
            let id = result.last_insert_rowid();
            crate::api::insert_audit(pool, "request.create", Some(&id.to_string()), "mcp", "ok")
                .await;
            Ok(json!({ "ok": true, "id": id }))
        }
        "approve_request" => {
            let id = args
                .get("id")
                .and_then(Value::as_i64)
                .ok_or_else(|| anyhow::anyhow!("id required"))?;
            sqlx::query(
                "UPDATE requests SET status='approved', updated_at=datetime('now') WHERE id=?",
            )
            .bind(id)
            .execute(pool)
            .await?;
            crate::api::insert_audit(pool, "request.approve", Some(&id.to_string()), "mcp", "ok")
                .await;
            Ok(json!({ "ok": true }))
        }
        "decline_request" => {
            let id = args
                .get("id")
                .and_then(Value::as_i64)
                .ok_or_else(|| anyhow::anyhow!("id required"))?;
            sqlx::query(
                "UPDATE requests SET status='declined', updated_at=datetime('now') WHERE id=?",
            )
            .bind(id)
            .execute(pool)
            .await?;
            crate::api::insert_audit(pool, "request.decline", Some(&id.to_string()), "mcp", "ok")
                .await;
            Ok(json!({ "ok": true }))
        }
        "accept_confirmation" => {
            let id = args
                .get("id")
                .and_then(Value::as_i64)
                .ok_or_else(|| anyhow::anyhow!("id required"))?;
            sqlx::query("DELETE FROM confirmations WHERE id=?")
                .bind(id)
                .execute(pool)
                .await?;
            crate::api::insert_audit(
                pool,
                "confirmation.accept",
                Some(&id.to_string()),
                "mcp",
                "ok",
            )
            .await;
            Ok(json!({ "ok": true }))
        }
        "dismiss_confirmation" => {
            let id = args
                .get("id")
                .and_then(Value::as_i64)
                .ok_or_else(|| anyhow::anyhow!("id required"))?;
            sqlx::query("DELETE FROM confirmations WHERE id=?")
                .bind(id)
                .execute(pool)
                .await?;
            crate::api::insert_audit(
                pool,
                "confirmation.dismiss",
                Some(&id.to_string()),
                "mcp",
                "ok",
            )
            .await;
            Ok(json!({ "ok": true }))
        }
        "backup" => {
            let out = args
                .get("out")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow::anyhow!("out required"))?;
            let path = crate::db::backup(cfg, std::path::Path::new(out)).await?;
            crate::api::insert_audit(
                pool,
                "backup",
                Some(&path.display().to_string()),
                "mcp",
                "ok",
            )
            .await;
            Ok(json!({ "ok": true, "path": path }))
        }
        "restore" => {
            let from = args
                .get("from")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow::anyhow!("from required"))?;
            let confirm = args
                .get("confirm")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if !confirm {
                anyhow::bail!("confirm must be true");
            }
            let safety = crate::db::restore(cfg, std::path::Path::new(from)).await?;
            crate::api::insert_audit(pool, "restore", Some(from), "mcp", "ok").await;
            Ok(json!({ "ok": true, "safety_copy": safety }))
        }
        "db_query" => {
            let sql = args
                .get("sql")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow::anyhow!("sql is required"))?;
            let limit = args
                .get("limit")
                .and_then(Value::as_i64)
                .unwrap_or(100)
                .max(1) as usize;
            let upper = sql.trim_start().to_uppercase();
            let read_only = upper.starts_with("SELECT")
                || upper.starts_with("PRAGMA")
                || upper.starts_with("WITH")
                || upper.starts_with("EXPLAIN");
            if !allow_writes && !read_only {
                anyhow::bail!("refusing write SQL without allow_writes");
            }
            let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
                .fetch_all(pool)
                .await?;
            let mut out = Vec::new();
            for row in rows.into_iter().take(limit) {
                use sqlx::{Column, Row};
                let mut obj = serde_json::Map::new();
                for col in row.columns() {
                    let name = col.name().to_string();
                    let value = if let Ok(v) = row.try_get::<i64, _>(name.as_str()) {
                        json!(v)
                    } else if let Ok(v) = row.try_get::<f64, _>(name.as_str()) {
                        json!(v)
                    } else if let Ok(v) = row.try_get::<String, _>(name.as_str()) {
                        json!(v)
                    } else if let Ok(v) = row.try_get::<bool, _>(name.as_str()) {
                        json!(v)
                    } else {
                        Value::Null
                    };
                    obj.insert(name, value);
                }
                out.push(Value::Object(obj));
            }
            Ok(json!(out))
        }
        _ => anyhow::bail!("unknown tool: {name}"),
    }
}

fn resource_list() -> Value {
    json!([
        { "uri": "onerarrt://config", "name": "config", "mimeType": "application/json" },
        { "uri": "onerarrt://schema", "name": "schema", "mimeType": "application/json" }
    ])
}

async fn read_resource(cfg: &Config, pool: &sqlx::SqlitePool, uri: &str) -> anyhow::Result<String> {
    match uri {
        "onerarrt://config" => Ok(serde_json::to_string_pretty(&json!({
            "bind": cfg.bind,
            "database": { "path": cfg.database.path },
            "roots": cfg.roots,
        }))?),
        "onerarrt://schema" => {
            let rows = sqlx::query(
                "SELECT type, name, tbl_name, sql FROM sqlite_master ORDER BY type, name",
            )
            .fetch_all(pool)
            .await?;
            let items: Vec<Value> = rows
                .iter()
                .map(|row| {
                    use sqlx::Row;
                    json!({
                        "type": row.try_get::<String, _>("type").unwrap_or_default(),
                        "name": row.try_get::<String, _>("name").unwrap_or_default(),
                        "table": row.try_get::<String, _>("tbl_name").unwrap_or_default(),
                        "sql": row.try_get::<String, _>("sql").ok(),
                    })
                })
                .collect();
            Ok(serde_json::to_string_pretty(&items)?)
        }
        _ => anyhow::bail!("unknown resource: {uri}"),
    }
}
