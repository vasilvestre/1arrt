//! Settings > General: server name, slogan and login disclaimer shown to
//! Jellyfin-compatible clients. See `crate::config::branding` for storage.

use super::*;
use crate::config::branding::{self, Branding};

/// Current branding. Always available, with no feature gate: it is core
/// server identity, not an optional module.
pub(crate) async fn get_general_settings(
    State(s): State<AppState>,
) -> Result<Json<Branding>, ApiError> {
    Ok(Json(branding::load(s.db.as_ref()).await))
}

/// Save the branding. Applies at once; an empty `server_name` reverts to the
/// default (`onerarrt`), and empty slogan/disclaimer clear those settings.
pub(crate) async fn save_general_settings(
    State(s): State<AppState>,
    user: Option<Extension<CurrentUser>>,
    Json(body): Json<Branding>,
) -> Result<Json<Branding>, ApiError> {
    require_admin(user.as_ref().map(|Extension(user)| user))?;
    let pool = db_pool(&s)?;
    branding::save(pool, &body)
        .await
        .map_err(|error| ApiError::from(db_error(error)))?;
    Ok(Json(branding::load(Some(pool)).await))
}
