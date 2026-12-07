// Handlers and request types of a disabled feature stay compiled but unused.
#![cfg_attr(
    not(all(feature = "media", feature = "arr", feature = "platform")),
    allow(dead_code)
)]

pub mod api;
pub mod auth;
pub mod branding;
pub mod config;
pub mod db;
pub mod domain;
#[cfg(feature = "arr")]
pub mod download;
#[cfg(feature = "media")]
pub mod import;
#[cfg(feature = "arr")]
pub mod indexers;
#[cfg(feature = "platform")]
pub mod jellyfin;
pub mod logs;
#[cfg(feature = "media")]
pub mod media;
#[cfg(feature = "media")]
pub mod naming;
#[cfg(feature = "plugins")]
pub mod plugins;
#[cfg(feature = "arr")]
pub mod quality;
pub mod redact;
pub mod web;

// Stable crate-level re-exports keep external paths working after the modules
// moved into their parent directories.
pub use api::mcp;
pub use config::features;
pub use config::ffmpeg;
#[cfg(feature = "media")]
pub use import::importer;
#[cfg(feature = "arr")]
pub use indexers::rss;
#[cfg(feature = "media")]
pub use media::streaming;
pub use web::notifications;
