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
        let url = if !release.download_url.is_empty() {
            release.download_url.clone()
        } else {
            release.magnet.clone().unwrap_or_default()
        };
        if !url.is_empty() && client.add(&url).await.is_ok() {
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
