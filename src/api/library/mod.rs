pub mod extras;

#[cfg(feature = "arr")]
pub(crate) mod cutoff;

#[cfg(feature = "media")]
pub(crate) mod metadata;

#[cfg(feature = "media")]
pub(crate) mod playback;

#[cfg(feature = "media")]
pub(crate) mod subtitles;

use super::*;

#[cfg(feature = "arr")]
use crate::api::arr::release_settings::{apply_release_profiles, apply_restrictions};
#[cfg(feature = "arr")]
use crate::api::downloads::grabs::{apply_blacklist, grab_release, release_url};

#[cfg(feature = "arr")]
pub(crate) use cutoff::*;
pub(crate) use extras::*;
#[cfg(feature = "media")]
pub(crate) use metadata::*;
#[cfg(feature = "media")]
pub(crate) use playback::*;
#[cfg(feature = "media")]
pub(crate) use subtitles::*;

/// Library rows with what a viewer needs beside the file: resume position, watched
/// flag and, for episodes, season and episode numbers.
macro_rules! item_select {
    ($tail:literal) => {
        concat!("SELECT m.id, m.kind, COALESCE(m.display_title, m.title) AS title, m.year, m.path, m.size, m.mtime, \
    m.metadata_json, \
    m.monitor_mode, m.quality_profile, \
    COALESCE(p.position_seconds, 0.0) AS resume_seconds, COALESCE(p.watched, 0) AS watched, \
    p.updated_at AS played_at, \
    (SELECT e.season FROM episodes e WHERE e.path = m.path ORDER BY e.episode LIMIT 1) AS season, \
    (SELECT e.episode FROM episodes e WHERE e.path = m.path ORDER BY e.episode LIMIT 1) AS episode \
    FROM media_items m LEFT JOIN playback_state p ON p.item_id = m.id ", $tail)
    };
}

#[derive(Deserialize)]
pub(crate) struct ItemQuery {
    kind: Option<String>,
    limit: Option<i64>,
}

pub(crate) async fn list_items(
    State(s): State<AppState>,
    Query(q): Query<ItemQuery>,
    current: Option<Extension<CurrentUser>>,
    guest: Option<Extension<crate::guest::GuestContext>>,
) -> Json<serde_json::Value> {
    let Some(db) = &s.db else {
        return Json(json!([]));
    };
    let language = display_language(db, current.as_deref()).await;
    let limit = q.limit.unwrap_or(200).clamp(1, 1000);
    let scope_item = guest
        .as_ref()
        .filter(|Extension(ctx)| ctx.scope == "item")
        .and_then(|Extension(ctx)| ctx.item_id.clone());
    let rows = if let Some(scope_item) = &scope_item {
        if let Some(kind) = q.kind {
            sqlx::query(item_select!(
                "WHERE lower(m.kind)=lower(?) AND (m.id = ? OR EXISTS (SELECT 1 FROM episodes e WHERE e.path = m.path AND e.series_id = ?)) ORDER BY m.title COLLATE NOCASE LIMIT ?"
            ))
            .bind(kind)
            .bind(scope_item)
            .bind(scope_item)
            .bind(limit)
            .fetch_all(db)
            .await
            .unwrap_or_default()
        } else {
            sqlx::query(item_select!(
                "WHERE (m.id = ? OR EXISTS (SELECT 1 FROM episodes e WHERE e.path = m.path AND e.series_id = ?)) ORDER BY m.title COLLATE NOCASE LIMIT ?"
            ))
            .bind(scope_item)
            .bind(scope_item)
            .bind(limit)
            .fetch_all(db)
            .await
            .unwrap_or_default()
        }
    } else if let Some(kind) = q.kind {
        sqlx::query(item_select!(
            "WHERE lower(m.kind)=lower(?) ORDER BY m.title COLLATE NOCASE LIMIT ?"
        ))
        .bind(kind)
        .bind(limit)
        .fetch_all(db)
        .await
        .unwrap_or_default()
    } else {
        sqlx::query(item_select!("ORDER BY m.title COLLATE NOCASE LIMIT ?"))
            .bind(limit)
            .fetch_all(db)
            .await
            .unwrap_or_default()
    };
    let mut json = items_json(&rows, &language);
    if let Some(Extension(ctx)) = guest.as_ref() {
        crate::guest::overlay_progress(db, &ctx.session_id, &mut json).await;
    }
    Json(json)
}

pub(crate) async fn list_latest(
    State(s): State<AppState>,
    current: Option<Extension<CurrentUser>>,
    guest: Option<Extension<crate::guest::GuestContext>>,
) -> Json<serde_json::Value> {
    let Some(db) = &s.db else {
        return Json(json!([]));
    };
    let language = display_language(db, current.as_deref()).await;
    let scope_item = guest
        .as_ref()
        .filter(|Extension(ctx)| ctx.scope == "item")
        .and_then(|Extension(ctx)| ctx.item_id.clone());
    let rows = if let Some(scope_item) = &scope_item {
        sqlx::query(item_select!(
            "WHERE (m.id = ? OR EXISTS (SELECT 1 FROM episodes e WHERE e.path = m.path AND e.series_id = ?)) ORDER BY m.updated_at DESC LIMIT 12"
        ))
        .bind(scope_item)
        .bind(scope_item)
        .fetch_all(db)
        .await
        .unwrap_or_default()
    } else {
        sqlx::query(item_select!("ORDER BY m.updated_at DESC LIMIT 12"))
            .fetch_all(db)
            .await
            .unwrap_or_default()
    };
    let mut json = items_json(&rows, &language);
    if let Some(Extension(ctx)) = guest.as_ref() {
        crate::guest::overlay_progress(db, &ctx.session_id, &mut json).await;
    }
    Json(json)
}

pub(crate) async fn get_item(
    State(s): State<AppState>,
    Path(id): Path<String>,
    current: Option<Extension<CurrentUser>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let Some(db) = &s.db else {
        return Err(ApiError::not_found("no database"));
    };
    let language = display_language(db, current.as_deref()).await;
    let row = sqlx::query(
        "SELECT id, kind, COALESCE(display_title, title) AS title, year, path, size, mtime, monitor_mode, quality_profile, target_path, metadata_json FROM media_items WHERE id = ?",
    )
    .bind(&id)
    .fetch_optional(db)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?
    .ok_or_else(|| ApiError::not_found(format!("item not found: {id}")))?;
    let stored_title: String = row.get("title");
    let title = row
        .try_get::<Option<String>, _>("metadata_json")
        .ok()
        .flatten()
        .and_then(|meta| crate::domain::languages::localized_title(&meta, &language))
        .unwrap_or(stored_title);
    Ok(Json(json!({
        "id": row.get::<String, _>("id"),
        "kind": row.get::<String, _>("kind"),
        "title": title,
        "year": row.try_get::<i64, _>("year").ok(),
        "path": row.get::<String, _>("path"),
        "size": row.get::<i64, _>("size"),
        "mtime": row.get::<String, _>("mtime"),
        "monitor_mode": row.try_get::<String, _>("monitor_mode").unwrap_or_else(|_| "all".to_string()),
        "quality_profile": row.try_get::<String, _>("quality_profile").ok(),
        "target_path": row.try_get::<String, _>("target_path").ok(),
    })))
}

#[derive(Deserialize)]
pub(crate) struct MonitorReq {
    mode: String,
}

pub(crate) async fn set_monitor_mode(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<MonitorReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let mode = req.mode.trim().to_ascii_lowercase();
    if !matches!(
        mode.as_str(),
        "all" | "future" | "first" | "latest" | "none"
    ) {
        return Err(ApiError::bad_request(
            "monitor mode must be all, future, first, latest, or none",
        ));
    }
    let Some(db) = &s.db else {
        return Err(ApiError::not_found("no database"));
    };
    let result = sqlx::query("UPDATE media_items SET monitor_mode = ? WHERE id = ?")
        .bind(&mode)
        .bind(&id)
        .execute(db)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    if result.rows_affected() == 0 {
        return Err(ApiError::not_found(format!("item not found: {id}")));
    }
    Ok(Json(json!({"ok": true, "id": id, "monitor_mode": mode})))
}

#[derive(Deserialize)]
pub(crate) struct IdentifyReq {
    tmdb_id: Option<i64>,
    #[serde(default)]
    tvdb_id: Option<i64>,
    #[serde(default)]
    kind: Option<String>,
}

/// Picks a provider match by id, manually or to resolve an ambiguous one. When
/// the id is one of a pending match's cached candidates (see `tmdb_match`),
/// its already-fetched poster/overview/title are reused: no extra provider
/// call. Otherwise it's a bare id override, as before.
pub(crate) async fn identify_item(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<IdentifyReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let Some(db) = &s.db else {
        return Err(ApiError::not_found("no database"));
    };
    let existing: Option<String> =
        sqlx::query_scalar("SELECT metadata_json FROM media_items WHERE id = ?")
            .bind(&id)
            .fetch_optional(db)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?
            .ok_or_else(|| ApiError::not_found(format!("item not found: {id}")))?;
    let cached: serde_json::Value = existing
        .as_deref()
        .and_then(|raw| serde_json::from_str(raw).ok())
        .unwrap_or_else(|| json!({}));
    let picked = cached["match_candidates"].as_array().and_then(|list| {
        list.iter()
            .find(|c| {
                (req.tmdb_id.is_some() && c["tmdb_id"] == json!(req.tmdb_id))
                    || (req.tvdb_id.is_some() && c["tvdb_id"] == json!(req.tvdb_id))
            })
            .cloned()
    });
    let (mut meta, display_title) = match picked {
        Some(candidate) => {
            let title = candidate["title"].as_str().map(str::to_string);
            (candidate, title)
        }
        None => (
            json!({"tmdb_id": req.tmdb_id, "tvdb_id": req.tvdb_id, "kind": req.kind}),
            None,
        ),
    };
    meta["match_status"] = json!("matched");
    let meta = meta.to_string();
    sqlx::query(
        "UPDATE media_items SET metadata_json = ?, display_title = COALESCE(?, display_title), \
         match_status = 'matched', updated_at = datetime('now') WHERE id = ?",
    )
    .bind(&meta)
    .bind(&display_title)
    .bind(&id)
    .execute(db)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(Json(json!({"ok": true, "id": id, "tmdb_id": req.tmdb_id})))
}

/// `GET /api/v1/items/needs-confirmation`: items an ambiguous match left for a
/// human, each with the candidates `identify_item` can pick from.
pub(crate) async fn needs_confirmation(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let Some(db) = &s.db else {
        return Err(ApiError::not_found("no database"));
    };
    let rows = sqlx::query(
        "SELECT id, kind, COALESCE(display_title, title) AS title, metadata_json \
         FROM media_items WHERE match_status = 'needs_confirmation' ORDER BY title",
    )
    .fetch_all(db)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|row| {
            let candidates: serde_json::Value = row
                .try_get::<String, _>("metadata_json")
                .ok()
                .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
                .map(|meta| meta["match_candidates"].clone())
                .unwrap_or_else(|| json!([]));
            json!({
                "id": row.get::<String, _>("id"),
                "kind": row.get::<String, _>("kind"),
                "title": row.get::<String, _>("title"),
                "candidates": candidates,
            })
        })
        .collect();
    Ok(Json(json!({ "items": items })))
}

#[derive(Deserialize)]
pub(crate) struct BulkEditReq {
    ids: Vec<String>,
    #[serde(default)]
    monitor_mode: Option<String>,
}

pub(crate) async fn bulk_edit_items(
    State(s): State<AppState>,
    Json(req): Json<BulkEditReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let Some(db) = &s.db else {
        return Err(ApiError::not_found("no database"));
    };
    let mut updated = 0i64;
    if let Some(mode) = req.monitor_mode {
        let mode = mode.trim().to_ascii_lowercase();
        if !matches!(
            mode.as_str(),
            "all" | "future" | "first" | "latest" | "none"
        ) {
            return Err(ApiError::bad_request("invalid monitor mode"));
        }
        for id in &req.ids {
            let r = sqlx::query("UPDATE media_items SET monitor_mode = ? WHERE id = ?")
                .bind(&mode)
                .bind(id)
                .execute(db)
                .await
                .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
            updated += r.rows_affected() as i64;
        }
    }
    Ok(Json(json!({"ok": true, "updated": updated})))
}

pub(crate) async fn delete_item(
    State(s): State<AppState>,
    Path(id): Path<String>,
    current: Option<Extension<CurrentUser>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let Some(db) = &s.db else {
        return Err(ApiError::not_found("no database"));
    };
    users::require_permission(db, &current, users::Permission::DeleteMedia).await?;
    // Without `media` the row only proves the item exists.
    #[cfg_attr(not(feature = "media"), allow(unused_variables))]
    let row = sqlx::query("SELECT path FROM media_items WHERE id = ?")
        .bind(&id)
        .fetch_optional(db)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?
        .ok_or_else(|| ApiError::not_found(format!("item not found: {id}")))?;
    #[cfg(feature = "media")]
    let path: String = row.get("path");
    #[cfg(feature = "media")]
    let p = std::path::Path::new(&path);
    #[cfg(feature = "media")]
    let trash_root = s.roots.lock().unwrap().trash.clone();
    #[cfg_attr(not(feature = "media"), allow(unused_mut))]
    let mut trashed: Option<std::path::PathBuf> = None;
    #[cfg(feature = "media")]
    if let Some(tr) = trash_root
        && p.exists()
        && let Ok(dest) = crate::import::trash(p, &tr)
    {
        trashed = Some(dest);
    }
    sqlx::query("DELETE FROM media_items WHERE id = ?")
        .bind(&id)
        .execute(db)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(Json(
        json!({"ok": true, "id": id, "trashed": trashed.map(|x| x.to_string_lossy().to_string())}),
    ))
}

/// Library routes: items, tags, collections, notifications, release profiles,
/// and under `media` the metadata, playback and subtitle endpoints.
pub(crate) fn routes() -> Router<AppState> {
    #[cfg_attr(not(feature = "arr"), allow(unused_mut))]
    let mut router = Router::new()
        .route("/api/v1/items", get(list_items))
        .route("/api/v1/items/latest", get(list_latest))
        .route("/api/v1/items/{id}", get(get_item).delete(delete_item))
        .route("/api/v1/items/{id}/monitor", post(set_monitor_mode))
        .route("/api/v1/items/{id}/nfo", get(read_nfo).post(write_nfo))
        .route("/api/v1/items/{id}/identify", post(identify_item))
        .route("/api/v1/items/needs-confirmation", get(needs_confirmation))
        .route("/api/v1/items/{id}/profile", post(set_item_profile))
        .route("/api/v1/items/{id}/path", post(set_item_path))
        .route("/api/v1/items/{id}/move", post(move_item))
        .route(
            "/api/v1/items/{id}/genres",
            get(item_genres_list).post(add_item_genres),
        )
        .route("/api/v1/items/{id}/persons", post(add_item_persons))
        .route("/api/v1/genres", get(list_genres))
        .route("/api/v1/persons", get(list_persons))
        .route("/api/v1/items/{id}/subtitles", get(list_item_subtitles))
        .route(
            "/api/v1/items/{id}/playback",
            get(get_playback).post(set_playback),
        )
        .route("/api/v1/items/bulk", post(bulk_edit_items))
        .route("/api/v1/search/all", get(search_all))
        .route(
            "/api/v1/release-profiles",
            get(list_release_profiles).post(add_release_profile),
        )
        .route(
            "/api/v1/release-profiles/{id}",
            delete(delete_release_profile),
        )
        .route(
            "/api/v1/collections",
            get(list_collections).post(create_collection),
        )
        .route("/api/v1/collections/{id}", delete(delete_collection))
        .route("/api/v1/collections/{id}/items", post(add_collection_item))
        .route("/api/v1/studios", get(list_studios).post(create_studio))
        .route("/api/v1/studios/{id}", delete(delete_studio))
        .route(
            "/api/v1/scheduled-tasks",
            get(list_scheduled_tasks).post(add_scheduled_task),
        )
        .route(
            "/api/v1/scheduled-tasks/{id}",
            delete(delete_scheduled_task),
        )
        .route("/api/v1/subtitles", get(list_subtitles))
        .route(
            "/api/v1/notifications",
            get(list_notifications).post(add_notification),
        )
        .route("/api/v1/notifications/{id}", delete(delete_notification))
        .route("/api/v1/wanted", get(list_wanted))
        .route("/api/v1/calendar", get(list_calendar))
        .route("/api/v1/issues", get(list_issues).post(create_issue))
        .route("/api/v1/tags", get(list_tags).post(create_tag))
        .route("/api/v1/tags/{id}", delete(delete_tag))
        .route(
            "/api/v1/items/{id}/tags",
            get(list_item_tags).post(add_item_tag),
        )
        .route("/api/v1/items/{id}/tags/{tag_id}", delete(remove_item_tag));

    #[cfg(feature = "arr")]
    if crate::features::enabled("arr") {
        router = router
            .route(
                "/api/v1/import-lists",
                get(list_import_lists).post(add_import_list),
            )
            .route("/api/v1/import-lists/{id}", delete(delete_import_list))
            .route("/api/v1/import-lists/{id}/sync", post(sync_import_list))
            .route("/api/v1/cutoff-unmet", get(cutoff_unmet))
            .route(
                "/api/v1/crossseed",
                get(list_crossseeds).post(detect_crossseed),
            )
            .route("/api/v1/crossseed/{id}", delete(delete_crossseed))
            .route("/api/v1/items/{id}/upgrade", post(upgrade_item))
            .route("/api/v1/items/{id}/regrab", post(regrab_item));
    }

    #[cfg(feature = "media")]
    if crate::features::enabled("media") {
        router = router
            .route("/api/v1/metadata/movie/search", get(metadata_movie_search))
            .route(
                "/api/v1/metadata/series/search",
                get(metadata_series_search),
            )
            .route("/api/v1/metadata/movie/{id}", get(metadata_movie))
            .route("/api/v1/metadata/series/{id}", get(metadata_series))
            .route(
                "/api/v1/metadata/series/{id}/season/{season}",
                get(metadata_season),
            )
            .route("/api/v1/metadata/match", post(metadata_match))
            .route("/api/v1/items/{id}/poster", get(item_poster))
            .route("/api/v1/items/{id}/backdrop", get(item_backdrop))
            .route("/api/v1/items/{id}/logo", get(item_logo))
            .route("/api/v1/items/{id}/details", get(item_details))
            .route("/api/v1/items/{id}/episodes", get(series_episodes))
            .route("/api/v1/items/{id}/episode-details", get(episode_details))
            .route("/api/v1/metadata/find", get(metadata_find))
            .route("/api/v1/metadata/tvdb/search", get(tvdb_search))
            .route("/api/v1/images", get(image_proxy))
            .route("/api/v1/discover", get(metadata_discover))
            .route("/api/v1/confirmations", get(list_confirmations))
            .route(
                "/api/v1/confirmations/{id}/accept",
                post(accept_confirmation),
            )
            .route(
                "/api/v1/confirmations/{id}/dismiss",
                post(dismiss_confirmation),
            )
            .route("/api/v1/confirmations/{id}", delete(delete_confirmation))
            .route(
                "/api/v1/settings/metadata",
                get(get_metadata_settings).post(save_metadata_settings),
            )
            .route("/api/v1/items/add", post(add_item))
            .route("/api/v1/orphans", get(orphan_scan))
            .route("/api/v1/orphans/scan", post(orphan_scan))
            .route("/api/v1/import/manual", post(manual_import))
            .route(
                "/api/v1/naming-templates",
                get(get_naming_templates).post(set_naming_templates),
            )
            .route("/api/v1/watch", get(get_watch_state).post(set_watch_state))
            .route("/api/v1/import/failures", get(import_failures))
            .route("/api/v1/subtitles/search", get(subtitle_search))
            .route(
                "/api/v1/items/{id}/subtitles/search",
                get(item_subtitle_search),
            )
            .route(
                "/api/v1/items/{id}/subtitles/fetch",
                post(item_subtitle_fetch),
            )
            .route("/api/v1/subtitles/download", post(subtitle_download))
            .route("/api/v1/subtitles/upgrade", post(subtitle_upgrade))
            .route("/api/v1/subtitles/upgrade-all", post(subtitle_upgrade_all))
            .route("/api/v1/items/{id}/playback-info", get(playback_info))
            .route("/api/v1/items/{id}/media-info", get(media_info))
            .route("/api/v1/items/{id}/intro", get(item_intro))
            .route("/api/v1/items/{id}/stream", get(playback_stream))
            .route("/api/v1/items/{id}/preview", get(item_preview))
            .route("/api/v1/items/{id}/master.m3u8", get(playback_master))
            .route("/api/v1/items/{id}/play-queue", get(play_queue))
            .route("/api/v1/items/{id}/tracks", get(item_tracks))
            .route("/api/v1/items/{id}/subtitles.vtt", get(item_subtitles))
            .route(
                "/api/v1/items/{id}/playback-session",
                post(create_playback_session),
            )
            .route(
                "/api/v1/playback/{session_id}/master.m3u8",
                get(session_master),
            )
            .route("/api/v1/playback/{session_id}/status", get(session_status))
            .route(
                "/api/v1/playback/{session_id}/position",
                post(session_position),
            )
            .route("/api/v1/playback/{session_id}/stop", post(session_stop))
            .route(
                "/api/v1/playback/{session_id}/{segment}",
                get(session_segment),
            )
            .route("/api/v1/items/{id}/transcode-status", get(playback_status))
            .route("/api/v1/items/{id}/transcode/stop", post(stop_transcode))
            .route("/api/v1/items/{id}/{segment}", get(playback_segment));
    }

    router
}
