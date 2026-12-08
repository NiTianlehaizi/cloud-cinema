//! Process-isolated External Cloud Provider Plugin Protocol (MIT).
//!
//! Main MIT host (`cloud-core` / `cloud-bridge` / Tauri desktop) communicates with
//! optional external provider binaries (e.g., an independent AGPL-3.0 `providers-extra`
//! process hosting YunX-derived UC / 123 / 139 / Xunlei / GuangYa adapters) strictly
//! over loopback HTTP + JSON with a per-session Bearer token:
//!
//! - `GET  /provider/health`
//! - `POST /provider/auth`
//! - `POST /provider/list`
//! - `POST /provider/resolve`

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const PROTOCOL_VERSION: &str = "1.0";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HealthResponse {
    pub protocol_version: String,
    pub plugin_name: String,
    pub plugin_version: String,
    pub license: String,
    pub providers: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum AuthAction {
    CheckStatus {
        credential: String,
    },
    StartQrLogin,
    PollQrLogin {
        session_token: String,
    },
    PasswordLogin {
        account: String,
        password: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthRequest {
    pub provider: String,
    pub account_id: String,
    #[serde(flatten)]
    pub action: AuthAction,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthResponse {
    pub status: String, // "ok" | "waiting" | "expired" | "failed"
    pub message: String,
    pub nickname: Option<String>,
    pub updated_credential: Option<String>,
    pub qr_url: Option<String>,
    pub session_token: Option<String>,
    pub total_bytes: Option<u64>,
    pub used_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PluginRemoteEntry {
    pub provider: String,
    pub account_id: String,
    pub node_id: String,
    pub pick_code: Option<String>,
    pub name: String,
    pub path: String,
    pub size: u64,
    pub is_dir: bool,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListRequest {
    pub provider: String,
    pub account_id: String,
    pub credential: String,
    pub node_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListResponse {
    pub entries: Vec<PluginRemoteEntry>,
    pub updated_credential: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolveRequest {
    pub provider: String,
    pub account_id: String,
    pub credential: String,
    pub entry: PluginRemoteEntry,
    pub force_refresh: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ResolveResponse {
    pub url: String,
    pub headers: BTreeMap<String, String>,
    pub content_length: Option<u64>,
    pub expires_at_ms: i64,
    pub is_hls: bool,
    pub updated_credential: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginErrorResponse {
    pub code: String,
    pub message: String,
}
