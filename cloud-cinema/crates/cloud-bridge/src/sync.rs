//! STRM + Tag-Only NFO Sync & Jellyfin Library Auto-Import (MIT).
//!
//! Pure metadata directory scan (zero `ffprobe` during scan):
//! - Respects user-created `LibraryDefinition` & `FolderBinding` mappings
//! - Cleans anti-censorship Chinese directory/file names locally without touching cloud filenames
//! - Emits `.strm` + tag-only `.nfo` (without dummy `<title>`), leaving TMDB/Bangumi metadata
//!   scraping to Jellyfin's built-in plugins (while preserving tech/source `<tag>` badges).

use crate::state::{
    BridgeState, FolderBinding, LibraryCategory, LibraryDefinition, SavedSource, SyncReport,
};
use cloud_core::models::{now_ms, EpisodeMetadata, MediaKind, ParsedMediaName, RemoteEntry};
use cloud_core::providers::StorageProvider;
use cloud_core::scraper::nfo::serialize_episode_nfo;
use cloud_core::scraper::parser::parse_media_filename;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const VIDEO_EXTS: &[&str] = &[
    "mkv", "mp4", "m4v", "avi", "mov", "ts", "m2ts", "webm", "wmv", "flv", "iso", "strm",
];
const AUDIO_EXTS: &[&str] = &["mp3", "flac", "wav", "aac", "ogg", "m4a", "opus", "dsf"];
const BOOK_EXTS: &[&str] = &["epub", "pdf", "mobi", "azw3", "cbz", "cbr"];

fn is_supported_media(name: &str, cat: &LibraryCategory) -> bool {
    let ext = name
        .rsplit('.')
        .next()
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match cat {
        LibraryCategory::Music => AUDIO_EXTS.contains(&ext.as_str()),
        LibraryCategory::Books => {
            BOOK_EXTS.contains(&ext.as_str()) || AUDIO_EXTS.contains(&ext.as_str())
        }
        LibraryCategory::Mixed => {
            VIDEO_EXTS.contains(&ext.as_str())
                || AUDIO_EXTS.contains(&ext.as_str())
                || BOOK_EXTS.contains(&ext.as_str())
        }
        _ => VIDEO_EXTS.contains(&ext.as_str()),
    }
}

fn sanitize_fs_segment(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => ' ',
            _ if c.is_control() => ' ',
            _ => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches('.');
    if trimmed.is_empty() {
        "Untitled".to_string()
    } else {
        trimmed.to_string()
    }
}

fn provider_display_tag(provider: &str) -> &'static str {
    match provider {
        "quark" => "夸克直连",
        "115" => "115直连",
        "openlist" => "OpenList",
        "webdav" => "WebDAV",
        "local" | "strm" => "本地源",
        "uc" => "UC直连",
        "123" => "123直连",
        "139" => "139直连",
        "xunlei" => "迅雷直连",
        _ => "云盘直连",
    }
}

pub fn normalize_path_key(raw: &str) -> String {
    raw.trim()
        .trim_start_matches(r"\\?\")
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase()
}

pub fn count_library_media_files(dir: &Path) -> usize {
    fn walk(p: &Path, depth: usize, acc: &mut usize) {
        if depth > 6 {
            return;
        }
        let Ok(rd) = std::fs::read_dir(p) else {
            return;
        };
        for entry in rd.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, depth + 1, acc);
            } else if path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("strm"))
                .unwrap_or(false)
            {
                *acc += 1;
            }
        }
    }
    let mut count = 0usize;
    if dir.exists() {
        walk(dir, 0, &mut count);
    }
    count
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JellyfinVirtualFolder {
    pub name: String,
    pub item_id: String,
    pub collection_type: Option<String>,
    pub locations: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JellyfinImportResult {
    pub ok: bool,
    pub created: bool,
    pub status: String,
    pub collection_type: Option<String>,
    pub library_name: String,
    pub local_path: String,
    pub message: String,
}

pub async fn fetch_jellyfin_libraries(
    jf_url: &str,
    api_key: &str,
) -> anyhow::Result<Vec<JellyfinVirtualFolder>> {
    let url = format!("{}/Library/VirtualFolders", jf_url.trim_end_matches('/'));
    let resp = reqwest::Client::new()
        .get(&url)
        .header("Authorization", format!("MediaBrowser Token=\"{}\"", api_key.trim()))
        .send()
        .await?;
    if !resp.status().is_success() {
        anyhow::bail!("Jellyfin VirtualFolders HTTP {}", resp.status());
    }
    let arr: Vec<Value> = resp.json().await?;
    let mut out = Vec::with_capacity(arr.len());
    for v in arr {
        let name = v
            .get("Name")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let item_id = v
            .get("ItemId")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let collection_type = v
            .get("CollectionType")
            .and_then(|x| x.as_str())
            .map(|s| s.to_string());
        let locations = v
            .get("Locations")
            .and_then(|x| x.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|s| s.as_str().map(|x| x.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        out.push(JellyfinVirtualFolder {
            name,
            item_id,
            collection_type,
            locations,
        });
    }
    Ok(out)
}

pub async fn import_library_to_jellyfin(
    jf_url: &str,
    api_key: &str,
    lib: &LibraryDefinition,
    local_dir: &Path,
) -> anyhow::Result<JellyfinImportResult> {
    if api_key.trim().is_empty() {
        anyhow::bail!("请先在设置中填写 Jellyfin API Key");
    }
    std::fs::create_dir_all(local_dir)?;
    let abs = std::fs::canonicalize(local_dir).unwrap_or_else(|_| local_dir.to_path_buf());
    let clean_path = abs.to_string_lossy().trim_start_matches(r"\\?\").to_string();
    let target_key = normalize_path_key(&clean_path);

    let existing = fetch_jellyfin_libraries(jf_url, api_key)
        .await
        .unwrap_or_default();
    if let Some(found) = existing.iter().find(|vf| {
        vf.locations
            .iter()
            .any(|loc| normalize_path_key(loc) == target_key)
    }) {
        return Ok(JellyfinImportResult {
            ok: true,
            created: false,
            status: "already_imported".into(),
            collection_type: found.collection_type.clone(),
            library_name: found.name.clone(),
            local_path: clean_path,
            message: format!("Jellyfin 中已存在关联媒体库「{}」", found.name),
        });
    }

    let client = reqwest::Client::new();
    let base = jf_url.trim_end_matches('/');
    let mut url = format!(
        "{base}/Library/VirtualFolders?name={}&refreshLibrary=true",
        urlencoding::encode(&lib.name)
    );
    if let Some(ct) = lib.category.jellyfin_collection_type() {
        url.push_str(&format!("&collectionType={}", urlencoding::encode(ct)));
    }

    // Add path via query + body PathInfos per Jellyfin 10.10+/12.4 VirtualFolders API
    url.push_str(&format!("&paths={}", urlencoding::encode(&clean_path)));
    let resp = client
        .post(&url)
        .header("Authorization", format!("MediaBrowser Token=\"{}\"", api_key.trim()))
        .json(&serde_json::json!({
            "LibraryOptions": {
                "Enabled": true,
                "EnablePhotos": true,
                "EnableRealtimeMonitor": true,
                "EnableInternetProviders": true,
                "SaveLocalMetadata": true,
                "SaveSubtitlesWithMedia": true,
                "PathInfos": [{ "Path": clean_path }]
            }
        }))
        .send()
        .await?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        anyhow::bail!("Jellyfin 创建媒体库失败 (HTTP {status}): {body}");
    }

    Ok(JellyfinImportResult {
        ok: true,
        created: true,
        status: "created".into(),
        collection_type: lib.category.jellyfin_collection_type().map(|s| s.to_string()),
        library_name: lib.name.clone(),
        local_path: clean_path,
        message: format!("已在 Jellyfin 中自动创建并导入媒体库「{}」", lib.name),
    })
}

pub async fn run_sync(state: Arc<BridgeState>, target_library_id: Option<String>) -> SyncReport {
    {
        let mut rep = state.sync_report.write().await;
        if rep.running {
            return rep.clone();
        }
        *rep = SyncReport {
            running: true,
            last_started_ms: now_ms(),
            message: "正在同步网盘目录并生成 STRM 索引...".into(),
            ..Default::default()
        };
    }

    let cfg = state.config.read().await.clone();
    let mut report = SyncReport {
        running: true,
        last_started_ms: now_ms(),
        ..Default::default()
    };

    let active_bindings: Vec<FolderBinding> = cfg
        .bindings
        .iter()
        .filter(|b| b.enabled)
        .filter(|b| {
            target_library_id
                .as_deref()
                .map(|id| b.library_id == id)
                .unwrap_or(true)
        })
        .cloned()
        .collect();

    let mut lib_trackers: HashMap<String, (PathBuf, HashSet<String>, bool)> = HashMap::new();

    if !active_bindings.is_empty() {
        for binding in active_bindings {
            let Some(lib) = cfg.libraries.iter().find(|l| l.id == binding.library_id && l.enabled)
            else {
                continue;
            };
            let Some(src) = cfg.sources.iter().find(|s| s.id == binding.source_id && s.enabled)
            else {
                continue;
            };
            let lookup_provider = if src.provider == "external" {
                src.external_provider_id.as_deref().unwrap_or("external")
            } else {
                src.provider.as_str()
            };
            let Some(provider) = state.registry.get(lookup_provider, &src.id) else {
                report.errors.push(format!(
                    "Provider not loaded: {}:{}",
                    lookup_provider, src.id
                ));
                continue;
            };

            let lib_root = cfg.library_local_path(lib);
            let tracker = lib_trackers
                .entry(lib.id.clone())
                .or_insert_with(|| (lib_root.clone(), HashSet::new(), false));
            let mut visited = HashSet::new();
            let max_depth = if binding.recursive { 6 } else { 0 };
            let binding_leaf = binding
                .remote_path_label
                .rsplit('/')
                .next()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            // If user bound a specific show folder carrying `[tmdbid-...]` directly, keep it as top folder
            let initial_top_folder = binding_leaf
                .filter(|s| s.to_ascii_lowercase().contains("tmdbid") || s.to_ascii_lowercase().contains("imdbid"));
            walk_and_emit(
                &provider,
                src,
                lib,
                binding.sync_sidecars,
                &binding.remote_node_id,
                binding_leaf.or(Some(&binding.remote_path_label)),
                initial_top_folder,
                0,
                max_depth,
                &cfg.public_base_url,
                &lib_root,
                &mut visited,
                &mut tracker.1,
                &mut tracker.2,
                &mut report,
            )
            .await;
        }
    } else {
        // Fallback: scan source roots directly if user hasn't created custom bindings yet
        for src in &cfg.sources {
            if !src.enabled {
                continue;
            }
            let lookup_provider = if src.provider == "external" {
                src.external_provider_id.as_deref().unwrap_or("external")
            } else {
                src.provider.as_str()
            };
            let Some(provider) = state.registry.get(lookup_provider, &src.id) else {
                report
                    .errors
                    .push(format!("Provider not loaded: {}:{}", lookup_provider, src.id));
                continue;
            };
            let default_lib = LibraryDefinition {
                id: "default".into(),
                name: "默认混合库".into(),
                category: LibraryCategory::Mixed,
                output_subdir: "Mixed".into(),
                enabled: true,
            };
            let mut visited = HashSet::new();
            let mut dummy_written = HashSet::new();
            let mut dummy_err = false;
            walk_and_emit(
                &provider,
                src,
                &default_lib,
                true,
                &src.root_node,
                None,
                None,
                0,
                6,
                &cfg.public_base_url,
                &cfg.strm_output_dir,
                &mut visited,
                &mut dummy_written,
                &mut dummy_err,
                &mut report,
            )
            .await;
        }
    }

    // Prune orphaned/stale `.strm` & `.nfo` files for libraries that completed without list errors
    let mut pruned_files = 0usize;
    for (_lib_id, (lib_root, written_paths, had_error)) in lib_trackers {
        if !had_error && !written_paths.is_empty() {
            pruned_files += prune_stale_library_files(&lib_root, &written_paths);
        }
    }

    if !cfg.jellyfin_api_key.trim().is_empty() {
        let refresh_url = format!("{}/Library/Refresh", cfg.jellyfin_url.trim_end_matches('/'));
        if let Err(e) = reqwest::Client::new()
            .post(&refresh_url)
            .header("Authorization", format!("MediaBrowser Token=\"{}\"", cfg.jellyfin_api_key.trim()))
            .send()
            .await
        {
            report
                .errors
                .push(format!("Jellyfin refresh warning: {e}"));
        }
    }

    report.running = false;
    report.last_finished_ms = now_ms();
    report.message = format!(
        "同步完成：扫描 {} 个目录，写入 {} 个 STRM，生成 {} 个 NFO，清理 {} 个旧残留（{} 条警告）",
        report.scanned_dirs,
        report.strm_written,
        report.nfo_written,
        pruned_files,
        report.errors.len()
    );
    *state.sync_report.write().await = report.clone();
    report
}

fn path_tracking_key(p: &Path) -> String {
    normalize_path_key(&p.to_string_lossy())
}

/// Removes stale `.strm` and `.nfo` files inside `lib_root` that were NOT emitted during
/// this clean sync pass, then removes empty subdirectories bottom-up.
fn prune_stale_library_files(lib_root: &Path, kept: &HashSet<String>) -> usize {
    if !lib_root.is_dir() {
        return 0;
    }
    let mut removed = 0usize;
    let mut dirs_to_check = Vec::new();
    let mut stack = vec![lib_root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                dirs_to_check.push(p.clone());
                stack.push(p);
            } else if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
                let lower = ext.to_ascii_lowercase();
                if matches!(lower.as_str(), "strm" | "nfo") {
                    let key = path_tracking_key(&p);
                    if !kept.contains(&key) && std::fs::remove_file(&p).is_ok() {
                        removed += 1;
                    }
                }
            }
        }
    }
    // Remove directories that no longer contain any media files (`.strm` or ebooks)
    dirs_to_check.sort_by(|a, b| b.as_os_str().len().cmp(&a.as_os_str().len()));
    for d in dirs_to_check {
        let has_media = dir_contains_media(&d);
        if !has_media {
            let _ = std::fs::remove_dir_all(&d);
        }
    }
    removed
}

fn dir_contains_media(dir: &Path) -> bool {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return false;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            if dir_contains_media(&p) {
                return true;
            }
        } else if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
            let lower = ext.to_ascii_lowercase();
            if lower == "strm" || BOOK_EXTS.contains(&lower.as_str()) {
                return true;
            }
        }
    }
    false
}

fn has_explicit_sxxexx(stem: &str) -> bool {
    let bytes = stem.as_bytes();
    for i in 0..bytes.len() {
        if matches!(bytes[i], b'S' | b's') {
            let mut j = i + 1;
            let s_start = j;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j > s_start && j - s_start <= 2 && j < bytes.len() && matches!(bytes[j], b'E' | b'e') {
                let e_start = j + 1;
                let mut k = e_start;
                while k < bytes.len() && bytes[k].is_ascii_digit() {
                    k += 1;
                }
                if k > e_start && k - e_start <= 3 {
                    return true;
                }
            }
        }
    }
    false
}

/// Formats `<prefix> - <version with spaces>` into `<prefix> - <version.with.dots>` so
/// Jellyfin's multi-version dropdown displays the full release group & version label
/// (e.g. `1080p.BDRip.Moozzi2`) instead of truncating at the first space (`1080p`).
fn format_jellyfin_multiversion_stem(stem: &str) -> String {
    if let Some((prefix, ver)) = stem.split_once(" - ") {
        let compact_ver: String = ver
            .split_whitespace()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(".");
        if !compact_ver.is_empty() {
            return format!("{prefix} - {compact_ver}");
        }
    }
    stem.to_string()
}

fn ensure_unique_strm_stem(dir: &Path, base_stem: String, written_paths: &HashSet<String>) -> String {
    let cand = dir.join(format!("{base_stem}.strm"));
    if !written_paths.contains(&path_tracking_key(&cand)) {
        return base_stem;
    }
    for n in 2..=99 {
        let next = format!("{base_stem} - v{n}");
        let p = dir.join(format!("{next}.strm"));
        if !written_paths.contains(&path_tracking_key(&p)) {
            return next;
        }
    }
    base_stem
}

#[allow(clippy::too_many_arguments)]
fn walk_and_emit<'a>(
    provider: &'a Arc<dyn StorageProvider>,
    src: &'a SavedSource,
    lib: &'a LibraryDefinition,
    sync_sidecars: bool,
    node_id: &'a str,
    parent_dir_name: Option<&'a str>,
    top_cloud_folder: Option<&'a str>,
    depth: usize,
    max_depth: usize,
    public_base: &'a str,
    out_root: &'a Path,
    visited: &'a mut HashSet<String>,
    written_paths: &'a mut HashSet<String>,
    had_list_error: &'a mut bool,
    report: &'a mut SyncReport,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>> {
    Box::pin(async move {
        if depth > max_depth || !visited.insert(node_id.to_string()) {
            return;
        }
        report.scanned_dirs += 1;

        let entries = match provider.list_dir(node_id).await {
            Ok(list) => list,
            Err(e) => {
                *had_list_error = true;
                report
                    .errors
                    .push(format!("[{}] list_dir({}) failed: {e}", src.display_name, node_id));
                return;
            }
        };

        let sidecar_exts = ["ass", "ssa", "srt", "vtt", "lrc"];
        let sidecars: Vec<RemoteEntry> = if sync_sidecars {
            entries
                .iter()
                .filter(|e| {
                    !e.is_dir
                        && e.name
                            .rsplit('.')
                            .next()
                            .map(|ext| sidecar_exts.contains(&ext.to_ascii_lowercase().as_str()))
                            .unwrap_or(false)
                })
                .cloned()
                .collect()
        } else {
            Vec::new()
        };

        for entry in entries {
            if entry.is_dir {
                if depth < max_depth {
                    let next_top = top_cloud_folder.or(Some(entry.name.as_str()));
                    walk_and_emit(
                        provider,
                        src,
                        lib,
                        sync_sidecars,
                        &entry.node_id,
                        Some(&entry.name),
                        next_top,
                        depth + 1,
                        max_depth,
                        public_base,
                        out_root,
                        visited,
                        written_paths,
                        had_list_error,
                        report,
                    )
                    .await;
                }
                continue;
            }

            if !is_supported_media(&entry.name, &lib.category) {
                continue;
            }

            let parsed = parse_media_filename(&entry.name, parent_dir_name);
            if parsed.is_noise {
                continue;
            }

            if let Err(e) = write_strm_and_nfo(
                &entry,
                &parsed,
                &lib.category,
                top_cloud_folder,
                parent_dir_name,
                &sidecars,
                public_base,
                out_root,
                written_paths,
                report,
            )
            .await
            {
                report
                    .errors
                    .push(format!("Failed writing STRM for {}: {e}", entry.name));
            }
        }
    })
}

#[allow(clippy::too_many_arguments)]
async fn write_strm_and_nfo(
    entry: &RemoteEntry,
    parsed: &ParsedMediaName,
    cat: &LibraryCategory,
    top_cloud_folder: Option<&str>,
    parent_dir_name: Option<&str>,
    sidecars: &[RemoteEntry],
    public_base: &str,
    out_root: &Path,
    written_paths: &mut HashSet<String>,
    report: &mut SyncReport,
) -> std::io::Result<()> {
    let clean_show = sanitize_fs_segment(&parsed.clean_title);
    let stream_url = build_bridge_stream_url(public_base, entry);
    let orig_stem = sanitize_fs_segment(
        entry
            .name
            .rsplit_once('.')
            .map(|(s, _)| s)
            .unwrap_or(&entry.name),
    );

    let treat_as_tv = match cat {
        LibraryCategory::TvShows | LibraryCategory::Anime => true,
        LibraryCategory::Movies => false,
        _ => parsed.kind == MediaKind::Tv,
    };

    if matches!(
        cat,
        LibraryCategory::Music | LibraryCategory::Books | LibraryCategory::HomeVideos
    ) {
        std::fs::create_dir_all(out_root)?;
        let ext = entry
            .name
            .rsplit('.')
            .next()
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if *cat == LibraryCategory::Books && BOOK_EXTS.contains(&ext.as_str()) {
            let local_src = Path::new(&entry.node_id);
            let dst = out_root.join(&entry.name);
            if local_src.is_file() && !dst.exists() {
                let _ = std::fs::copy(local_src, &dst);
            }
            written_paths.insert(path_tracking_key(&dst));
            report.strm_written += 1;
        } else {
            let strm_path = out_root.join(format!("{orig_stem}.strm"));
            std::fs::write(&strm_path, format!("{stream_url}\n"))?;
            written_paths.insert(path_tracking_key(&strm_path));
            report.strm_written += 1;
        }
        copy_matching_sidecars(entry, &orig_stem, out_root, sidecars, report);
        return Ok(());
    }

    if treat_as_tv {
        // Respect the user's top-level cloud show folder when present so Menu/OVA/ED files stay grouped in ONE show!
        let show_folder_name = if let Some(top_dir) = top_cloud_folder {
            sanitize_fs_segment(top_dir)
        } else if let Some(y) = parsed.year {
            format!("{clean_show} ({y})")
        } else {
            clean_show.clone()
        };

        let show_dir = out_root.join(&show_folder_name);
        let parent_lower = parent_dir_name
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let is_extras_dir = matches!(
            parent_lower.as_str(),
            "extras" | "extra" | "featurettes" | "trailers" | "behind the scenes" | "bonus" | "花絮" | "特典"
        );

        let (season_dir, raw_stem, write_ep_nfo, season, ep_num) = if is_extras_dir {
            // Keep Jellyfin native `extras/` folder intact without polluting Season 00/01
            (show_dir.join("extras"), orig_stem.clone(), false, 0, 0)
        } else if let Some(ep) = parsed.episode {
            let s = parsed.season.unwrap_or(1);
            let dir = show_dir.join(format!("Season {s:02}"));
            // If the original filename already carries `SxxExx` (e.g. `请回答1988 S01E01 - 2160p 60fps HThoreau`),
            // keep it verbatim so Jellyfin natively displays Multi-Version dropdowns instead of overwriting!
            let st = if has_explicit_sxxexx(&orig_stem) {
                format_jellyfin_multiversion_stem(&orig_stem)
            } else {
                format!("{clean_show}.S{s:02}E{ep:02}")
            };
            (dir, st, true, s, ep)
        } else {
            // Specials / unnumbered episodes stay in Season 00 of the same show
            let dir = show_dir.join("Season 00");
            (dir, orig_stem.clone(), false, 0, 0)
        };

        std::fs::create_dir_all(&season_dir)?;
        let stem = ensure_unique_strm_stem(&season_dir, raw_stem, written_paths);
        let strm_path = season_dir.join(format!("{stem}.strm"));
        std::fs::write(&strm_path, format!("{stream_url}\n"))?;
        written_paths.insert(path_tracking_key(&strm_path));
        report.strm_written += 1;
        copy_matching_sidecars(entry, &stem, &season_dir, sidecars, report);

        if write_ep_nfo {
            let ep_nfo = season_dir.join(format!("{stem}.nfo"));
            written_paths.insert(path_tracking_key(&ep_nfo));
            if !ep_nfo.exists() {
                let mut tags = parsed.tech_badges.clone();
                tags.push(provider_display_tag(&entry.provider).to_string());
                let tag_xml: String = tags.iter().map(|t| format!("  <tag>{t}</tag>\n")).collect();
                let xml = format!(
                    "<?xml version=\"1.0\" encoding=\"utf-8\" standalone=\"yes\"?>\n<episodedetails>\n  <season>{season}</season>\n  <episode>{ep_num}</episode>\n{tag_xml}</episodedetails>\n"
                );
                std::fs::write(&ep_nfo, xml)?;
                report.nfo_written += 1;
            }
        }
    } else {
        let folder = if let Some(top_dir) = top_cloud_folder {
            sanitize_fs_segment(top_dir)
        } else if let Some(y) = parsed.year {
            format!("{clean_show} ({y})")
        } else {
            clean_show
        };

        let movie_dir = out_root.join(&folder);
        std::fs::create_dir_all(&movie_dir)?;
        let stem = ensure_unique_strm_stem(
            &movie_dir,
            format_jellyfin_multiversion_stem(&orig_stem),
            written_paths,
        );
        let strm_path = movie_dir.join(format!("{stem}.strm"));
        std::fs::write(&strm_path, format!("{stream_url}\n"))?;
        written_paths.insert(path_tracking_key(&strm_path));
        report.strm_written += 1;
        copy_matching_sidecars(entry, &stem, &movie_dir, sidecars, report);

        let nfo_path = movie_dir.join(format!("{stem}.nfo"));
        written_paths.insert(path_tracking_key(&nfo_path));
        if !nfo_path.exists() {
            let mut tags = parsed.tech_badges.clone();
            tags.push(provider_display_tag(&entry.provider).to_string());
            let tag_xml: String = tags.iter().map(|t| format!("  <tag>{t}</tag>\n")).collect();
            let xml = format!(
                "<?xml version=\"1.0\" encoding=\"utf-8\" standalone=\"yes\"?>\n<movie>\n{tag_xml}</movie>\n"
            );
            std::fs::write(&nfo_path, xml)?;
            report.nfo_written += 1;
        }
    }

    Ok(())
}

fn copy_matching_sidecars(
    video_entry: &RemoteEntry,
    target_stem: &str,
    target_dir: &Path,
    sidecars: &[RemoteEntry],
    report: &mut SyncReport,
) {
    let v_stem = video_entry
        .name
        .rsplit_once('.')
        .map(|(s, _)| s)
        .unwrap_or(&video_entry.name)
        .to_ascii_lowercase();
    for sc in sidecars {
        if !sc.name.to_ascii_lowercase().starts_with(&v_stem) {
            continue;
        }
        let ext = sc
            .name
            .rsplit('.')
            .next()
            .unwrap_or("srt")
            .to_ascii_lowercase();
        let src_path = Path::new(&sc.node_id);
        let dst_path = target_dir.join(format!("{target_stem}.{ext}"));
        if src_path.is_file() && !dst_path.exists() {
            if std::fs::copy(src_path, &dst_path).is_ok() {
                report.subtitles_synced += 1;
            }
        }
    }
}

pub fn build_bridge_stream_url(public_base: &str, entry: &RemoteEntry) -> String {
    let base = public_base.trim_end_matches('/');
    let mut url = format!(
        "{base}/stream/{}/{}/{}?name={}&size={}",
        urlencoding::encode(&entry.provider),
        urlencoding::encode(&entry.account_id),
        urlencoding::encode(&entry.node_id),
        urlencoding::encode(&entry.name),
        entry.size
    );
    if let Some(pc) = &entry.pick_code {
        if !pc.is_empty() {
            url.push_str(&format!("&pick_code={}", urlencoding::encode(pc)));
        }
    }
    if !entry.path.is_empty() {
        url.push_str(&format!("&path={}", urlencoding::encode(&entry.path)));
    }
    url
}

pub fn generate_demo_library(
    public_base: &str,
    out_root: &Path,
    data_dir: &Path,
) -> anyhow::Result<PathBuf> {
    let media_dir = data_dir.join("demo-media");
    std::fs::create_dir_all(&media_dir)?;
    let demo_mp4 = media_dir.join("Demo.S01E01.2160p.REMUX.DV.Atmos.mp4");

    if !demo_mp4.exists() {
        let _ = std::process::Command::new("ffmpeg")
            .args([
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=1280x720:rate=24:duration=10",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=10",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-shortest",
            ])
            .arg(&demo_mp4)
            .output();
    }

    let show_dir = out_root
        .join("TV")
        .join("CloudCinema 演示剧集 (2026)")
        .join("Season 01");
    std::fs::create_dir_all(&show_dir)?;

    let size = std::fs::metadata(&demo_mp4).map(|m| m.len()).unwrap_or(0);
    let entry = RemoteEntry {
        provider: "local".into(),
        account_id: "demo".into(),
        node_id: demo_mp4.to_string_lossy().to_string(),
        pick_code: None,
        name: "Demo.S01E01.2160p.REMUX.DV.Atmos.mp4".into(),
        path: demo_mp4.to_string_lossy().to_string(),
        size,
        is_dir: false,
        updated_at_ms: now_ms(),
        disc_type: None,
    };

    let strm_url = build_bridge_stream_url(public_base, &entry);
    std::fs::write(
        show_dir.join("CloudCinema 演示剧集.S01E01.strm"),
        format!("{strm_url}\n"),
    )?;

    std::fs::write(
        out_root
            .join("TV")
            .join("CloudCinema 演示剧集 (2026)")
            .join("tvshow.nfo"),
        r#"<?xml version="1.0" encoding="utf-8" standalone="yes"?>
<tvshow>
  <title>CloudCinema 演示剧集</title>
  <year>2026</year>
  <plot>用于本地验证 Jellyfin 子方案 2A：STRM 加速直出、单集独立标签徽章、防剧透模糊与 PotPlayer/VLC/mpv/KMPlayer/内置 libmpv 五大播放器切换及进度回传。</plot>
  <genre>科幻</genre>
  <genre>演示</genre>
  <tag>CloudBridge</tag>
  <tag>多网盘直连</tag>
</tvshow>"#,
    )?;

    let ep_meta = EpisodeMetadata {
        season_number: 1,
        episode_number: 1,
        title: "初见：单集标签与外部播放器联动".into(),
        overview: "本集演示 Jellyfin 原生读取单集 NFO 的 <tag> 标签，并通过 CloudBridge Enhancer 渲染单集徽章与直接唤起 PotPlayer / VLC / mpv / KMPlayer。".into(),
        still_url: None,
        air_date: Some("2026-12-08".into()),
        runtime_sec: Some(10),
        rating: Some(9.6),
        director: Some("CloudCinema".into()),
        guest_stars: vec!["PotPlayer".into(), "LocalStreamProxy".into()],
        tags: vec![
            "4K".into(),
            "REMUX".into(),
            "杜比视界".into(),
            "Atmos".into(),
            "夸克直连".into(),
            "高分神回".into(),
        ],
    };
    let nfo_xml = serialize_episode_nfo(&ep_meta)?;
    std::fs::write(show_dir.join("CloudCinema 演示剧集.S01E01.nfo"), nfo_xml)?;

    Ok(show_dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn sync_writes_strm_and_tag_only_nfo_without_dummy_title() {
        let tmp = tempfile::tempdir().unwrap();
        let mut report = SyncReport::default();

        let entry = RemoteEntry {
            provider: "quark".into(),
            account_id: "q1".into(),
            node_id: "fid_14".into(),
            pick_code: None,
            name: "EP14.2160p.REMUX.DV.mkv".into(),
            path: "/绝丨命丨毒丨师/EP14.2160p.REMUX.DV.mkv".into(),
            size: 1000,
            is_dir: false,
            updated_at_ms: 0,
            disc_type: None,
        };
        let mut parsed = parse_media_filename(&entry.name, Some("绝丨命丨毒丨师"));
        parsed.season = Some(5);

        let mut written = HashSet::new();
        write_strm_and_nfo(
            &entry,
            &parsed,
            &LibraryCategory::TvShows,
            None,
            Some("绝丨命丨毒丨师"),
            &[],
            "http://127.0.0.1:19800",
            tmp.path(),
            &mut written,
            &mut report,
        )
        .await
        .unwrap();

        let season_dir = tmp.path().join("绝命毒师").join("Season 05");
        assert!(season_dir.join("绝命毒师.S05E14.strm").is_file());

        let nfo = std::fs::read_to_string(season_dir.join("绝命毒师.S05E14.nfo")).unwrap();
        assert!(!nfo.contains("<title>"));
        assert!(nfo.contains("<tag>夸克直连</tag>"));
    }
}
