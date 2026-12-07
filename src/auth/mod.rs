pub mod proxy;

use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};

/// The caller identity that [`crate::web::proxy_auth`] resolves for a request
/// and inserts as a request extension. Handlers read it through
/// `Option<Extension<CurrentUser>>`; a missing extension means no identity
/// middleware ran, which the permissive default treats as admin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CurrentUser {
    /// Stable user id, `None` when the identity has no stored row.
    pub id: Option<String>,
    /// User name as asserted by the proxy, API key or OIDC token.
    pub name: String,
    /// `admin` or `user`.
    pub role: String,
}

impl CurrentUser {
    pub fn is_admin(&self) -> bool {
        self.role == "admin"
    }
}

pub fn hash_password(password: &str) -> Result<String, String> {
    Argon2::default()
        .hash_password(password.as_bytes())
        .map(|h| h.to_string())
        .map_err(|e| e.to_string())
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    if let Ok(parsed) = PasswordHash::new(hash) {
        Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok()
    } else {
        false
    }
}

pub fn generate_csrf() -> String {
    uuid::Uuid::new_v4().to_string()
}
