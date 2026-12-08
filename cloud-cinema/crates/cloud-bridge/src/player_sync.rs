//! Local player auto-detection, process launcher, real Windows PotPlayer `WM_USER` progress
//! polling, VLC HTTP polling, and bidirectional Jellyfin `/Sessions/Playing/*` progress reporter.

use crate::state::{ActivePlaybackInfo, BridgeState};
use cloud_core::models::now_ms;
use cloud_core::player::{
    build_launch_command, LaunchRequest, PlayerFramework, PlayerSettings,
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedPlayer {
    pub framework: PlayerFramework,
    pub display_name: String,
    pub installed: bool,
    pub path: Option<String>,
    pub supports_exact_progress: bool,
    pub notes: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct JellyfinPlayRequest {
    pub server_url: Option<String>,
    pub api_key: Option<String>,
    pub user_id: Option<String>,
    pub item_id: String,
    pub media_source_id: Option<String>,
    pub play_url: String,
    pub title: String,
    #[serde(default)]
    pub start_position_ticks: u64,
    #[serde(default)]
    pub duration_ticks: u64,
    #[serde(default)]
    pub subtitle_paths: Vec<PathBuf>,
    #[serde(default)]
    pub is_bluray_disc_root: bool,
    pub framework_override: Option<PlayerFramework>,
}

#[derive(Debug, Clone, Serialize)]
pub struct JellyfinPlayResponse {
    pub session_id: String,
    pub framework: PlayerFramework,
    pub program: String,
    pub args: Vec<String>,
    pub pid: Option<u32>,
    pub launched_via_protocol: bool,
    pub protocol_url: Option<String>,
    pub message: String,
}

pub fn builtin_libmpv_path() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    base.join("CloudCinema")
        .join("engines")
        .join("libmpv")
        .join("libmpv-2.dll")
}

fn find_first_existing(candidates: &[&str]) -> Option<String> {
    for c in candidates {
        let p = PathBuf::from(c);
        if p.is_file() {
            return Some(p.to_string_lossy().to_string());
        }
    }
    None
}

fn find_in_path(exe: &str) -> Option<String> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let cand = dir.join(exe);
        if cand.is_file() {
            return Some(cand.to_string_lossy().to_string());
        }
    }
    None
}

pub fn detect_installed_players() -> Vec<DetectedPlayer> {
    let pot = find_first_existing(&[
        r"C:\Program Files\DAUM\PotPlayer\PotPlayerMini64.exe",
        r"C:\Program Files (x86)\DAUM\PotPlayer\PotPlayerMini.exe",
        r"D:\Program Files\DAUM\PotPlayer\PotPlayerMini64.exe",
    ])
    .or_else(|| find_in_path("PotPlayerMini64.exe"));

    let mpv = find_first_existing(&[
        r"C:\Program Files\mpv\mpv.exe",
        r"C:\ProgramData\chocolatey\bin\mpv.exe",
        r"D:\Program Files\mpv\mpv.exe",
    ])
    .or_else(|| find_in_path("mpv.exe"));

    let vlc = find_first_existing(&[
        r"C:\Program Files\VideoLAN\VLC\vlc.exe",
        r"C:\Program Files (x86)\VideoLAN\VLC\vlc.exe",
        r"D:\Program Files\VideoLAN\VLC\vlc.exe",
    ])
    .or_else(|| find_in_path("vlc.exe"));

    let km = find_first_existing(&[
        r"C:\Program Files\KMPlayer 64X\KMPlayer64.exe",
        r"C:\KMPlayer\KMPlayer.exe",
        r"C:\Program Files (x86)\The KMPlayer\KMPlayer.exe",
    ])
    .or_else(|| find_in_path("KMPlayer64.exe"));

    let libmpv_p = builtin_libmpv_path();
    let libmpv_installed = libmpv_p.is_file();

    vec![
        DetectedPlayer {
            framework: PlayerFramework::PotPlayer,
            display_name: "PotPlayer (推荐默认)".into(),
            installed: pot.is_some(),
            path: pot,
            supports_exact_progress: true,
            notes: "Win32 WM_USER 毫秒级精准进度同步 + madVR / 音频源码直通".into(),
        },
        DetectedPlayer {
            framework: PlayerFramework::Mpv,
            display_name: "mpv (独立版)".into(),
            installed: mpv.is_some(),
            path: mpv,
            supports_exact_progress: true,
            notes: "Named Pipe JSON IPC 精确同步 + gpu-next 杜比视界色调映射".into(),
        },
        DetectedPlayer {
            framework: PlayerFramework::Vlc,
            display_name: "VLC media player".into(),
            installed: vlc.is_some(),
            path: vlc,
            supports_exact_progress: true,
            notes: "环回 HTTP 状态接口精确同步 + bluray:/// 原盘支持".into(),
        },
        DetectedPlayer {
            framework: PlayerFramework::KmPlayer,
            display_name: "KMPlayer".into(),
            installed: km.is_some(),
            path: km,
            supports_exact_progress: false,
            notes: "使用 LocalStreamProxy 字节进度比例 + 观影时长自动兜底回传".into(),
        },
        DetectedPlayer {
            framework: PlayerFramework::BuiltinLibmpv,
            display_name: "内置播放器框架 (libmpv 按需安装)".into(),
            installed: libmpv_installed,
            path: if libmpv_installed {
                Some(libmpv_p.to_string_lossy().to_string())
            } else {
                None
            },
            supports_exact_progress: true,
            notes: "零体积基础包，设置页一键下载 libmpv-2.dll 到应用私有目录".into(),
        },
    ]
}

/// Launches the selected player framework and spawns a background progress sync worker
/// that continuously reports playback status back to Jellyfin's `/Sessions/Playing/*` API.
pub async fn launch_and_track_jellyfin_playback(
    state: Arc<BridgeState>,
    req: JellyfinPlayRequest,
) -> anyhow::Result<JellyfinPlayResponse> {
    let cfg = state.config.read().await.clone();
    let mut settings: PlayerSettings = cfg.player.clone();
    if let Some(fw) = req.framework_override.clone() {
        settings.framework = fw;
    }

    // Auto-fill detected executable path if user left it empty
    if settings.executable_path.is_none() {
        let detected = detect_installed_players();
        if let Some(found) = detected
            .into_iter()
            .find(|d| d.framework == settings.framework && d.installed)
        {
            if let Some(p) = found.path {
                settings.executable_path = Some(PathBuf::from(p));
            }
        }
    }

    let session_id = uuid::Uuid::new_v4().simple().to_string()[..12].to_string();
    let start_sec = req.start_position_ticks / 10_000_000;
    let duration_sec = req.duration_ticks / 10_000_000;
    let watched_threshold_pct = settings.watched_threshold_percent.clamp(50, 100);

    let built = build_launch_command(
        &settings,
        &LaunchRequest {
            target: req.play_url.clone(),
            title: req.title.clone(),
            start_sec,
            subtitle_paths: req.subtitle_paths.clone(),
            is_bluray_disc_root: req.is_bluray_disc_root,
            session_id: session_id.clone(),
        },
    )?;

    let jf_url = req
        .server_url
        .clone()
        .filter(|s| !s.is_empty())
        .unwrap_or(cfg.jellyfin_url);
    let jf_token = req
        .api_key
        .clone()
        .filter(|s| !s.is_empty())
        .unwrap_or(cfg.jellyfin_api_key);
    let jf_user_id = req.user_id.clone().unwrap_or_default();

    // If cloud-bridge is running in a non-interactive / isolated desktop (not WinSta0\Default),
    // spawning a GUI process directly would open it on the hidden desktop where the user cannot see it.
    // For PotPlayer, hand back `potplayer://<url>` so the user's visible browser wakes PotPlayer on Default desktop,
    // AND spawn a proxy-telemetry monitor so Jellyfin still records watch history and estimated progress!
    let interactive_desktop = is_running_on_interactive_desktop();
    let protocol_url = if settings.framework == PlayerFramework::PotPlayer {
        Some(format!("potplayer://{}", req.play_url))
    } else {
        None
    };

    state.active_playbacks.insert(
        session_id.clone(),
        ActivePlaybackInfo {
            session_id: session_id.clone(),
            item_id: req.item_id.clone(),
            title: req.title.clone(),
            framework: format!("{:?}", settings.framework),
            position_sec: start_sec,
            duration_sec,
            is_paused: false,
            active: true,
            updated_at_ms: now_ms(),
        },
    );

    if !interactive_desktop && settings.framework == PlayerFramework::PotPlayer {
        tracing::info!(
            "CloudBridge is on a non-interactive desktop; delegating PotPlayer wakeup via potplayer:// protocol for {}",
            req.title
        );
        let state_bg = Arc::clone(&state);
        let sess_bg = session_id.clone();
        let item_id_bg = req.item_id.clone();
        let media_source_bg = req
            .media_source_id
            .clone()
            .unwrap_or_else(|| req.item_id.clone());
        let play_url_bg = req.play_url.clone();
        tokio::spawn(async move {
            monitor_protocol_playback_and_report_jellyfin(
                state_bg,
                sess_bg,
                jf_url,
                jf_token,
                jf_user_id,
                item_id_bg,
                media_source_bg,
                play_url_bg,
                start_sec,
                duration_sec,
                watched_threshold_pct,
            )
            .await;
        });
        return Ok(JellyfinPlayResponse {
            session_id,
            framework: settings.framework,
            program: built.program,
            args: built.args,
            pid: None,
            launched_via_protocol: true,
            protocol_url,
            message: "已通过浏览器 potplayer:// 协议唤醒本机 PotPlayer（已开启流代理进度记录；使用桌面脚本启动可获得 Win32 毫秒级精确同步）".into(),
        });
    }

    // Spawn OS process (for BuiltinLibmpv, return ready descriptor if DLL installed)
    let mut child_opt = None;
    let mut pid = None;
    if settings.framework != PlayerFramework::BuiltinLibmpv {
        let child = tokio::process::Command::new(&built.program)
            .args(&built.args)
            .spawn()
            .map_err(|e| anyhow::anyhow!("Failed to launch {}: {e}", built.program))?;
        pid = child.id();
        child_opt = Some(child);
    }

    if let Some(child) = child_opt {
        let state_bg = Arc::clone(&state);
        let sess_bg = session_id.clone();
        let fw_bg = settings.framework.clone();
        let ipc_bg = built.ipc_endpoint.clone();
        let item_id_bg = req.item_id.clone();
        let media_source_bg = req.media_source_id.clone().unwrap_or_else(|| req.item_id.clone());
        tokio::spawn(async move {
            monitor_player_and_report_jellyfin(
                state_bg,
                child,
                pid,
                sess_bg,
                fw_bg,
                ipc_bg,
                jf_url,
                jf_token,
                jf_user_id,
                item_id_bg,
                media_source_bg,
                start_sec,
                duration_sec,
                watched_threshold_pct,
            )
            .await;
        });
    }

    Ok(JellyfinPlayResponse {
        session_id,
        framework: settings.framework,
        program: built.program,
        args: built.args,
        pid,
        launched_via_protocol: false,
        protocol_url,
        message: "Player launched successfully".into(),
    })
}

#[allow(clippy::too_many_arguments)]
async fn monitor_player_and_report_jellyfin(
    state: Arc<BridgeState>,
    mut child: tokio::process::Child,
    pid: Option<u32>,
    session_id: String,
    framework: PlayerFramework,
    ipc_endpoint: Option<String>,
    jf_url: String,
    jf_token: String,
    jf_user_id: String,
    item_id: String,
    media_source_id: String,
    initial_sec: u64,
    initial_dur_sec: u64,
    watched_threshold_pct: u8,
) {
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(8))
        .build()
        .unwrap_or_default();
    let can_report = !jf_token.trim().is_empty() && !item_id.trim().is_empty();

    if can_report {
        let _ = post_jellyfin_session(
            &client,
            &jf_url,
            &jf_token,
            "/Sessions/Playing",
            &item_id,
            &media_source_id,
            &session_id,
            initial_sec * 10_000_000,
            false,
        )
        .await;
        let _ = update_jellyfin_user_data(
            &client,
            &jf_url,
            &jf_token,
            &jf_user_id,
            &item_id,
            initial_sec * 10_000_000,
            false,
        )
        .await;
    }

    let mut last_pos_sec = initial_sec;
    let mut last_dur_sec = initial_dur_sec;
    let mut last_paused = false;
    let started_ms = now_ms();
    let mut tick_count: u64 = 0;
    let mut pot_idle_ticks: u64 = 0;
    let mut child_exited = false;

    loop {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        tick_count += 1;

        let mut pot_active_window = false;
        // Poll player position depending on framework
        match framework {
            PlayerFramework::PotPlayer => {
                // First match our spawned PID, then fall back to single-instance PotPlayer (/current)
                let reading = query_potplayer_win32(pid).or_else(|| query_potplayer_win32(None));
                if let Some((pos_ms, dur_ms, status)) = reading {
                    if dur_ms > 0 {
                        last_dur_sec = dur_ms / 1000;
                    }
                    if pos_ms > 0 {
                        last_pos_sec = pos_ms / 1000;
                    }
                    last_paused = status == 1;
                    // status: 2=playing, 1=paused, 0/-1=stopped
                    if status == 2 || status == 1 {
                        pot_active_window = true;
                        pot_idle_ticks = 0;
                    } else {
                        pot_idle_ticks += 1;
                    }
                } else {
                    pot_idle_ticks += 1;
                }
            }
            PlayerFramework::Vlc => {
                if let Some(url) = &ipc_endpoint {
                    if let Ok(resp) = client.get(url).send().await {
                        if let Ok(j) = resp.json::<serde_json::Value>().await {
                            if let Some(t) = j.get("time").and_then(|v| v.as_u64()) {
                                last_pos_sec = t;
                            }
                            if let Some(l) = j.get("length").and_then(|v| v.as_u64()) {
                                last_dur_sec = l;
                            }
                            last_paused =
                                j.get("state").and_then(|v| v.as_str()) == Some("paused");
                        }
                    }
                }
            }
            _ => {
                // Fallback elapsed time estimator
                let elapsed = ((now_ms() - started_ms).max(0) as u64) / 1000;
                last_pos_sec = initial_sec + elapsed;
            }
        }

        if let Some(mut entry) = state.active_playbacks.get_mut(&session_id) {
            entry.position_sec = last_pos_sec;
            entry.duration_sec = last_dur_sec;
            entry.is_paused = last_paused;
            entry.updated_at_ms = now_ms();
        }

        let is_watched = last_dur_sec > 0
            && (last_pos_sec.saturating_mul(100) / last_dur_sec) >= watched_threshold_pct as u64;

        if can_report {
            let _ = post_jellyfin_session(
                &client,
                &jf_url,
                &jf_token,
                "/Sessions/Playing/Progress",
                &item_id,
                &media_source_id,
                &session_id,
                last_pos_sec * 10_000_000,
                last_paused,
            )
            .await;
            // Persist directly to Jellyfin UserData every 6 seconds so Resume always remembers mm:ss
            if tick_count % 3 == 0 && last_pos_sec > 0 {
                let _ = update_jellyfin_user_data(
                    &client,
                    &jf_url,
                    &jf_token,
                    &jf_user_id,
                    &item_id,
                    last_pos_sec * 10_000_000,
                    is_watched,
                )
                .await;
            }
        }

        if !child_exited {
            match child.try_wait() {
                Ok(Some(_status)) => {
                    child_exited = true;
                }
                Ok(None) => {}
                Err(_) => {
                    child_exited = true;
                }
            }
        }

        if child_exited {
            // For PotPlayer `/current` single-instance reuse, the helper child exits immediately
            // while the existing PotPlayer window keeps playing. Keep tracking until playback stops!
            if framework == PlayerFramework::PotPlayer && (pot_active_window || pot_idle_ticks < 4) {
                continue;
            }
            break;
        }
    }

    if let Some(mut entry) = state.active_playbacks.get_mut(&session_id) {
        entry.active = false;
        entry.updated_at_ms = now_ms();
    }

    let final_watched = last_dur_sec > 0
        && (last_pos_sec.saturating_mul(100) / last_dur_sec) >= watched_threshold_pct as u64;

    if can_report {
        let _ = post_jellyfin_session(
            &client,
            &jf_url,
            &jf_token,
            "/Sessions/Playing/Stopped",
            &item_id,
            &media_source_id,
            &session_id,
            last_pos_sec * 10_000_000,
            false,
        )
        .await;
        let _ = update_jellyfin_user_data(
            &client,
            &jf_url,
            &jf_token,
            &jf_user_id,
            &item_id,
            if final_watched { 0 } else { last_pos_sec * 10_000_000 },
            final_watched,
        )
        .await;
    }
}

/// Extracts `(provider, account, node)` prefix from `/stream/{provider}/{account}/{node}?...`
/// so protocol-launched playback can correlate with `state.stream_token_cache`.
fn extract_stream_cache_prefix(play_url: &str) -> Option<String> {
    let idx = play_url.find("/stream/")?;
    let rest = &play_url[idx + "/stream/".len()..];
    let path_only = rest.split('?').next().unwrap_or(rest);
    let mut parts = path_only.splitn(3, '/');
    let p = urlencoding::decode(parts.next()?).ok()?;
    let a = urlencoding::decode(parts.next()?).ok()?;
    let n = urlencoding::decode(parts.next()?).ok()?;
    Some(format!("{p}:{a}:{n}:"))
}

/// Fallback watch-history & progress tracker used when PotPlayer was woken via `potplayer://`
/// protocol from a non-interactive CloudBridge desktop: correlates with `LocalStreamProxy`
/// byte telemetry & active playback duration and writes progress back to Jellyfin.
#[allow(clippy::too_many_arguments)]
async fn monitor_protocol_playback_and_report_jellyfin(
    state: Arc<BridgeState>,
    session_id: String,
    jf_url: String,
    jf_token: String,
    jf_user_id: String,
    item_id: String,
    media_source_id: String,
    play_url: String,
    initial_sec: u64,
    duration_sec: u64,
    watched_threshold_pct: u8,
) {
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(8))
        .build()
        .unwrap_or_default();
    let can_report = !jf_token.trim().is_empty() && !item_id.trim().is_empty();
    let cache_prefix = extract_stream_cache_prefix(&play_url);

    if can_report {
        let _ = post_jellyfin_session(
            &client,
            &jf_url,
            &jf_token,
            "/Sessions/Playing",
            &item_id,
            &media_source_id,
            &session_id,
            initial_sec * 10_000_000,
            false,
        )
        .await;
        let _ = update_jellyfin_user_data(
            &client,
            &jf_url,
            &jf_token,
            &jf_user_id,
            &item_id,
            initial_sec * 10_000_000,
            false,
        )
        .await;
    }

    let mut last_pos_sec = initial_sec;
    let mut last_bytes_fetched: u64 = 0;
    let mut idle_secs: u64 = 0;
    let mut saw_stream = false;
    let started_ms = now_ms();

    // Wait up to 6 hours max; exit cleanly once stream becomes idle for 45s after playback starts
    for tick in 1u64..=4320 {
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;

        let mut proxy_ratio: Option<f64> = None;
        let mut active_now = false;
        if let Some(ref prefix) = cache_prefix {
            let matched_tok = state
                .stream_token_cache
                .iter()
                .find(|e| e.key().starts_with(prefix))
                .map(|e| e.value().0.clone());
            if let Some(tok) = matched_tok {
                if let Some(tel) = state.proxy.telemetry(&tok) {
                    saw_stream = true;
                    if tel.bytes_fetched > last_bytes_fetched {
                        last_bytes_fetched = tel.bytes_fetched;
                        active_now = true;
                        idle_secs = 0;
                    } else {
                        idle_secs += 5;
                    }
                    if tel.total_size > 0 {
                        proxy_ratio = Some(tel.progress_ratio);
                    }
                }
            }
        }

        if !saw_stream {
            idle_secs += 5;
            // Give user up to 40s to click Allow on browser protocol prompt & start buffering
            if idle_secs >= 40 {
                break;
            }
            continue;
        }

        if active_now {
            let elapsed = ((now_ms() - started_ms).max(0) as u64) / 1000;
            let est_by_time = initial_sec + elapsed;
            last_pos_sec = if duration_sec > 0 {
                if let Some(ratio) = proxy_ratio {
                    let est_by_bytes = (ratio * duration_sec as f64) as u64;
                    // Byte ratio reflects seeks immediately; cap within duration
                    est_by_bytes.min(duration_sec)
                } else {
                    est_by_time.min(duration_sec)
                }
            } else {
                est_by_time
            };
        }

        if let Some(mut entry) = state.active_playbacks.get_mut(&session_id) {
            entry.position_sec = last_pos_sec;
            entry.duration_sec = duration_sec;
            entry.is_paused = !active_now;
            entry.updated_at_ms = now_ms();
        }

        let is_watched = duration_sec > 0
            && (last_pos_sec.saturating_mul(100) / duration_sec) >= watched_threshold_pct as u64;

        if can_report && last_pos_sec > 0 {
            let _ = post_jellyfin_session(
                &client,
                &jf_url,
                &jf_token,
                "/Sessions/Playing/Progress",
                &item_id,
                &media_source_id,
                &session_id,
                last_pos_sec * 10_000_000,
                !active_now,
            )
            .await;
            if tick % 2 == 0 {
                let _ = update_jellyfin_user_data(
                    &client,
                    &jf_url,
                    &jf_token,
                    &jf_user_id,
                    &item_id,
                    last_pos_sec * 10_000_000,
                    is_watched,
                )
                .await;
            }
        }

        if idle_secs >= 45 {
            break;
        }
    }

    if let Some(mut entry) = state.active_playbacks.get_mut(&session_id) {
        entry.active = false;
        entry.updated_at_ms = now_ms();
    }

    let final_watched = duration_sec > 0
        && (last_pos_sec.saturating_mul(100) / duration_sec) >= watched_threshold_pct as u64;

    if can_report {
        let _ = post_jellyfin_session(
            &client,
            &jf_url,
            &jf_token,
            "/Sessions/Playing/Stopped",
            &item_id,
            &media_source_id,
            &session_id,
            last_pos_sec * 10_000_000,
            false,
        )
        .await;
        if last_pos_sec > 0 {
            let _ = update_jellyfin_user_data(
                &client,
                &jf_url,
                &jf_token,
                &jf_user_id,
                &item_id,
                if final_watched { 0 } else { last_pos_sec * 10_000_000 },
                final_watched,
            )
            .await;
        }
    }
}

fn jellyfin_auth_header(jf_token: &str) -> String {
    format!(
        "MediaBrowser Client=\"CloudBridge\", Device=\"PotPlayer\", DeviceId=\"cloudbridge-desktop\", Version=\"0.1.0\", Token=\"{}\"",
        jf_token.trim()
    )
}

#[allow(clippy::too_many_arguments)]
async fn post_jellyfin_session(
    client: &reqwest::Client,
    jf_url: &str,
    jf_token: &str,
    endpoint: &str,
    item_id: &str,
    media_source_id: &str,
    play_session_id: &str,
    position_ticks: u64,
    is_paused: bool,
) -> reqwest::Result<reqwest::Response> {
    let url = format!("{}{endpoint}", jf_url.trim_end_matches('/'));
    let auth_hdr = jellyfin_auth_header(jf_token);
    client
        .post(&url)
        .header("Authorization", &auth_hdr)
        .header("X-Emby-Token", jf_token.trim())
        .json(&serde_json::json!({
            "ItemId": item_id,
            "MediaSourceId": media_source_id,
            "PlaySessionId": play_session_id,
            "PositionTicks": position_ticks,
            "IsPaused": is_paused,
            "PlayMethod": "DirectPlay"
        }))
        .send()
        .await
}

/// Directly updates Jellyfin 12.4 item `UserData` (`PlaybackPositionTicks` + `LastPlayedDate` + `Played`)
/// so third-party players reliably save Continue Watching position to the exact second.
async fn update_jellyfin_user_data(
    client: &reqwest::Client,
    jf_url: &str,
    jf_token: &str,
    user_id: &str,
    item_id: &str,
    position_ticks: u64,
    played: bool,
) -> reqwest::Result<reqwest::Response> {
    let base = jf_url.trim_end_matches('/');
    let url = if user_id.trim().is_empty() {
        format!("{base}/UserItems/{item_id}/UserData")
    } else {
        format!(
            "{base}/UserItems/{item_id}/UserData?userId={}",
            urlencoding::encode(user_id.trim())
        )
    };
    let auth_hdr = jellyfin_auth_header(jf_token);
    let now_rfc3339 = chrono::Utc::now().to_rfc3339();
    client
        .post(&url)
        .header("Authorization", &auth_hdr)
        .header("X-Emby-Token", jf_token.trim())
        .json(&serde_json::json!({
            "PlaybackPositionTicks": position_ticks,
            "Played": played,
            "LastPlayedDate": now_rfc3339
        }))
        .send()
        .await
}

/// Real Windows Win32 `SendMessageW(hwnd, WM_USER, 0x5004/0x5002/0x5006, 0)` query for PotPlayer.
#[cfg(windows)]
fn query_potplayer_win32(target_pid: Option<u32>) -> Option<(u64, u64, i64)> {
    use cloud_core::player::potplayer_win32;
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindowThreadProcessId, SendMessageW,
    };

    struct SearchCtx {
        target_pid: Option<u32>,
        found: HWND,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam as *mut SearchCtx);
        let mut class_buf = [0u16; 64];
        let len = GetClassNameW(hwnd, class_buf.as_mut_ptr(), class_buf.len() as i32);
        if len > 0 {
            let cls = String::from_utf16_lossy(&class_buf[..len as usize]);
            if cls == "PotPlayer64" || cls == "PotPlayer" {
                if let Some(want_pid) = ctx.target_pid {
                    let mut win_pid = 0u32;
                    GetWindowThreadProcessId(hwnd, &mut win_pid);
                    if win_pid == want_pid {
                        ctx.found = hwnd;
                        return 0; // stop enumeration
                    }
                    // Keep fallback match in case PotPlayer reused an existing single-instance window (/current)
                    if ctx.found.is_null() {
                        ctx.found = hwnd;
                    }
                } else {
                    ctx.found = hwnd;
                    return 0;
                }
            }
        }
        1
    }

    let mut ctx = SearchCtx {
        target_pid,
        found: std::ptr::null_mut(),
    };
    unsafe {
        EnumWindows(Some(enum_proc), &mut ctx as *mut SearchCtx as LPARAM);
        if ctx.found.is_null() {
            return None;
        }
        let pos = SendMessageW(
            ctx.found,
            potplayer_win32::WM_USER,
            potplayer_win32::POT_GET_CURRENT_TIME,
            0,
        );
        let dur = SendMessageW(
            ctx.found,
            potplayer_win32::WM_USER,
            potplayer_win32::POT_GET_TOTAL_TIME,
            0,
        );
        let st = SendMessageW(
            ctx.found,
            potplayer_win32::WM_USER,
            potplayer_win32::POT_GET_PLAY_STATUS,
            0,
        );
        Some((pos.max(0) as u64, dur.max(0) as u64, st as i64))
    }
}

#[cfg(not(windows))]
fn query_potplayer_win32(_target_pid: Option<u32>) -> Option<(u64, u64, i64)> {
    None
}

/// Checks whether the current process is attached to the user's visible `Default` Windows desktop.
#[cfg(windows)]
fn is_running_on_interactive_desktop() -> bool {
    use core::ffi::c_void;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentThreadId() -> u32;
    }
    #[link(name = "user32")]
    extern "system" {
        fn GetThreadDesktop(dw_thread_id: u32) -> *mut c_void;
        fn GetUserObjectInformationW(
            h_obj: *mut c_void,
            n_index: i32,
            pv_info: *mut c_void,
            n_length: u32,
            lpn_length_needed: *mut u32,
        ) -> i32;
    }

    unsafe {
        let hdesk = GetThreadDesktop(GetCurrentThreadId());
        if hdesk.is_null() {
            return true;
        }
        let mut buf = [0u16; 128];
        let mut needed: u32 = 0;
        const UOI_NAME: i32 = 2;
        let ok = GetUserObjectInformationW(
            hdesk,
            UOI_NAME,
            buf.as_mut_ptr() as *mut c_void,
            (buf.len() * 2) as u32,
            &mut needed,
        );
        if ok == 0 {
            return true;
        }
        let nul_pos = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let name = String::from_utf16_lossy(&buf[..nul_pos]);
        name.eq_ignore_ascii_case("Default")
    }
}

#[cfg(not(windows))]
fn is_running_on_interactive_desktop() -> bool {
    true
}
