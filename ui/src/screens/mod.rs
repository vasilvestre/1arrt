pub mod activity_views;
pub mod discover_views;
pub mod guest;
pub mod library_views;
pub mod system_views;
pub mod toolbars;

pub use activity_views::{downloads, history, requests, tasks};
pub use discover_views::{calendar, discover, import_lists, search, subtitles};
pub use library_views::{
    collections, detail, episode, home, library, seasons, studios, titles, wanted,
};
pub use system_views::{login, player, settings};
