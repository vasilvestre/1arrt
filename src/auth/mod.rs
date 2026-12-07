pub mod proxy;

use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};

/// The identity `proxy_auth` (see `src/web/mod.rs`) resolved for this
/// request, if any, threaded through via a request extension. Handlers
/// enforcing per-user permissions read it with `Option<Extension<CurrentUser>>`
/// rather than re-deriving trust from headers themselves, so there is a
/// single place (`proxy_auth`) that decides whether a forwarded identity is
/// trusted.
#[derive(Debug, Clone)]
pub struct CurrentUser {
    /// The persisted `users.id`, when the identity maps to a stored row.
    pub id: Option<String>,
    pub name: String,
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
