use super::*;
use crate::update::{Channel, UpdateError};

#[derive(Deserialize)]
pub(crate) struct UpdateCheckQuery {
    channel: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct InstallUpdateRequest {
    channel: Option<String>,
}

fn parse_channel(value: Option<&str>) -> Result<Channel, ApiError> {
    match value {
        None => Ok(Channel::Stable),
        Some(value) => Channel::parse(value)
            .ok_or_else(|| ApiError::bad_request("channel must be stable or dev")),
    }
}

fn update_error(error: UpdateError) -> ApiError {
    match error {
        UpdateError::Conflict(message) => ApiError::conflict(message),
        UpdateError::Unsupported(message) => ApiError::bad_request(message),
        UpdateError::Upstream(message) | UpdateError::Install(message) => {
            ApiError::bad_gateway(message)
        }
    }
}

pub(crate) async fn check_update(
    user: Option<axum::extract::Extension<CurrentUser>>,
    Query(query): Query<UpdateCheckQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(user.as_ref().map(|axum::extract::Extension(user)| user))?;
    let channel = parse_channel(query.channel.as_deref())?;
    let info = crate::update::check(channel).await.map_err(update_error)?;
    let value = serde_json::to_value(info)
        .map_err(|error| ApiError::service_unavailable(error.to_string()))?;
    Ok(Json(value))
}

pub(crate) async fn install_update(
    user: Option<axum::extract::Extension<CurrentUser>>,
    Json(request): Json<InstallUpdateRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(user.as_ref().map(|axum::extract::Extension(user)| user))?;
    let channel = parse_channel(request.channel.as_deref())?;
    let info = crate::update::install(channel)
        .await
        .map_err(update_error)?;
    crate::update::schedule_restart();
    let value = serde_json::json!({"ok": true, "update": info});
    Ok(Json(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn non_admin_cannot_check_updates() {
        let user = CurrentUser {
            id: Some("bob".into()),
            name: "bob".into(),
            role: "user".into(),
        };
        let result = check_update(
            Some(axum::extract::Extension(user)),
            Query(UpdateCheckQuery {
                channel: Some("dev".into()),
            }),
        )
        .await;
        assert!(result.is_err());
    }

    #[test]
    fn rejects_unknown_channel() {
        assert!(parse_channel(Some("beta")).is_err());
        assert!(parse_channel(None).is_ok());
    }
}
