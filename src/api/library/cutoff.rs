//! Cut-off unmet view: items whose current quality is below their profile cut-off.

use super::*;
use crate::quality::{Quality, builtin_profile};

pub(crate) async fn cutoff_unmet(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT id, kind, title, year, quality_profile, metadata_json FROM media_items WHERE quality_profile IS NOT NULL AND quality_profile != ''",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let mut items = Vec::new();
    for row in rows {
        let profile_name: String = row.get("quality_profile");
        let Ok(profile) = builtin_profile(&profile_name) else {
            continue;
        };
        let Some(cutoff) = profile.cutoff else {
            continue;
        };
        let metadata: Option<String> = row.try_get("metadata_json").ok();
        let current: Option<Quality> = metadata
            .as_deref()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok())
            .and_then(|value| value["quality"].as_str().map(Quality::parse))
            .flatten();
        let unmet = current.is_none_or(|quality| !profile.cutoff_reached(quality));
        if unmet {
            items.push(json!({
                "id": row.get::<String,_>("id"),
                "kind": row.get::<String,_>("kind"),
                "title": row.get::<String,_>("title"),
                "year": row.try_get::<i64,_>("year").ok(),
                "quality_profile": profile_name,
                "current_quality": current.map(|q| q.as_str()),
                "cutoff": cutoff.as_str(),
            }));
        }
    }
    Ok(Json(json!(items)))
}

pub(crate) async fn upgrade_item(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let row =
        sqlx::query("SELECT title, quality_profile, metadata_json FROM media_items WHERE id = ?")
            .bind(&id)
            .fetch_optional(pool)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?
            .ok_or_else(|| ApiError::not_found(format!("item not found: {id}")))?;
    let title: String = row.get("title");
    let profile_name: Option<String> = row.try_get("quality_profile").ok();
    let Some(profile_name) = profile_name.filter(|name| !name.is_empty()) else {
        return Ok(Json(json!({
            "upgraded": false,
            "reason": "item has no quality profile",
        })));
    };
    let profile = builtin_profile(&profile_name)
        .map_err(|_| ApiError::bad_request(format!("unknown profile: {profile_name}")))?;
    let metadata: Option<String> = row.try_get("metadata_json").ok();
    let current: Option<Quality> = metadata
        .as_deref()
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok())
        .and_then(|value| value["quality"].as_str().map(Quality::parse))
        .flatten();
    if let (Some(cutoff), Some(current)) = (profile.cutoff, current)
        && profile.cutoff_reached(current)
    {
        return Ok(Json(json!({
            "upgraded": false,
            "reason": "cut-off already met",
            "current_quality": current.as_str(),
            "cutoff": cutoff.as_str(),
        })));
    }

    let configured = s.indexers.lock().unwrap().clone();
    let mut releases = Vec::new();
    if configured.is_empty() {
        releases = LocalTestIndexer::default()
            .search(&title)
            .await
            .map_err(ApiError::from)?;
    } else {
        for cfg in configured {
            if let Ok(mut found) = crate::indexers::build_indexer(&cfg).search(&title).await {
                releases.append(&mut found);
            }
        }
    }
    let releases = apply_restrictions(&s, releases).await;
    let releases = apply_blacklist(&s, releases).await;
    let best = crate::quality::rank(&profile, &releases)
        .into_iter()
        .find(|(_, score)| score.rejected.is_none());

    let Some((release, score)) = best else {
        return Ok(Json(json!({
            "upgraded": false,
            "reason": "no acceptable release",
            "candidates": releases.len(),
        })));
    };

    let mut grabbed = false;
    let client = s.download_client.lock().unwrap().clone();
    if let Some(client) = client {
        let url = super::release_url(&release);
        let grab = crate::download::pipeline::Release {
            url: &url,
            title: &release.title,
            request_id: None,
            item_id: Some(id.as_str()),
        };
        if !url.is_empty() && super::grab_release(&s, client.as_ref(), grab).await.is_ok() {
            grabbed = true;
        }
    }
    Ok(Json(json!({
        "upgraded": true,
        "grabbed": grabbed,
        "release": {
            "title": release.title,
            "indexer": release.indexer,
            "size": release.size,
            "download_url": release.download_url,
        },
        "score": {
            "total": score.total,
            "rejected": score.rejected,
        },
    })))
}

#[derive(Deserialize, Default)]
pub(crate) struct RegrabReq {
    #[serde(default)]
    dry_run: bool,
    #[serde(default)]
    client: Option<String>,
}

pub(crate) async fn regrab_item(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<RegrabReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let row = sqlx::query("SELECT title, quality_profile FROM media_items WHERE id = ?")
        .bind(&id)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?
        .ok_or_else(|| ApiError::not_found(format!("item not found: {id}")))?;
    let title: String = row.get("title");
    let profile_name: Option<String> = row.try_get("quality_profile").ok();
    let profile = profile_name
        .as_deref()
        .filter(|name| !name.is_empty())
        .and_then(|name| builtin_profile(name).ok());

    let configured = s.indexers.lock().unwrap().clone();
    let mut releases = Vec::new();
    if configured.is_empty() {
        releases = LocalTestIndexer::default()
            .search(&title)
            .await
            .map_err(ApiError::from)?;
    } else {
        for cfg in configured {
            if let Ok(mut found) = crate::indexers::build_indexer(&cfg).search(&title).await {
                releases.append(&mut found);
            }
        }
    }
    let releases = apply_restrictions(&s, releases).await;
    let releases = apply_blacklist(&s, releases).await;
    let releases = apply_release_profiles(&s, releases).await;
    let candidates = releases.len();
    let best = match &profile {
        Some(profile) => crate::quality::rank(profile, &releases)
            .into_iter()
            .find(|(_, score)| score.rejected.is_none())
            .map(|(release, _)| release),
        None => releases.into_iter().next(),
    };
    let Some(release) = best else {
        return Ok(Json(json!({
            "grabbed": false,
            "candidates": candidates,
            "reason": "no acceptable release",
        })));
    };
    let preview = json!({
        "title": release.title,
        "indexer": release.indexer,
        "size": release.size,
        "download_url": release.download_url,
    });
    if req.dry_run {
        return Ok(Json(json!({
            "grabbed": false,
            "dry_run": true,
            "candidates": candidates,
            "selected": preview,
        })));
    }
    let selected_client = req.client.as_deref().map(|name| name.trim().to_string());
    let client: Option<Arc<dyn DownloadClient>> = if let Some(name) = &selected_client {
        s.download_client_cfgs
            .lock()
            .unwrap()
            .iter()
            .find(|cfg| cfg.name.eq_ignore_ascii_case(name))
            .cloned()
            .map(|cfg| {
                Arc::new(crate::download::QBittorrentClient::with_paths(
                    cfg.url,
                    cfg.username.unwrap_or_default(),
                    cfg.password.unwrap_or_default(),
                    cfg.save_path,
                    cfg.category,
                    cfg.tags,
                )) as Arc<dyn DownloadClient>
            })
    } else {
        s.download_client
            .lock()
            .unwrap()
            .clone()
            .map(|client| client as Arc<dyn DownloadClient>)
    };
    let Some(client) = client else {
        return Ok(Json(json!({
            "grabbed": false,
            "candidates": candidates,
            "selected": preview,
            "reason": "no download client configured",
        })));
    };
    let url = super::release_url(&release);
    if url.is_empty() {
        return Ok(Json(json!({
            "grabbed": false,
            "candidates": candidates,
            "selected": preview,
            "reason": "release has no download URL",
        })));
    }
    let grab = crate::download::pipeline::Release {
        url: &url,
        title: &release.title,
        request_id: None,
        item_id: Some(id.as_str()),
    };
    match super::grab_release(&s, client.as_ref(), grab).await {
        Ok(hash) => Ok(Json(json!({
            "grabbed": true,
            "candidates": candidates,
            "selected": preview,
            "hash": hash,
        }))),
        Err(error) => Ok(Json(json!({
            "grabbed": false,
            "candidates": candidates,
            "selected": preview,
            "reason": error.message,
        }))),
    }
}
