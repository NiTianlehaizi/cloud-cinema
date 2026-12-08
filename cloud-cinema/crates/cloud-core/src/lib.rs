//! Shared MIT core engine (`cloud-core`) powering both:
//! - Scheme 1: CloudCinema Tauri v2 Desktop App
//! - Scheme 2: CloudBridge Jellyfin Sidecar Daemon

pub mod bluray;
pub mod crypto;
pub mod db;
pub mod error;
pub mod models;
pub mod player;
pub mod providers;
pub mod proxy;
pub mod scraper;

pub use error::{CloudError, Result};
pub use models::*;
