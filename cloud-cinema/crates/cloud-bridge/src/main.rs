//! Scheme 2A: `cloud-bridge` Sidecar Daemon for stock Jellyfin (MIT).
//!
//! Shares `crates/cloud-core` directly with Scheme 1 (Tauri v2 Desktop):
//! - Web Control Panel (`GET /`) for Quark/115 QR & Cookie auth, OpenList/WebDAV/Local/ExternalPlugin sources
//! - Deterministic accelerated stream proxy (`GET/HEAD /stream/{provider}/{account}/{node}`)
//! - STRM + Episode `.nfo` (`<tag>`) sync engine (`POST /api/sync`)
//! - 5-Player Framework launcher (`POST /api/jellyfin/play`) with Win32 PotPlayer `WM_USER` & VLC HTTP
//!   real-time progress sync back to stock Jellyfin `/Sessions/Playing/*`
//! - Jellyfin Web Enhancer asset host (`/assets/cloud-jellyfin-enhancer.js|.css|.user.js`)

mod enhancer;
mod player_sync;
mod state;
mod stream;
mod sync;
mod web_ui;

use axum::{
    body::Bytes,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{any, get, patch, post},
    Json, Router,
};
use cloud_core::models::{QrPollState, RemoteEntry};
use cloud_core::player::{build_launch_command, LaunchRequest, PlayerSettings};
use cloud_core::providers::pan115::{Pan115Config, Pan115Provider};
use cloud_core::providers::quark::{QuarkConfig, QuarkProvider};
use player_sync::{
    detect_installed_players, launch_and_track_jellyfin_playback, DetectedPlayer,
    JellyfinPlayRequest, JellyfinPlayResponse,
};
use serde::{Deserialize, Serialize};
use state::{
    ActivePlaybackInfo, BridgeConfig, BridgeState, FolderBinding, LibraryCategory,
    LibraryDefinition, SavedSource, SyncReport,
};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::net::TcpListener;
use tower_http::cors::CorsLayer;

#[derive(Serialize)]
struct BridgeHealth {
    service: &'static str,
    version: &'static str,
    license: &'static str,
    proxy_addr: Option<String>,
    active_streams: usize,
    registered_providers: Vec<String>,
    strm_output_dir: String,
    jellyfin_url: String,
}

#[derive(Deserialize)]
struct CoreConfigPatch {
    jellyfin_url: Option<String>,
    jellyfin_api_key: Option<String>,
    strm_output_dir: Option<PathBuf>,
}

#[derive(Deserialize)]
struct BuildPlayerCmdReq {
    settings: PlayerSettings,
    target: String,
    title: String,
    start_sec: u64,
    #[serde(default)]
    subtitle_paths: Vec<PathBuf>,
    #[serde(default)]
    is_bluray_disc_root: bool,
    session_id: String,
}

#[derive(Serialize)]
struct BuildPlayerCmdResp {
    program: String,
    args: Vec<String>,
    ipc_endpoint: Option<String>,
}

#[derive(Serialize)]
struct QrStartResp {
    session_id: String,
    qr_url: String,
    expires_at_ms: i64,
}

#[derive(Serialize)]
struct QrPollResp {
    state: QrPollState,
    message: String,
}

async fn health_handler(State(state): State<Arc<BridgeState>>) -> Json<BridgeHealth> {
    let proxy_addr = state.proxy.bound_addr().await.map(|a| a.to_string());
    let cfg = state.config.read().await;
    Json(BridgeHealth {
        service: "cloud-bridge",
        version: env!("CARGO_PKG_VERSION"),
        license: "MIT",
        proxy_addr,
        active_streams: state.proxy.active_stream_count(),
        registered_providers: state.registry.list_keys(),
        strm_output_dir: cfg.strm_output_dir.to_string_lossy().to_string(),
        jellyfin_url: cfg.jellyfin_url.clone(),
    })
}

async fn get_config_handler(State(state): State<Arc<BridgeState>>) -> Json<BridgeConfig> {
    let mut cfg = state.config.read().await.clone();
    // Redact encrypted credentials in API output
    for s in &mut cfg.sources {
        if !s.encrypted_credential.is_empty() {
            s.encrypted_credential = "***encrypted***".into();
        }
    }
    Json(cfg)
}

async fn update_config_handler(
    State(state): State<Arc<BridgeState>>,
    Json(patch): Json<CoreConfigPatch>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    {
        let mut cfg = state.config.write().await;
        if let Some(u) = patch.jellyfin_url {
            cfg.jellyfin_url = u.trim_end_matches('/').to_string();
        }
        if let Some(k) = patch.jellyfin_api_key {
            cfg.jellyfin_api_key = k.trim().to_string();
        }
        if let Some(d) = patch.strm_output_dir {
            std::fs::create_dir_all(&d)
                .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
            cfg.strm_output_dir = d;
        }
    }
    state
        .save_config()
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn upsert_source_handler(
    State(state): State<Arc<BridgeState>>,
    Json(source): Json<SavedSource>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let saved = state
        .upsert_source(source)
        .await
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    Ok(Json(serde_json::json!({ "ok": true, "id": saved.id })))
}

#[derive(Deserialize)]
struct SourcePatchReq {
    root_node: Option<String>,
    display_name: Option<String>,
    enabled: Option<bool>,
}

#[derive(Deserialize)]
struct BrowseQuery {
    node_id: Option<String>,
}

async fn patch_source_handler(
    State(state): State<Arc<BridgeState>>,
    Path(id): Path<String>,
    Json(req): Json<SourcePatchReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let updated = state
        .patch_source(&id, req.root_node, req.display_name, req.enabled)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    match updated {
        Some(src) => Ok(Json(serde_json::json!({ "ok": true, "root_node": src.root_node, "display_name": src.display_name }))),
        None => Err((StatusCode::NOT_FOUND, "Source not found".into())),
    }
}

async fn browse_source_handler(
    State(state): State<Arc<BridgeState>>,
    Path(id): Path<String>,
    Query(q): Query<BrowseQuery>,
) -> Result<Json<Vec<RemoteEntry>>, (StatusCode, String)> {
    let cfg = state.config.read().await;
    let src = cfg
        .sources
        .iter()
        .find(|s| s.id == id)
        .cloned()
        .ok_or_else(|| (StatusCode::NOT_FOUND, "Source not found".into()))?;
    drop(cfg);

    let lookup_provider = if src.provider == "external" {
        src.external_provider_id
            .as_deref()
            .unwrap_or("external")
    } else {
        src.provider.as_str()
    };
    let provider = state
        .registry
        .get(lookup_provider, &src.id)
        .ok_or_else(|| (StatusCode::NOT_FOUND, "Provider not registered".into()))?;
    let node_id = q
        .node_id
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| match src.provider.as_str() {
            "quark" | "115" => "0".to_string(),
            "openlist" | "webdav" => "/".to_string(),
            _ => src.root_node.clone(),
        });
    let entries = provider
        .list_dir(&node_id)
        .await
        .map_err(|e| (StatusCode::BAD_GATEWAY, e.to_string()))?;
    Ok(Json(entries))
}

// ============================================================================
// Custom Libraries, Folder Bindings & Jellyfin VirtualFolders Import APIs
// ============================================================================

#[derive(Serialize)]
struct BindingView {
    id: String,
    source_id: String,
    source_name: String,
    source_provider: String,
    remote_node_id: String,
    remote_path_label: String,
    library_id: String,
    recursive: bool,
    sync_sidecars: bool,
    enabled: bool,
}

#[derive(Serialize)]
struct LibraryView {
    id: String,
    name: String,
    category: LibraryCategory,
    category_label: &'static str,
    jellyfin_collection_type: Option<&'static str>,
    output_subdir: String,
    enabled: bool,
    local_import_path: String,
    synced_file_count: usize,
    bindings: Vec<BindingView>,
    jellyfin_imported: bool,
    jellyfin_library_name: Option<String>,
}

#[derive(Deserialize)]
struct CreateLibraryReq {
    #[serde(default)]
    id: String,
    name: String,
    category: LibraryCategory,
    #[serde(default)]
    output_subdir: String,
    #[serde(default = "default_enabled_true")]
    enabled: bool,
}

fn default_enabled_true() -> bool {
    true
}

#[derive(Deserialize)]
struct PatchLibraryReq {
    name: Option<String>,
    category: Option<LibraryCategory>,
    output_subdir: Option<String>,
    enabled: Option<bool>,
}

#[derive(Deserialize)]
struct CreateBindingReq {
    #[serde(default)]
    id: String,
    source_id: String,
    remote_node_id: String,
    #[serde(default)]
    remote_path_label: String,
    library_id: String,
    #[serde(default = "default_enabled_true")]
    recursive: bool,
    #[serde(default = "default_enabled_true")]
    sync_sidecars: bool,
    #[serde(default = "default_enabled_true")]
    enabled: bool,
}

#[derive(Deserialize)]
struct PatchBindingReq {
    library_id: Option<String>,
    remote_path_label: Option<String>,
    recursive: Option<bool>,
    sync_sidecars: Option<bool>,
    enabled: Option<bool>,
}

#[derive(Deserialize)]
struct ImportJellyfinReq {
    library_id: String,
}

#[derive(Deserialize, Default)]
struct SyncTriggerReq {
    library_id: Option<String>,
}

fn clean_abs_path(p: &std::path::Path) -> String {
    let abs = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    abs.to_string_lossy().trim_start_matches(r"\\?\").to_string()
}

async fn list_libraries_handler(State(state): State<Arc<BridgeState>>) -> Json<Vec<LibraryView>> {
    let cfg = state.config.read().await.clone();
    let jf_folders = if !cfg.jellyfin_api_key.trim().is_empty() {
        sync::fetch_jellyfin_libraries(&cfg.jellyfin_url, &cfg.jellyfin_api_key)
            .await
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    let mut out = Vec::with_capacity(cfg.libraries.len());
    for lib in &cfg.libraries {
        let local_dir = cfg.library_local_path(lib);
        let local_import_path = clean_abs_path(&local_dir);
        let target_key = sync::normalize_path_key(&local_import_path);
        let synced_file_count = sync::count_library_media_files(&local_dir);

        let matched_jf = jf_folders.iter().find(|vf| {
            vf.locations
                .iter()
                .any(|loc| sync::normalize_path_key(loc) == target_key)
        });

        let bindings: Vec<BindingView> = cfg
            .bindings
            .iter()
            .filter(|b| b.library_id == lib.id)
            .map(|b| {
                let src = cfg.sources.iter().find(|s| s.id == b.source_id);
                BindingView {
                    id: b.id.clone(),
                    source_id: b.source_id.clone(),
                    source_name: src
                        .map(|s| s.display_name.clone())
                        .unwrap_or_else(|| b.source_id.clone()),
                    source_provider: src
                        .map(|s| s.provider.clone())
                        .unwrap_or_else(|| "unknown".into()),
                    remote_node_id: b.remote_node_id.clone(),
                    remote_path_label: b.remote_path_label.clone(),
                    library_id: b.library_id.clone(),
                    recursive: b.recursive,
                    sync_sidecars: b.sync_sidecars,
                    enabled: b.enabled,
                }
            })
            .collect();

        out.push(LibraryView {
            id: lib.id.clone(),
            name: lib.name.clone(),
            category: lib.category,
            category_label: lib.category.display_label(),
            jellyfin_collection_type: lib.category.jellyfin_collection_type(),
            output_subdir: lib.output_subdir.clone(),
            enabled: lib.enabled,
            local_import_path,
            synced_file_count,
            bindings,
            jellyfin_imported: matched_jf.is_some(),
            jellyfin_library_name: matched_jf.map(|v| v.name.clone()),
        });
    }
    Json(out)
}

async fn create_library_handler(
    State(state): State<Arc<BridgeState>>,
    Json(req): Json<CreateLibraryReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let saved = state
        .upsert_library(LibraryDefinition {
            id: req.id,
            name: req.name,
            category: req.category,
            output_subdir: req.output_subdir,
            enabled: req.enabled,
        })
        .await
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    let cfg = state.config.read().await;
    let local_path = clean_abs_path(&cfg.library_local_path(&saved));
    Ok(Json(serde_json::json!({
        "ok": true,
        "library": saved,
        "local_import_path": local_path,
    })))
}

async fn patch_library_handler(
    State(state): State<Arc<BridgeState>>,
    Path(id): Path<String>,
    Json(req): Json<PatchLibraryReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let updated = state
        .patch_library(&id, req.name, req.category, req.output_subdir, req.enabled)
        .await
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    match updated {
        Some(lib) => {
            let cfg = state.config.read().await;
            let local_path = clean_abs_path(&cfg.library_local_path(&lib));
            Ok(Json(serde_json::json!({
                "ok": true,
                "library": lib,
                "local_import_path": local_path,
            })))
        }
        None => Err((StatusCode::NOT_FOUND, "Library not found".into())),
    }
}

async fn delete_library_handler(
    State(state): State<Arc<BridgeState>>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let removed = state
        .remove_library(&id)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(serde_json::json!({ "ok": true, "removed": removed })))
}

async fn list_bindings_handler(State(state): State<Arc<BridgeState>>) -> Json<Vec<FolderBinding>> {
    Json(state.config.read().await.bindings.clone())
}

async fn create_binding_handler(
    State(state): State<Arc<BridgeState>>,
    Json(req): Json<CreateBindingReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let saved = state
        .upsert_binding(FolderBinding {
            id: req.id,
            source_id: req.source_id,
            remote_node_id: req.remote_node_id,
            remote_path_label: req.remote_path_label,
            library_id: req.library_id,
            recursive: req.recursive,
            sync_sidecars: req.sync_sidecars,
            enabled: req.enabled,
        })
        .await
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    Ok(Json(serde_json::json!({ "ok": true, "binding": saved })))
}

async fn patch_binding_handler(
    State(state): State<Arc<BridgeState>>,
    Path(id): Path<String>,
    Json(req): Json<PatchBindingReq>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let updated = state
        .patch_binding(
            &id,
            req.library_id,
            req.remote_path_label,
            req.recursive,
            req.sync_sidecars,
            req.enabled,
        )
        .await
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    match updated {
        Some(b) => Ok(Json(serde_json::json!({ "ok": true, "binding": b }))),
        None => Err((StatusCode::NOT_FOUND, "Binding not found".into())),
    }
}

async fn delete_binding_handler(
    State(state): State<Arc<BridgeState>>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let removed = state
        .remove_binding(&id)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(serde_json::json!({ "ok": true, "removed": removed })))
}

async fn list_jellyfin_libraries_handler(
    State(state): State<Arc<BridgeState>>,
) -> Json<serde_json::Value> {
    let cfg = state.config.read().await.clone();
    if cfg.jellyfin_api_key.trim().is_empty() {
        return Json(serde_json::json!({
            "ok": false,
            "configured": false,
            "libraries": [],
            "error": "尚未配置 Jellyfin API Key"
        }));
    }
    match sync::fetch_jellyfin_libraries(&cfg.jellyfin_url, &cfg.jellyfin_api_key).await {
        Ok(libs) => Json(serde_json::json!({
            "ok": true,
            "configured": true,
            "libraries": libs
        })),
        Err(e) => Json(serde_json::json!({
            "ok": false,
            "configured": true,
            "libraries": [],
            "error": e.to_string()
        })),
    }
}

async fn import_jellyfin_library_handler(
    State(state): State<Arc<BridgeState>>,
    Json(req): Json<ImportJellyfinReq>,
) -> Result<Json<sync::JellyfinImportResult>, (StatusCode, Json<serde_json::Value>)> {
    let cfg = state.config.read().await.clone();
    let Some(lib) = cfg.libraries.iter().find(|l| l.id == req.library_id) else {
        return Err((
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "未找到指定的自定义媒体库" })),
        ));
    };
    let local_dir = cfg.library_local_path(lib);
    sync::import_library_to_jellyfin(&cfg.jellyfin_url, &cfg.jellyfin_api_key, lib, &local_dir)
        .await
        .map(Json)
        .map_err(|e| {
            (
                StatusCode::BAD_GATEWAY,
                Json(serde_json::json!({ "error": e.to_string() })),
            )
        })
}

async fn delete_source_handler(
    State(state): State<Arc<BridgeState>>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let removed = state
        .remove_source(&id)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(serde_json::json!({ "ok": true, "removed": removed })))
}

async fn start_quark_qr_handler(
    State(state): State<Arc<BridgeState>>,
) -> Result<Json<QrStartResp>, (StatusCode, String)> {
    let acc_id = format!("quark_{}", uuid::Uuid::new_v4().simple());
    let provider = Arc::new(
        QuarkProvider::new(QuarkConfig::new(&acc_id, ""))
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?,
    );
    let sess = provider
        .start_qr_login()
        .await
        .map_err(|e| (StatusCode::BAD_GATEWAY, e.to_string()))?;
    let sid = uuid::Uuid::new_v4().simple().to_string()[..12].to_string();
    let resp = QrStartResp {
        session_id: sid.clone(),
        qr_url: sess.qr_url.clone(),
        expires_at_ms: sess.expires_at_ms,
    };
    state.quark_qr_sessions.insert(sid, (provider, sess));
    Ok(Json(resp))
}

async fn poll_quark_qr_handler(
    State(state): State<Arc<BridgeState>>,
    Path(sid): Path<String>,
) -> Result<Json<QrPollResp>, (StatusCode, String)> {
    let Some(entry) = state.quark_qr_sessions.get(&sid) else {
        return Err((StatusCode::NOT_FOUND, "QR session not found".into()));
    };
    let (provider, sess) = (Arc::clone(&entry.value().0), entry.value().1.clone());
    drop(entry);

    let res = provider
        .poll_qr_login(&sess.session_token)
        .await
        .map_err(|e| (StatusCode::BAD_GATEWAY, e.to_string()))?;

    if res.state == QrPollState::Success {
        if let Some(cred) = res.credential {
            let _ = state
                .upsert_source(SavedSource {
                    id: format!("quark_{sid}"),
                    provider: "quark".into(),
                    display_name: "夸克网盘（扫码登录）".into(),
                    root_node: "0".into(),
                    encrypted_credential: cred,
                    endpoint_url: None,
                    username: None,
                    bearer_token: None,
                    external_provider_id: None,
                    enabled: true,
                })
                .await;
        }
        state.quark_qr_sessions.remove(&sid);
    }

    Ok(Json(QrPollResp {
        state: res.state,
        message: res.message,
    }))
}

async fn start_115_qr_handler(
    State(state): State<Arc<BridgeState>>,
) -> Result<Json<QrStartResp>, (StatusCode, String)> {
    let acc_id = format!("115_{}", uuid::Uuid::new_v4().simple());
    let provider = Arc::new(
        Pan115Provider::new(Pan115Config::new(&acc_id, ""))
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?,
    );
    let sess = provider
        .start_qr_login()
        .await
        .map_err(|e| (StatusCode::BAD_GATEWAY, e.to_string()))?;
    let sid = uuid::Uuid::new_v4().simple().to_string()[..12].to_string();
    let resp = QrStartResp {
        session_id: sid.clone(),
        qr_url: sess.qr_url.clone(),
        expires_at_ms: sess.expires_at_ms,
    };
    state.pan115_qr_sessions.insert(sid, (provider, sess));
    Ok(Json(resp))
}

async fn poll_115_qr_handler(
    State(state): State<Arc<BridgeState>>,
    Path(sid): Path<String>,
) -> Result<Json<QrPollResp>, (StatusCode, String)> {
    let Some(entry) = state.pan115_qr_sessions.get(&sid) else {
        return Err((StatusCode::NOT_FOUND, "115 QR session not found".into()));
    };
    let (provider, sess) = (Arc::clone(&entry.value().0), entry.value().1.clone());
    drop(entry);

    let res = provider
        .poll_qr_login(&sess)
        .await
        .map_err(|e| (StatusCode::BAD_GATEWAY, e.to_string()))?;

    if res.state == QrPollState::Success {
        if let Some(cred) = res.credential {
            let _ = state
                .upsert_source(SavedSource {
                    id: format!("115_{sid}"),
                    provider: "115".into(),
                    display_name: "115 网盘（扫码登录）".into(),
                    root_node: "0".into(),
                    encrypted_credential: cred,
                    endpoint_url: None,
                    username: None,
                    bearer_token: None,
                    external_provider_id: None,
                    enabled: true,
                })
                .await;
        }
        state.pan115_qr_sessions.remove(&sid);
    }

    Ok(Json(QrPollResp {
        state: res.state,
        message: res.message,
    }))
}

async fn trigger_sync_handler(
    State(state): State<Arc<BridgeState>>,
    Query(q): Query<SyncTriggerReq>,
    body: Bytes,
) -> Json<SyncReport> {
    let body_lib = if !body.is_empty() {
        serde_json::from_slice::<SyncTriggerReq>(&body)
            .ok()
            .and_then(|r| r.library_id)
    } else {
        None
    };
    let target_lib = q.library_id.or(body_lib);
    Json(sync::run_sync(state, target_lib).await)
}

async fn sync_status_handler(State(state): State<Arc<BridgeState>>) -> Json<SyncReport> {
    Json(state.sync_report.read().await.clone())
}

async fn generate_demo_handler(
    State(state): State<Arc<BridgeState>>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let cfg = state.config.read().await.clone();
    let dir = sync::generate_demo_library(&cfg.public_base_url, &cfg.strm_output_dir, &state.data_dir)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(serde_json::json!({
        "ok": true,
        "demo_season_dir": dir.to_string_lossy(),
        "strm_root": cfg.strm_output_dir.to_string_lossy(),
        "message": "Demo series + STRM + Episode NFO (<tag>) generated"
    })))
}

async fn detect_players_handler() -> Json<Vec<DetectedPlayer>> {
    Json(detect_installed_players())
}

async fn save_player_settings_handler(
    State(state): State<Arc<BridgeState>>,
    Json(player): Json<PlayerSettings>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    state.config.write().await.player = player;
    state
        .save_config()
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn build_player_cmd_handler(
    Json(req): Json<BuildPlayerCmdReq>,
) -> Result<Json<BuildPlayerCmdResp>, (StatusCode, String)> {
    let built = build_launch_command(
        &req.settings,
        &LaunchRequest {
            target: req.target,
            title: req.title,
            start_sec: req.start_sec,
            subtitle_paths: req.subtitle_paths,
            is_bluray_disc_root: req.is_bluray_disc_root,
            session_id: req.session_id,
        },
    )
    .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;

    Ok(Json(BuildPlayerCmdResp {
        program: built.program,
        args: built.args,
        ipc_endpoint: built.ipc_endpoint,
    }))
}

async fn jellyfin_play_handler(
    State(state): State<Arc<BridgeState>>,
    Json(req): Json<JellyfinPlayRequest>,
) -> Result<Json<JellyfinPlayResponse>, (StatusCode, Json<serde_json::Value>)> {
    launch_and_track_jellyfin_playback(state, req)
        .await
        .map(Json)
        .map_err(|e| {
            (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": e.to_string() })),
            )
        })
}

async fn active_playbacks_handler(
    State(state): State<Arc<BridgeState>>,
) -> Json<Vec<ActivePlaybackInfo>> {
    let list = state
        .active_playbacks
        .iter()
        .map(|e| e.value().clone())
        .collect();
    Json(list)
}

pub fn build_router(state: Arc<BridgeState>) -> Router {
    Router::new()
        .route("/", get(web_ui::serve_dashboard))
        .route("/health", get(health_handler))
        .route("/api/config", get(get_config_handler).post(update_config_handler))
        .route("/api/sources", post(upsert_source_handler))
        .route(
            "/api/sources/{id}",
            patch(patch_source_handler).delete(delete_source_handler),
        )
        .route("/api/sources/{id}/browse", get(browse_source_handler))
        .route(
            "/api/libraries",
            get(list_libraries_handler).post(create_library_handler),
        )
        .route(
            "/api/libraries/{id}",
            patch(patch_library_handler).delete(delete_library_handler),
        )
        .route(
            "/api/bindings",
            get(list_bindings_handler).post(create_binding_handler),
        )
        .route(
            "/api/bindings/{id}",
            patch(patch_binding_handler).delete(delete_binding_handler),
        )
        .route("/api/jellyfin/libraries", get(list_jellyfin_libraries_handler))
        .route(
            "/api/jellyfin/import-library",
            post(import_jellyfin_library_handler),
        )
        .route("/api/auth/quark/qr/start", post(start_quark_qr_handler))
        .route("/api/auth/quark/qr/poll/{sid}", get(poll_quark_qr_handler))
        .route("/api/auth/115/qr/start", post(start_115_qr_handler))
        .route("/api/auth/115/qr/poll/{sid}", get(poll_115_qr_handler))
        .route("/api/sync", post(trigger_sync_handler))
        .route("/api/sync/status", get(sync_status_handler))
        .route("/api/demo/generate", post(generate_demo_handler))
        .route("/api/player/detect", get(detect_players_handler))
        .route("/api/player/settings", post(save_player_settings_handler))
        .route("/api/player/build-command", post(build_player_cmd_handler))
        .route("/api/player/sessions", get(active_playbacks_handler))
        .route("/api/jellyfin/play", post(jellyfin_play_handler))
        .route(
            "/stream/{provider}/{account}/{node}",
            any(stream::handle_bridge_stream),
        )
        .route("/assets/cloud-jellyfin-enhancer.js", get(enhancer::serve_js))
        .route("/assets/cloud-jellyfin-enhancer.css", get(enhancer::serve_css))
        .route(
            "/assets/cloud-jellyfin-enhancer.user.js",
            get(enhancer::serve_userscript),
        )
        .layer(CorsLayer::permissive())
        .with_state(state)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .init();

    let data_dir = std::env::var("CLOUD_BRIDGE_DATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("./cloud-bridge-data"));

    let state = BridgeState::init(data_dir).await?;
    let bind = state.config.read().await.bind_addr.clone();
    let proxy_addr = state.proxy.bound_addr().await;

    let app = build_router(state);
    let listener = TcpListener::bind(&bind).await?;
    tracing::info!(
        "CloudBridge listening on http://{bind} (internal LocalStreamProxy on {:?})",
        proxy_addr
    );
    axum::serve(listener, app).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cloud_core::player::PlayerFramework;

    #[tokio::test]
    async fn cloud_bridge_full_routes_demo_and_range_stream_work() {
        let tmp = tempfile::tempdir().unwrap();
        let state = BridgeState::init(tmp.path().to_path_buf()).await.unwrap();
        let app = build_router(Arc::clone(&state));

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        state.config.write().await.public_base_url = format!("http://{addr}");
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let client = reqwest::Client::new();

        // 1. Health & Web UI & Enhancer JS/CSS
        let h: serde_json::Value = client
            .get(format!("http://{addr}/health"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(h["service"], "cloud-bridge");
        assert_eq!(h["license"], "MIT");

        let html = client
            .get(format!("http://{addr}/"))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert!(html.contains("CloudBridge Sidecar"));

        let js = client
            .get(format!("http://{addr}/assets/cloud-jellyfin-enhancer.js"))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert!(js.contains("cb-ep-tags"));
        assert!(js.contains("pot_player"));

        // 2. Player detection & command builder
        let det: Vec<DetectedPlayer> = client
            .get(format!("http://{addr}/api/player/detect"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(det.len(), 5);

        let resp: serde_json::Value = client
            .post(format!("http://{addr}/api/player/build-command"))
            .json(&serde_json::json!({
                "settings": PlayerSettings {
                    framework: PlayerFramework::Vlc,
                    ..Default::default()
                },
                "target": "http://127.0.0.1:19800/s/test.mkv",
                "title": "Test S01E01",
                "start_sec": 90,
                "subtitle_paths": [],
                "is_bluray_disc_root": false,
                "session_id": "br01"
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(resp["program"], "vlc.exe");

        // 3. Stream local file via /stream/local/... with Range 206
        let sample_file = tmp.path().join("sample.mkv");
        let payload = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
        std::fs::write(&sample_file, payload).unwrap();

        let stream_url = format!(
            "http://{addr}/stream/local/demo/sample.mkv?path={}",
            urlencoding::encode(&sample_file.to_string_lossy())
        );
        let range_resp = client
            .get(&stream_url)
            .header(reqwest::header::RANGE, "bytes=10-19")
            .send()
            .await
            .unwrap();
        assert_eq!(range_resp.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(range_resp.bytes().await.unwrap().as_ref(), b"ABCDEFGHIJ");

        // 4. Stream local FLAC audio file with Range 206 + audio/flac Content-Type
        let flac_file = tmp.path().join("track01.flac");
        std::fs::write(&flac_file, b"fLaC0123456789AUDIOBYTES").unwrap();
        let flac_url = format!(
            "http://{addr}/stream/local/demo/track01.flac?path={}",
            urlencoding::encode(&flac_file.to_string_lossy())
        );
        let flac_resp = client
            .get(&flac_url)
            .header(reqwest::header::RANGE, "bytes=0-3")
            .send()
            .await
            .unwrap();
        assert_eq!(flac_resp.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(
            flac_resp
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .unwrap()
                .to_str()
                .unwrap(),
            "audio/flac"
        );
        assert_eq!(flac_resp.bytes().await.unwrap().as_ref(), b"fLaC");
    }

    #[tokio::test]
    async fn custom_libraries_folder_bindings_multi_category_sync_and_jellyfin_import() {
        use axum::http::HeaderMap;
        use tokio::sync::Mutex;

        // 1. Verify legacy bridge-config.json (without libraries/bindings) migrates cleanly
        let tmp = tempfile::tempdir().unwrap();
        let data_dir = tmp.path().join("data");
        std::fs::create_dir_all(&data_dir).unwrap();

        let media_root = tmp.path().join("cloud_drive");
        let movies_dir = media_root.join("我的电影");
        let tv_dir = media_root.join("我的剧集").join("TestShow");
        let music_dir = media_root.join("无损音乐").join("周杰伦").join("范特西");
        let books_dir = media_root.join("电子书");
        std::fs::create_dir_all(&movies_dir).unwrap();
        std::fs::create_dir_all(&tv_dir).unwrap();
        std::fs::create_dir_all(&music_dir).unwrap();
        std::fs::create_dir_all(&books_dir).unwrap();

        std::fs::write(movies_dir.join("Inception.2010.2160p.REMUX.mkv"), b"mkv-movie").unwrap();
        std::fs::write(movies_dir.join("Inception.2010.2160p.REMUX.ass"), b"[Script Info]\n").unwrap();
        std::fs::write(tv_dir.join("TestShow.S01E01.1080p.mkv"), b"mkv-tv").unwrap();
        std::fs::write(music_dir.join("01.爱在西元前.flac"), b"fLaC-music").unwrap();
        std::fs::write(music_dir.join("01.爱在西元前.lrc"), b"[00:01.00]Lyrics\n").unwrap();
        std::fs::write(books_dir.join("ThreeBody.epub"), b"EPUB-CONTENT").unwrap();

        // Start Mock Jellyfin 12.4 server recording VirtualFolders
        let jf_folders: Arc<Mutex<Vec<serde_json::Value>>> = Arc::new(Mutex::new(Vec::new()));
        let jf_app = Router::new()
            .route(
                "/Library/VirtualFolders",
                get({
                    let store = Arc::clone(&jf_folders);
                    move |headers: HeaderMap| {
                        let store = Arc::clone(&store);
                        async move {
                            let auth = headers
                                .get("Authorization")
                                .and_then(|v| v.to_str().ok())
                                .unwrap_or("");
                            if !auth.contains("Token=\"jf_test_key\"") {
                                return (StatusCode::UNAUTHORIZED, Json(serde_json::json!([])));
                            }
                            let list = store.lock().await.clone();
                            (StatusCode::OK, Json(serde_json::json!(list)))
                        }
                    }
                })
                .post({
                    let store = Arc::clone(&jf_folders);
                    move |headers: HeaderMap,
                          Query(q): Query<std::collections::HashMap<String, String>>,
                          Json(body): Json<serde_json::Value>| {
                        let store = Arc::clone(&store);
                        async move {
                            let auth = headers
                                .get("Authorization")
                                .and_then(|v| v.to_str().ok())
                                .unwrap_or("");
                            if !auth.contains("Token=\"jf_test_key\"") {
                                return StatusCode::UNAUTHORIZED;
                            }
                            let name = q.get("name").cloned().unwrap_or_default();
                            let ct = q.get("collectionType").cloned();
                            let path = body
                                .pointer("/LibraryOptions/PathInfos/0/Path")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string();
                            store.lock().await.push(serde_json::json!({
                                "Name": name,
                                "CollectionType": ct,
                                "Locations": [path],
                                "ItemId": "mock-id-1",
                                "RefreshStatus": "Idle"
                            }));
                            StatusCode::NO_CONTENT
                        }
                    }
                }),
            )
            .route("/Library/Refresh", post(|| async { StatusCode::NO_CONTENT }));

        let jf_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let jf_addr = jf_listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(jf_listener, jf_app).await.unwrap();
        });

        // Write a legacy v1 config file without `libraries` or `bindings`
        let legacy_cfg = serde_json::json!({
            "bind_addr": "127.0.0.1:0",
            "public_base_url": "http://127.0.0.1:19800",
            "jellyfin_url": format!("http://{jf_addr}"),
            "jellyfin_api_key": "jf_test_key",
            "strm_output_dir": tmp.path().join("cloud-library"),
            "tmdb_api_key": "",
            "tmdb_language": "zh-CN",
            "player": PlayerSettings::default(),
            "sources": [{
                "id": "local_cloud",
                "provider": "local",
                "display_name": "测试网盘",
                "root_node": media_root.to_string_lossy(),
                "encrypted_credential": "",
                "endpoint_url": null,
                "username": null,
                "bearer_token": null,
                "external_provider_id": null,
                "enabled": true
            }]
        });
        std::fs::write(
            data_dir.join("bridge-config.json"),
            serde_json::to_string_pretty(&legacy_cfg).unwrap(),
        )
        .unwrap();

        let state = BridgeState::init(data_dir).await.unwrap();
        let app = build_router(Arc::clone(&state));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        state.config.write().await.public_base_url = format!("http://{addr}");
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let client = reqwest::Client::new();

        // Check migrated libraries & remove the auto-migrated root binding so we test explicit per-folder bindings
        let libs: Vec<serde_json::Value> = client
            .get(format!("http://{addr}/api/libraries"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(libs.len() >= 3);
        let bindings: Vec<serde_json::Value> = client
            .get(format!("http://{addr}/api/bindings"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(bindings.len(), 1);
        let migrated_id = bindings[0]["id"].as_str().unwrap().to_string();
        client
            .delete(format!("http://{addr}/api/bindings/{migrated_id}"))
            .send()
            .await
            .unwrap();

        // Create a custom Books library via POST /api/libraries
        let book_lib_resp: serde_json::Value = client
            .post(format!("http://{addr}/api/libraries"))
            .json(&serde_json::json!({
                "name": "科幻电子书",
                "category": "books",
                "output_subdir": "SciFiBooks"
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let book_lib_id = book_lib_resp["library"]["id"].as_str().unwrap().to_string();

        // Bind each folder to its corresponding category library
        for (dir, label, lib_id) in [
            (&movies_dir, "根目录 / 我的电影", "lib_movies"),
            (&tv_dir, "根目录 / 我的剧集 / TestShow", "lib_tv"),
            (&music_dir, "根目录 / 无损音乐 / 周杰伦 / 范特西", "lib_music"),
            (&books_dir, "根目录 / 电子书", book_lib_id.as_str()),
        ] {
            let r = client
                .post(format!("http://{addr}/api/bindings"))
                .json(&serde_json::json!({
                    "source_id": "local_cloud",
                    "remote_node_id": dir.to_string_lossy(),
                    "remote_path_label": label,
                    "library_id": lib_id,
                    "recursive": true,
                    "sync_sidecars": true
                }))
                .send()
                .await
                .unwrap();
            assert!(r.status().is_success());
        }

        // Run full sync across all 4 custom libraries
        let rep: SyncReport = client
            .post(format!("http://{addr}/api/sync"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(rep.strm_written, 4, "Expected 1 movie + 1 tv + 1 music + 1 epub, got: {:?}", rep);
        assert_eq!(rep.nfo_written, 2, "Expected 1 movie nfo + 1 episode nfo");
        assert_eq!(rep.subtitles_synced, 2, "Expected 1 .ass + 1 .lrc sidecar");

        // Verify strict category separation on disk
        let out_root = tmp.path().join("cloud-library");
        assert!(out_root.join("Music").join("01.爱在西元前.strm").is_file());
        assert!(out_root.join("Music").join("01.爱在西元前.lrc").is_file());
        assert!(out_root.join("SciFiBooks").join("ThreeBody.epub").is_file());

        // Test 1-click import of Music library into Mock Jellyfin 12.4
        let imp: serde_json::Value = client
            .post(format!("http://{addr}/api/jellyfin/import-library"))
            .json(&serde_json::json!({ "library_id": "lib_music" }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(imp["ok"], true);
        assert_eq!(imp["status"], "created");
        assert_eq!(imp["collection_type"], "music");

        // Calling GET /api/libraries now shows lib_music as jellyfin_imported = true!
        let libs_after: Vec<serde_json::Value> = client
            .get(format!("http://{addr}/api/libraries"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let music_view = libs_after.iter().find(|l| l["id"] == "lib_music").unwrap();
        assert_eq!(music_view["jellyfin_imported"], true);
        assert_eq!(music_view["synced_file_count"], 1);

        // Re-importing same library returns already_imported cleanly
        let imp2: serde_json::Value = client
            .post(format!("http://{addr}/api/jellyfin/import-library"))
            .json(&serde_json::json!({ "library_id": "lib_music" }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(imp2["status"], "already_imported");
    }
}
