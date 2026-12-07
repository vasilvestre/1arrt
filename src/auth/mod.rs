pub mod proxy;

use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};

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

/// The identity `crate::web`'s proxy-auth middleware resolved for the current
/// request, attached as a request extension so handlers can gate admin-only
/// operations. Absent when no identity was asserted for the request (no
/// reverse-proxy headers, bearer token, or API key); callers treat that the
/// same as `admin`, matching the existing behaviour of installs that have
/// not configured authentication at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurrentUser {
    pub id: Option<String>,
    pub name: String,
    pub role: String,
}

impl CurrentUser {
    pub fn is_admin(&self) -> bool {
        self.role == "admin"
    }
}
