use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    Movie,
    Tv,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DiscType {
    Remux,
    Bdmv,
    Iso,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RemoteEntry {
    pub provider: String, // "quark" | "115" | "openlist" | "webdav" | "local" | "strm" | plugin id
    pub account_id: String,
    pub node_id: String,          // fid / cid / relative path / local path
    pub pick_code: Option<String>, // 115 pickcode
    pub name: String,
    pub path: String,
    pub size: u64,
    pub is_dir: bool,
    pub updated_at_ms: i64,
    pub disc_type: Option<DiscType>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StreamVariant {
    pub resolution: String, // "raw" | "4k" | "2k" | "super" | "high" | "normal"
    pub url: String,
    pub format: String, // "direct" | "m3u8" | "mp4"
    pub headers: BTreeMap<String, String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub bitrate: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ResolvedStream {
    pub url: String,
    pub headers: BTreeMap<String, String>,
    pub content_length: Option<u64>,
    pub expires_at_ms: i64,
    pub is_hls: bool,
    pub fallback_variants: Vec<StreamVariant>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct QrLoginSession {
    pub provider: String,
    pub session_token: String,
    pub qr_url: String,
    pub extra: BTreeMap<String, String>, // e.g. 115 sign/time
    pub expires_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum QrPollState {
    Waiting,
    Scanned,
    Success,
    Expired,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct QrPollResult {
    pub state: QrPollState,
    pub message: String,
    pub credential: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AccountStatus {
    pub provider: String,
    pub account_id: String,
    pub nickname: String,
    pub member_type: String,
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub valid: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ParsedMediaName {
    pub clean_title: String,
    pub raw_title: String,
    pub kind: MediaKind,
    pub year: Option<u16>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub disc_type: Option<DiscType>,
    pub tech_badges: Vec<String>,
    pub is_noise: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EpisodeMetadata {
    pub season_number: u32,
    pub episode_number: u32,
    pub title: String,
    pub overview: String,
    pub still_url: Option<String>,
    pub air_date: Option<String>,
    pub runtime_sec: Option<u32>,
    pub rating: Option<f64>,
    pub director: Option<String>,
    pub guest_stars: Vec<String>,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TagRecord {
    pub id: i64,
    pub name: String,
    pub category: String, // genre | studio | keyword | episode_type | tech | source | person | custom
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
