//! Unified selectable player framework dispatcher & subtitle normalizer (MIT).
//!
//! Regardless of whether the target is regular video or Blu-ray (Remux / BDMV / ISO),
//! the user selects any player framework in Settings:
//! - PotPlayer (default; Win32 `WM_USER` exact progress sync)
//! - mpv (Windows Named Pipe JSON IPC exact progress sync)
//! - VLC (loopback HTTP `/requests/status.json` exact progress sync)
//! - KMPlayer (LocalStreamProxy byte-offset + elapsed-time fallback sync)
//! - BuiltinLibmpv (on-demand installable `libmpv-2.dll`, zero-latency FFI sync)
//! - Custom executable + template arguments

use crate::error::{CloudError, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Daum PotPlayer Win32 `SendMessageW(hwnd, WM_USER, wParam, 0)` message constants.
pub mod potplayer_win32 {
    pub const WM_USER: u32 = 0x0400;
    pub const POT_GET_TOTAL_TIME: usize = 0x5002; // milliseconds
    pub const POT_GET_CURRENT_TIME: usize = 0x5004; // milliseconds
    pub const POT_GET_PLAY_STATUS: usize = 0x5006; // 2=playing, 1=paused, 0/-1=stopped
    pub const WINDOW_CLASSES: [&str; 2] = ["PotPlayer64", "PotPlayer"];
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PlayerFramework {
    PotPlayer,
    Mpv,
    Vlc,
    KmPlayer,
    BuiltinLibmpv,
    Custom,
}

impl Default for PlayerFramework {
    fn default() -> Self {
        Self::PotPlayer
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlayerSettings {
    pub framework: PlayerFramework,
    pub executable_path: Option<PathBuf>,
    pub custom_args_template: Option<Vec<String>>,
    pub watched_threshold_percent: u8, // default 90
    pub bluray_prefer_virtual_mount: bool,
}

impl Default for PlayerSettings {
    fn default() -> Self {
        Self {
            framework: PlayerFramework::PotPlayer,
            executable_path: None,
            custom_args_template: None,
            watched_threshold_percent: 90,
            bluray_prefer_virtual_mount: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct LaunchRequest {
    pub target: String, // LocalStreamProxy HTTP URL or virtual/local Blu-ray path
    pub title: String,
    pub start_sec: u64,
    pub subtitle_paths: Vec<PathBuf>,
    pub is_bluray_disc_root: bool, // true when target is BDMV folder or .iso on local/virtual fs
    pub session_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuiltCommand {
    pub framework: PlayerFramework,
    pub program: String,
    pub args: Vec<String>,
    pub ipc_endpoint: Option<String>, // Named pipe for mpv, loopback HTTP URL for VLC, etc.
}

pub fn format_hms(seconds: u64) -> String {
    let h = seconds / 3600;
    let m = (seconds % 3600) / 60;
    let s = seconds % 60;
    format!("{h:02}:{m:02}:{s:02}")
}

/// Builds the exact command-line invocation for the user's selected player framework.
pub fn build_launch_command(
    settings: &PlayerSettings,
    req: &LaunchRequest,
) -> Result<BuiltCommand> {
    if req.target.trim().is_empty() {
        return Err(CloudError::Player("Empty playback target".into()));
    }

    let default_prog = |fallback: &str| -> String {
        settings
            .executable_path
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| fallback.to_string())
    };

    match settings.framework {
        PlayerFramework::PotPlayer => {
            let mut args = vec![req.target.clone()];
            if !req.title.is_empty() {
                args.push(format!("/title={}", req.title));
            }
            if req.start_sec > 0 {
                args.push(format!("/seek={}", format_hms(req.start_sec)));
            }
            if let Some(sub) = req.subtitle_paths.first() {
                args.push(format!("/sub={}", sub.to_string_lossy()));
            }
            args.push("/current".into());
            Ok(BuiltCommand {
                framework: PlayerFramework::PotPlayer,
                program: default_prog("PotPlayerMini64.exe"),
                args,
                ipc_endpoint: Some("win32:wm_user:PotPlayer64".into()),
            })
        }
        PlayerFramework::Mpv => {
            let pipe = format!(r"\\.\pipe\cloudcinema-mpv-{}", req.session_id);
            let target = if req.is_bluray_disc_root {
                format!("bd:///{}", req.target)
            } else {
                req.target.clone()
            };
            let mut args = vec![target];
            if !req.title.is_empty() {
                args.push(format!("--force-media-title={}", req.title));
            }
            if req.start_sec > 0 {
                args.push(format!("--start={}", req.start_sec));
            }
            for sub in &req.subtitle_paths {
                args.push(format!("--sub-file={}", sub.to_string_lossy()));
            }
            args.push(format!("--input-ipc-server={pipe}"));
            Ok(BuiltCommand {
                framework: PlayerFramework::Mpv,
                program: default_prog("mpv.exe"),
                args,
                ipc_endpoint: Some(pipe),
            })
        }
        PlayerFramework::Vlc => {
            let http_port = 19880u16 + (req.session_id.bytes().fold(0u16, |a, b| a.wrapping_add(b as u16)) % 100);
            let http_pass = &req.session_id[..req.session_id.len().min(12)];
            let target = if req.is_bluray_disc_root {
                format!("bluray:///{}", req.target.replace('\\', "/"))
            } else {
                req.target.clone()
            };
            let mut args = vec![target];
            if !req.title.is_empty() {
                args.push(format!("--meta-title={}", req.title));
            }
            if req.start_sec > 0 {
                args.push(format!("--start-time={}", req.start_sec));
            }
            if let Some(sub) = req.subtitle_paths.first() {
                args.push(format!("--sub-file={}", sub.to_string_lossy()));
            }
            args.push("--extraintf=http".into());
            args.push("--http-host=127.0.0.1".into());
            args.push(format!("--http-port={http_port}"));
            args.push(format!("--http-password={http_pass}"));
            Ok(BuiltCommand {
                framework: PlayerFramework::Vlc,
                program: default_prog("vlc.exe"),
                args,
                ipc_endpoint: Some(format!("http://:{http_pass}@127.0.0.1:{http_port}/requests/status.json")),
            })
        }
        PlayerFramework::KmPlayer => {
            let mut args = vec![req.target.clone()];
            if let Some(sub) = req.subtitle_paths.first() {
                // Legacy KMPlayer supports `/sub`; KMPlayer 64X ignores unknown flags safely
                args.push("/sub".into());
                args.push(sub.to_string_lossy().to_string());
            }
            Ok(BuiltCommand {
                framework: PlayerFramework::KmPlayer,
                program: default_prog("KMPlayer64.exe"),
                args,
                ipc_endpoint: Some("telemetry:proxy_byte_ratio".into()),
            })
        }
        PlayerFramework::BuiltinLibmpv => {
            // Built-in player runs in-process via dynamically loaded `libmpv-2.dll`
            Ok(BuiltCommand {
                framework: PlayerFramework::BuiltinLibmpv,
                program: default_prog("libmpv-2.dll"),
                args: vec![req.target.clone()],
                ipc_endpoint: Some("ffi:libmpv".into()),
            })
        }
        PlayerFramework::Custom => {
            let prog = settings
                .executable_path
                .as_ref()
                .map(|p| p.to_string_lossy().to_string())
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| CloudError::Player("Custom player requires executable_path".into()))?;
            let sub_first = req
                .subtitle_paths
                .first()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default();
            let tmpl = settings
                .custom_args_template
                .clone()
                .unwrap_or_else(|| vec!["{url}".into()]);
            let args = tmpl
                .into_iter()
                .map(|t| {
                    t.replace("{url}", &req.target)
                        .replace("{title}", &req.title)
                        .replace("{seek_hms}", &format_hms(req.start_sec))
                        .replace("{seek_sec}", &req.start_sec.to_string())
                        .replace("{sub}", &sub_first)
                })
                .collect();
            Ok(BuiltCommand {
                framework: PlayerFramework::Custom,
                program: prog,
                args,
                ipc_endpoint: Some("telemetry:proxy_byte_ratio".into()),
            })
        }
    }
}

/// Converts cloud/local subtitle bytes (UTF-8, UTF-16LE/BE with BOM, or GB18030/GBK) into clean UTF-8.
pub fn normalize_subtitle_to_utf8(raw: &[u8]) -> String {
    if raw.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(&raw[3..]).into_owned();
    }
    if raw.starts_with(&[0xFF, 0xFE]) {
        let (cow, _, _) = encoding_rs::UTF_16LE.decode(&raw[2..]);
        return cow.into_owned();
    }
    if raw.starts_with(&[0xFE, 0xFF]) {
        let (cow, _, _) = encoding_rs::UTF_16BE.decode(&raw[2..]);
        return cow.into_owned();
    }
    if let Ok(utf8) = std::str::from_utf8(raw) {
        return utf8.to_string();
    }
    // Fallback to GB18030 (superset of GBK/GB2312) for Chinese cloud subtitles
    let (cow, _, _) = encoding_rs::GB18030.decode(raw);
    cow.into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_req(is_bd: bool) -> LaunchRequest {
        LaunchRequest {
            target: if is_bd {
                r"M:\CloudDiscs\Avatar\BDMV".into()
            } else {
                "http://127.0.0.1:19800/s/abc123.mkv".into()
            },
            title: "Breaking Bad S05E14".into(),
            start_sec: 3725, // 01:02:05
            subtitle_paths: vec![PathBuf::from(r"C:\cache\sub.zh.ass")],
            is_bluray_disc_root: is_bd,
            session_id: "sess001".into(),
        }
    }

    #[test]
    fn builds_commands_for_all_player_frameworks() {
        // PotPlayer
        let pot = build_launch_command(&PlayerSettings::default(), &sample_req(false)).unwrap();
        assert_eq!(pot.program, "PotPlayerMini64.exe");
        assert!(pot.args.contains(&"/seek=01:02:05".to_string()));
        assert!(pot.args.contains(&"/title=Breaking Bad S05E14".to_string()));
        assert!(pot.args.contains(&r"/sub=C:\cache\sub.zh.ass".to_string()));

        // mpv (Blu-ray virtual mount)
        let mut s_mpv = PlayerSettings::default();
        s_mpv.framework = PlayerFramework::Mpv;
        let mpv = build_launch_command(&s_mpv, &sample_req(true)).unwrap();
        assert!(mpv.args[0].starts_with("bd:///"));
        assert!(mpv.args.iter().any(|a| a.starts_with("--input-ipc-server=")));

        // VLC (Blu-ray)
        let mut s_vlc = PlayerSettings::default();
        s_vlc.framework = PlayerFramework::Vlc;
        let vlc = build_launch_command(&s_vlc, &sample_req(true)).unwrap();
        assert!(vlc.args[0].starts_with("bluray:///"));
        assert!(vlc.args.contains(&"--extraintf=http".to_string()));

        // KMPlayer
        let mut s_km = PlayerSettings::default();
        s_km.framework = PlayerFramework::KmPlayer;
        let km = build_launch_command(&s_km, &sample_req(false)).unwrap();
        assert_eq!(km.program, "KMPlayer64.exe");

        // Builtin libmpv
        let mut s_bi = PlayerSettings::default();
        s_bi.framework = PlayerFramework::BuiltinLibmpv;
        let bi = build_launch_command(&s_bi, &sample_req(false)).unwrap();
        assert_eq!(bi.ipc_endpoint.as_deref(), Some("ffi:libmpv"));

        // Custom
        let s_custom = PlayerSettings {
            framework: PlayerFramework::Custom,
            executable_path: Some(PathBuf::from("mpc-hc64.exe")),
            custom_args_template: Some(vec!["{url}".into(), "/start".into(), "{seek_sec}".into()]),
            ..Default::default()
        };
        let custom = build_launch_command(&s_custom, &sample_req(false)).unwrap();
        assert_eq!(custom.args, vec!["http://127.0.0.1:19800/s/abc123.mkv", "/start", "3725"]);
    }

    #[test]
    fn normalizes_gb18030_and_utf16le_subtitles_to_utf8() {
        let (gbk_bytes, _, _) = encoding_rs::GB18030.encode("1\n00:00:01,000 --> 00:00:04,000\n中文字幕测试");
        assert_eq!(
            normalize_subtitle_to_utf8(&gbk_bytes),
            "1\n00:00:01,000 --> 00:00:04,000\n中文字幕测试"
        );

        let mut utf16 = vec![0xFFu8, 0xFEu8];
        for unit in "杜比视界".encode_utf16() {
            utf16.extend_from_slice(&unit.to_le_bytes());
        }
        assert_eq!(normalize_subtitle_to_utf8(&utf16), "杜比视界");
    }
}
