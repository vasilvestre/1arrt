// Handlers and request types of a disabled feature stay compiled but unused.
#![cfg_attr(
    not(all(feature = "media", feature = "arr", feature = "platform")),
    allow(dead_code)
)]

pub mod api;
pub mod auth;
pub mod config;
pub mod db;
pub mod domain;
#[cfg(feature = "arr")]
pub mod download;
pub mod guest;
#[cfg(feature = "media")]
pub mod import;
#[cfg(feature = "arr")]
pub mod indexers;
#[cfg(feature = "platform")]
pub mod jellyfin;
#[cfg(feature = "media")]
pub mod media;
pub mod observability;
#[cfg(feature = "plugins")]
pub mod plugins;
pub mod update;
pub mod web;

// Stable crate-level re-exports keep external paths working after the modules
// moved into their parent directories.
pub use api::mcp;
pub use domain::features;
pub use domain::ffmpeg;
#[cfg(feature = "media")]
pub use domain::naming;
#[cfg(feature = "arr")]
pub use domain::quality;
#[cfg(feature = "media")]
pub use import::importer;
#[cfg(feature = "arr")]
pub use indexers::rss;
#[cfg(feature = "media")]
pub use media::streaming;
pub use observability::{logs, redact};
pub use web::notifications;
