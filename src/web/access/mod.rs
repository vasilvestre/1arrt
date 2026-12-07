//! Remote access: listen addresses, IP allow-list, trusted proxies and basic auth.
//!
//! The UI edits these settings and they live in SQLite (`settings.access`).
//! `[access]` in config.toml only seeds a fresh install and is what "Reset"
//! returns to. Changes apply live: new addresses are bound before old ones are
//! dropped, and a failed bind leaves everything as it was.
//!
//! A client on loopback (no `X-Forwarded-For` from a trusted proxy) always
//! bypasses the allow-list and basic auth, so a bad setting can be fixed from
//! the machine itself.

mod api;
mod guard;
mod manager;
mod settings;

pub use api::routes;
pub use guard::{Client, middleware};
pub use manager::{Access, peek_url_base};
pub use settings::Settings;
