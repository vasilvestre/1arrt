pub mod proxy;

use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};

/// The authenticated caller for the current request, in one shape whatever
/// the auth source (reverse proxy, API key, or the permissive local install).
/// Handlers read this instead of re-parsing headers or trusting a proxy-only
/// type, so admin checks work on every install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurrentUser {
    /// The persisted user id, when the caller maps to a row in `users`.
    pub id: Option<String>,
    /// The display name.
    pub name: String,
    /// The role: `"admin"` or `"user"`.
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


