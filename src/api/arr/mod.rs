pub(crate) mod arr_compat;
pub mod release_settings;
pub(crate) mod requests;
pub(crate) mod seerr;

use super::*;

pub(crate) use arr_compat::*;
pub(crate) use release_settings::*;
pub(crate) use requests::*;
pub(crate) use seerr::*;

/// Arr routes: user requests, Seerr compatibility, the Radarr/Sonarr v3 shim,
/// and the release settings (delays, restrictions, trash, filters, RSS, push,
/// automations, IRC and cross-seeding).
pub(crate) fn routes() -> Router<AppState> {
    let mut router = Router::new();
    if crate::features::enabled("arr") {
        router = router
            .route("/api/v1/requests", get(list_requests).post(create_request))
            .route("/api/v1/requests/{id}/approve", post(approve_request))
            .route("/api/v1/requests/{id}/decline", post(decline_request))
            .route("/api/v1/requests/{id}", delete(delete_request))
            .route("/api/v1/request", get(seerr_list).post(seerr_create))
            .route("/api/v1/request/count", get(seerr_count))
            .route("/api/v1/request/{id}", get(seerr_get))
            .route("/api/v1/request/{id}/approve", post(seerr_approve))
            .route("/api/v1/request/{id}/decline", post(seerr_decline))
            .route("/api/v1/issue", get(seerr_issues).post(seerr_create_issue))
            .route("/api/v1/issue/{id}/comment", post(seerr_add_comment))
            .route("/api/v1/issue/{id}/comments", get(seerr_comments))
            .route("/api/v1/media", get(seerr_media))
            .route("/api/v1/user/{id}/requests", get(seerr_user_requests))
            .route(
                "/api/v1/settings/requests",
                get(get_request_settings).post(save_request_settings),
            )
            .route(
                "/api/v1/delay-profiles",
                get(list_delay_profiles).post(add_delay_profile),
            )
            .route("/api/v1/delay-profiles/{id}", delete(delete_delay_profile))
            .route(
                "/api/v1/restrictions",
                get(list_restrictions).post(add_restriction),
            )
            .route("/api/v1/restrictions/{id}", delete(delete_restriction))
            .route("/api/v1/trash/preview", post(trash_preview))
            .route("/api/v1/trash/apply", post(trash_apply))
            .route("/api/v1/custom-formats", get(list_custom_formats))
            .route(
                "/api/v1/rss/sync",
                get(rss_sync_status).post(trigger_rss_sync),
            )
            .route("/api/v1/rss/config", post(set_rss_sync))
            .route("/api/v1/rss/releases", get(list_rss_releases))
            .route("/api/v1/rss/feeds", get(list_rss_feeds).post(add_rss_feed))
            .route("/api/v1/rss/feeds/{id}", delete(delete_rss_feed))
            .route("/api/v1/rss/feeds/{id}/sync", post(sync_rss_feed))
            .route(
                "/api/v1/push/targets",
                get(list_push_targets).post(add_push_target),
            )
            .route("/api/v1/push/targets/{id}", delete(delete_push_target))
            .route("/api/v1/push", post(push_release))
            .route("/api/v1/quality/explain", post(explain_score))
            .route("/api/v1/filters", get(list_filters).post(add_filter))
            .route("/api/v1/filters/{id}", delete(delete_filter))
            .route("/api/v1/filters/test", post(filter_test))
            .route(
                "/api/v1/trash/sources",
                get(list_trash_sources).post(add_trash_source),
            )
            .route("/api/v1/trash/sources/{id}", delete(delete_trash_source))
            .route("/api/v1/trash/sources/{id}/sync", post(sync_trash_source))
            .route(
                "/api/v1/automations",
                get(list_automations).post(add_automation),
            )
            .route("/api/v1/automations/{id}", delete(delete_automation))
            .route("/api/v1/automations/{id}/run", post(run_automation))
            .route(
                "/api/v1/irc/networks",
                get(list_irc_networks).post(add_irc_network),
            )
            .route("/api/v1/irc/networks/{id}", delete(delete_irc_network))
            .route(
                "/api/v1/irc/announces",
                get(list_announces).post(ingest_announce),
            )
            .route("/api/v3/movie", get(v3_movies))
            .route("/api/v3/series", get(v3_series))
            .route("/api/v3/queue", get(v3_queue))
            .route("/api/v3/history", get(v3_history))
            .route("/api/v3/calendar", get(v3_calendar))
            .route("/api/v3/wanted/missing", get(v3_wanted_missing))
            .route("/api/v3/system/status", get(v3_system_status))
            .route(
                "/api/v3/command",
                get(v3_command_list).post(v3_command_create),
            )
            .route("/api/v3/command/{id}", get(v3_command_get))
            .route("/api/v3/rootfolder", get(v3_rootfolder))
            .route("/api/v3/qualityprofile", get(v3_qualityprofile))
            .route("/api/v3/indexer", get(v3_indexer))
            .route("/api/v3/tag", get(v3_tag))
            .route("/api/v3/downloadclient", get(v3_downloadclient));
    }
    router
}
