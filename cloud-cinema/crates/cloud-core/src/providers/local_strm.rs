//! Local Filesystem / SMB / `.strm` / Blu-ray (`BDMV` & `.iso`) Provider (MIT).

use crate::error::{CloudError, Result};
use crate::models::{now_ms, AccountStatus, DiscType, RemoteEntry, ResolvedStream};
use crate::providers::StorageProvider;
use async_trait::async_trait;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub struct LocalStrmProvider {
    account_id: String,
    root_dir: PathBuf,
}

impl LocalStrmProvider {
    pub fn new(account_id: impl Into<String>, root_dir: impl Into<PathBuf>) -> Self {
        Self {
            account_id: account_id.into(),
            root_dir: root_dir.into(),
        }
    }

    pub fn is_strm(path: &Path) -> bool {
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("strm"))
            .unwrap_or(false)
    }

    /// Reads the first non-empty target URL/path line from a `.strm` file.
    pub fn read_strm_target(path: &Path) -> Result<String> {
        let content = std::fs::read_to_string(path)?;
        let line = content
            .lines()
            .map(|l| l.trim())
            .find(|l| !l.is_empty() && !l.starts_with('#'))
            .ok_or_else(|| CloudError::InvalidArgument(format!("Empty .strm file: {}", path.display())))?;
        Ok(line.to_string())
    }

    /// Finds sidecar subtitle files matching the video stem (e.g. `S01E01.zh.ass`, `S01E01.srt`).
    pub fn find_sidecar_subtitles(media_path: &Path) -> Vec<PathBuf> {
        let Some(parent) = media_path.parent() else {
            return Vec::new();
        };
        let Some(stem) = media_path.file_stem().and_then(|s| s.to_str()) else {
            return Vec::new();
        };
        let stem_lower = stem.to_ascii_lowercase();
        let mut subs = Vec::new();
        if let Ok(rd) = std::fs::read_dir(parent) {
            for entry in rd.flatten() {
                let p = entry.path();
                if !p.is_file() {
                    continue;
                }
                let ext = p
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if !matches!(ext.as_str(), "ass" | "ssa" | "srt" | "vtt" | "sup") {
                    continue;
                }
                if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                    if name.to_ascii_lowercase().starts_with(&stem_lower) {
                        subs.push(p);
                    }
                }
            }
        }
        subs.sort();
        subs
    }

    fn detect_disc_type(path: &Path, is_dir: bool) -> Option<DiscType> {
        if is_dir {
            if path.join("BDMV").join("index.bdmv").is_file()
                || path.join("index.bdmv").is_file()
            {
                return Some(DiscType::Bdmv);
            }
            return None;
        }
        let lower = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if lower.ends_with(".iso") {
            Some(DiscType::Iso)
        } else if lower.contains("remux") || lower.ends_with(".m2ts") {
            Some(DiscType::Remux)
        } else {
            None
        }
    }
}

#[async_trait]
impl StorageProvider for LocalStrmProvider {
    fn provider_id(&self) -> &str {
        "local"
    }

    fn account_id(&self) -> &str {
        &self.account_id
    }

    async fn list_dir(&self, node_id: &str) -> Result<Vec<RemoteEntry>> {
        let dir = if node_id.is_empty() || node_id == "/" {
            self.root_dir.clone()
        } else {
            PathBuf::from(node_id)
        };
        let account_id = self.account_id.clone();

        tokio::task::spawn_blocking(move || -> Result<Vec<RemoteEntry>> {
            let mut entries = Vec::new();
            for item in std::fs::read_dir(&dir)? {
                let item = item?;
                let path = item.path();
                let meta = item.metadata()?;
                let is_dir = meta.is_dir();
                let name = item.file_name().to_string_lossy().to_string();
                let is_strm = !is_dir && Self::is_strm(&path);
                let disc_type = Self::detect_disc_type(&path, is_dir);
                let updated_at_ms = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or(0);

                entries.push(RemoteEntry {
                    provider: if is_strm { "strm".into() } else { "local".into() },
                    account_id: account_id.clone(),
                    node_id: path.to_string_lossy().to_string(),
                    pick_code: None,
                    name,
                    path: path.to_string_lossy().to_string(),
                    size: if is_dir { 0 } else { meta.len() },
                    is_dir,
                    updated_at_ms,
                    disc_type,
                });
            }
            entries.sort_by(|a, b| a.name.cmp(&b.name));
            Ok(entries)
        })
        .await
        .map_err(|e| CloudError::Io(std::io::Error::new(std::io::ErrorKind::Other, e)))?
    }

    async fn resolve_stream(
        &self,
        entry: &RemoteEntry,
        _force_refresh: bool,
    ) -> Result<ResolvedStream> {
        let p = PathBuf::from(&entry.node_id);
        if Self::is_strm(&p) {
            let target = Self::read_strm_target(&p)?;
            let is_hls = target.to_ascii_lowercase().contains(".m3u8");
            return Ok(ResolvedStream {
                url: target,
                headers: BTreeMap::new(),
                content_length: None,
                expires_at_ms: now_ms() + 60 * 60 * 1000,
                is_hls,
                fallback_variants: Vec::new(),
            });
        }

        if !p.exists() {
            return Err(CloudError::NotFound(format!(
                "Local media path does not exist: {}",
                p.display()
            )));
        }
        let size = std::fs::metadata(&p).ok().map(|m| m.len());
        Ok(ResolvedStream {
            url: p.to_string_lossy().to_string(),
            headers: BTreeMap::new(),
            content_length: size,
            expires_at_ms: now_ms() + 24 * 60 * 60 * 1000,
            is_hls: false,
            fallback_variants: Vec::new(),
        })
    }

    async fn health_check(&self) -> Result<AccountStatus> {
        let valid = self.root_dir.exists();
        Ok(AccountStatus {
            provider: "local".into(),
            account_id: self.account_id.clone(),
            nickname: self.root_dir.to_string_lossy().to_string(),
            member_type: "Local / STRM".into(),
            total_bytes: 0,
            used_bytes: 0,
            valid,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn local_strm_detects_strm_subtitles_iso_and_bdmv() {
        let dir = tempfile::tempdir().unwrap();
        let strm_path = dir.path().join("Show.S01E01.strm");
        std::fs::write(&strm_path, "# comment\nhttp://127.0.0.1:5244/d/quark/Show.S01E01.mkv\n")
            .unwrap();
        std::fs::write(dir.path().join("Show.S01E01.zh.ass"), "subtitle").unwrap();
        std::fs::write(dir.path().join("Movie.2024.iso"), "iso-stub").unwrap();
        std::fs::create_dir_all(dir.path().join("Avatar.2009.BluRay").join("BDMV")).unwrap();
        std::fs::write(
            dir.path()
                .join("Avatar.2009.BluRay")
                .join("BDMV")
                .join("index.bdmv"),
            b"INDX0200",
        )
        .unwrap();

        let provider = LocalStrmProvider::new("local1", dir.path());
        let entries = provider.list_dir("").await.unwrap();

        let strm_entry = entries.iter().find(|e| e.name == "Show.S01E01.strm").unwrap();
        assert_eq!(strm_entry.provider, "strm");
        let resolved = provider.resolve_stream(strm_entry, false).await.unwrap();
        assert_eq!(resolved.url, "http://127.0.0.1:5244/d/quark/Show.S01E01.mkv");

        let subs = LocalStrmProvider::find_sidecar_subtitles(&strm_path);
        assert_eq!(subs.len(), 1);
        assert!(subs[0].to_string_lossy().ends_with("Show.S01E01.zh.ass"));

        let iso_entry = entries.iter().find(|e| e.name == "Movie.2024.iso").unwrap();
        assert_eq!(iso_entry.disc_type, Some(DiscType::Iso));

        let bdmv_entry = entries.iter().find(|e| e.name == "Avatar.2009.BluRay").unwrap();
        assert_eq!(bdmv_entry.disc_type, Some(DiscType::Bdmv));
    }
}
