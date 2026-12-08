//! Persistent configuration & shared runtime state for `cloud-bridge` (MIT).

use cloud_core::crypto::CredentialCipher;
use cloud_core::db::Database;
use cloud_core::models::{now_ms, QrLoginSession};
use cloud_core::player::PlayerSettings;
use cloud_core::providers::external_plugin::{ExternalPluginConfig, ExternalPluginProvider};
use cloud_core::providers::local_strm::LocalStrmProvider;
use cloud_core::providers::openlist_webdav::{
    OpenListWebDavConfig, OpenListWebDavProvider, RemoteFsMode,
};
use cloud_core::providers::pan115::{Pan115Config, Pan115Provider};
use cloud_core::providers::quark::{QuarkConfig, QuarkProvider};
use cloud_core::providers::ProviderRegistry;
use cloud_core::proxy::{LocalStreamProxy, ProxyTuning};
use dashmap::DashMap;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::RwLock;

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LibraryCategory {
    Movies,
    #[serde(alias = "tvshows")]
    TvShows,
    Anime,
    Music,
    #[serde(alias = "musicvideos")]
    MusicVideos,
    Books,
    #[serde(alias = "homevideos")]
    HomeVideos,
    Mixed,
}

impl LibraryCategory {
    pub fn jellyfin_collection_type(&self) -> Option<&'static str> {
        match self {
            Self::Movies => Some("movies"),
            Self::TvShows | Self::Anime => Some("tvshows"),
            Self::Music => Some("music"),
            Self::MusicVideos => Some("musicvideos"),
            Self::Books => Some("books"),
            Self::HomeVideos => Some("homevideos"),
            Self::Mixed => None,
        }
    }

    pub fn default_subdir(&self) -> &'static str {
        match self {
            Self::Movies => "Movies",
            Self::TvShows => "TV",
            Self::Anime => "Anime",
            Self::Music => "Music",
            Self::MusicVideos => "MusicVideos",
            Self::Books => "Books",
            Self::HomeVideos => "HomeVideos",
            Self::Mixed => "Mixed",
        }
    }

    pub fn display_label(&self) -> &'static str {
        match self {
            Self::Movies => "电影",
            Self::TvShows => "电视节目 / 剧集",
            Self::Anime => "动漫 / 番剧",
            Self::Music => "音乐",
            Self::MusicVideos => "音乐视频 / 演唱会",
            Self::Books => "电子书 / 有声书",
            Self::HomeVideos => "家庭视频",
            Self::Mixed => "混合影音",
        }
    }
}

pub fn sanitize_subdir_name(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            _ if c.is_control() => '_',
            _ => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').trim();
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryDefinition {
    pub id: String,
    pub name: String,
    pub category: LibraryCategory,
    pub output_subdir: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderBinding {
    pub id: String,
    pub source_id: String,
    pub remote_node_id: String,
    pub remote_path_label: String,
    pub library_id: String,
    #[serde(default = "default_true")]
    pub recursive: bool,
    #[serde(default = "default_true")]
    pub sync_sidecars: bool,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedSource {
    pub id: String,
    pub provider: String, // "quark" | "115" | "openlist" | "webdav" | "local" | "external"
    pub display_name: String,
    pub root_node: String,
    pub encrypted_credential: String,
    pub endpoint_url: Option<String>, // OpenList/WebDAV/ExternalPlugin base URL
    pub username: Option<String>,
    pub bearer_token: Option<String>,
    pub external_provider_id: Option<String>, // e.g. "uc" | "123" | "139" | "xunlei"
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BridgeConfig {
    pub bind_addr: String,
    pub public_base_url: String,
    pub jellyfin_url: String,
    pub jellyfin_api_key: String,
    pub strm_output_dir: PathBuf,
    pub player: PlayerSettings,
    pub sources: Vec<SavedSource>,
    #[serde(default)]
    pub libraries: Vec<LibraryDefinition>,
    #[serde(default)]
    pub bindings: Vec<FolderBinding>,
}

impl BridgeConfig {
    pub fn library_local_path(&self, lib: &LibraryDefinition) -> PathBuf {
        let sub = sanitize_subdir_name(&lib.output_subdir, lib.category.default_subdir());
        self.strm_output_dir.join(sub)
    }

    /// Seeds default libraries on fresh or legacy configs and migrates any existing
    /// `SavedSource.root_node` into an explicit `FolderBinding` without losing data.
    pub fn ensure_default_libraries_and_migrate(&mut self) {
        if self.libraries.is_empty() {
            self.libraries = vec![
                LibraryDefinition {
                    id: "lib_movies".into(),
                    name: "电影".into(),
                    category: LibraryCategory::Movies,
                    output_subdir: "Movies".into(),
                    enabled: true,
                },
                LibraryDefinition {
                    id: "lib_tv".into(),
                    name: "电视节目".into(),
                    category: LibraryCategory::TvShows,
                    output_subdir: "TV".into(),
                    enabled: true,
                },
                LibraryDefinition {
                    id: "lib_music".into(),
                    name: "音乐".into(),
                    category: LibraryCategory::Music,
                    output_subdir: "Music".into(),
                    enabled: true,
                },
            ];
        }

        if self.bindings.is_empty() && !self.sources.is_empty() {
            for src in &self.sources {
                if !src.enabled || src.root_node.trim().is_empty() {
                    continue;
                }
                let lower = src.display_name.to_ascii_lowercase();
                let target_lib_id = if src.display_name.contains("音乐")
                    || lower.contains("music")
                    || src.display_name.contains("无损")
                {
                    "lib_music"
                } else if src.display_name.contains("剧")
                    || src.display_name.contains("番")
                    || lower.contains("tv")
                {
                    "lib_tv"
                } else {
                    "lib_movies"
                };
                if self.libraries.iter().any(|l| l.id == target_lib_id) {
                    self.bindings.push(FolderBinding {
                        id: format!("bind_migrated_{}", src.id),
                        source_id: src.id.clone(),
                        remote_node_id: src.root_node.clone(),
                        remote_path_label: if src.root_node == "0" || src.root_node == "/" {
                            format!("{} / 根目录", src.display_name)
                        } else {
                            format!("{} ({})", src.display_name, src.root_node)
                        },
                        library_id: target_lib_id.into(),
                        recursive: true,
                        sync_sidecars: true,
                        enabled: true,
                    });
                }
            }
        }
    }
}

impl Default for BridgeConfig {
    fn default() -> Self {
        let mut cfg = Self {
            bind_addr: "127.0.0.1:19800".into(),
            public_base_url: "http://127.0.0.1:19800".into(),
            jellyfin_url: "http://127.0.0.1:8096".into(),
            jellyfin_api_key: String::new(),
            strm_output_dir: PathBuf::from("./cloud-library"),
            player: PlayerSettings::default(),
            sources: Vec::new(),
            libraries: Vec::new(),
            bindings: Vec::new(),
        };
        cfg.ensure_default_libraries_and_migrate();
        cfg
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SyncReport {
    pub running: bool,
    pub last_started_ms: i64,
    pub last_finished_ms: i64,
    pub scanned_dirs: usize,
    pub strm_written: usize,
    pub nfo_written: usize,
    pub subtitles_synced: usize,
    pub errors: Vec<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivePlaybackInfo {
    pub session_id: String,
    pub item_id: String,
    pub title: String,
    pub framework: String,
    pub position_sec: u64,
    pub duration_sec: u64,
    pub is_paused: bool,
    pub active: bool,
    pub updated_at_ms: i64,
}

pub struct BridgeState {
    pub data_dir: PathBuf,
    pub config_path: PathBuf,
    pub config: RwLock<BridgeConfig>,
    pub cipher: CredentialCipher,
    pub proxy: Arc<LocalStreamProxy>,
    pub registry: Arc<ProviderRegistry>,
    pub db: Arc<Database>,
    pub quark_qr_sessions: DashMap<String, (Arc<QuarkProvider>, QrLoginSession)>,
    pub pan115_qr_sessions: DashMap<String, (Arc<Pan115Provider>, QrLoginSession)>,
    /// Caches `(provider:account:node)` -> `(proxy_token, proxy_url, created_ms)`
    pub stream_token_cache: DashMap<String, (String, String, i64)>,
    pub sync_report: RwLock<SyncReport>,
    pub active_playbacks: DashMap<String, ActivePlaybackInfo>,
}

impl BridgeState {
    pub async fn init(data_dir: PathBuf) -> anyhow::Result<Arc<Self>> {
        std::fs::create_dir_all(&data_dir)?;
        let config_path = data_dir.join("bridge-config.json");
        let db_path = data_dir.join("cloud-bridge.db");

        let mut cfg: BridgeConfig = if config_path.exists() {
            let txt = std::fs::read_to_string(&config_path)?;
            serde_json::from_str(&txt).unwrap_or_default()
        } else {
            let mut def = BridgeConfig::default();
            def.strm_output_dir = data_dir.join("cloud-library");
            def
        };

        if let Ok(env_bind) = std::env::var("CLOUD_BRIDGE_BIND") {
            if !env_bind.trim().is_empty() {
                cfg.bind_addr = env_bind.trim().to_string();
                cfg.public_base_url = format!("http://{}", cfg.bind_addr);
            }
        }
        if let Ok(env_jf) = std::env::var("JELLYFIN_URL") {
            if !env_jf.trim().is_empty() {
                cfg.jellyfin_url = env_jf.trim_end_matches('/').to_string();
            }
        }
        if let Ok(env_strm) = std::env::var("CLOUD_STRM_DIR") {
            if !env_strm.trim().is_empty() {
                cfg.strm_output_dir = PathBuf::from(env_strm);
            }
        }

        std::fs::create_dir_all(&cfg.strm_output_dir)?;
        cfg.ensure_default_libraries_and_migrate();
        for lib in &cfg.libraries {
            if lib.enabled {
                let _ = std::fs::create_dir_all(cfg.library_local_path(lib));
            }
        }

        let passphrase = std::env::var("CLOUD_BRIDGE_SECRET")
            .unwrap_or_else(|_| format!("cloud-cinema-local-vault:{}", data_dir.display()));
        let cipher = CredentialCipher::from_passphrase(&passphrase);

        let proxy = LocalStreamProxy::new(ProxyTuning::default())?;
        let _proxy_addr = proxy.start("127.0.0.1:0").await?;
        let registry = Arc::new(ProviderRegistry::new());
        let db = Arc::new(Database::open_file(&db_path)?);

        let state = Arc::new(Self {
            data_dir,
            config_path,
            config: RwLock::new(cfg),
            cipher,
            proxy,
            registry,
            db,
            quark_qr_sessions: DashMap::new(),
            pan115_qr_sessions: DashMap::new(),
            stream_token_cache: DashMap::new(),
            sync_report: RwLock::new(SyncReport {
                message: "Idle".into(),
                ..Default::default()
            }),
            active_playbacks: DashMap::new(),
        });

        state.save_config().await?;
        state.rebuild_providers().await?;
        Ok(state)
    }

    pub async fn save_config(&self) -> anyhow::Result<()> {
        let cfg = self.config.read().await.clone();
        let json = serde_json::to_string_pretty(&cfg)?;
        std::fs::write(&self.config_path, json)?;
        Ok(())
    }

    pub fn decrypt_credential(&self, raw: &str) -> String {
        if raw.starts_with("v1:") {
            self.cipher.decrypt(raw).unwrap_or_default()
        } else {
            raw.to_string()
        }
    }

    pub fn encrypt_credential(&self, plain: &str) -> String {
        if plain.is_empty() {
            return String::new();
        }
        self.cipher
            .encrypt(plain)
            .unwrap_or_else(|_| plain.to_string())
    }

    pub async fn rebuild_providers(&self) -> anyhow::Result<()> {
        let sources = self.config.read().await.sources.clone();
        for src in sources {
            if !src.enabled {
                continue;
            }
            let cred = self.decrypt_credential(&src.encrypted_credential);
            match src.provider.as_str() {
                "quark" => {
                    if let Ok(p) = QuarkProvider::new(QuarkConfig::new(&src.id, cred)) {
                        self.registry.register(Arc::new(p));
                    }
                }
                "115" => {
                    if let Ok(p) = Pan115Provider::new(Pan115Config::new(&src.id, cred)) {
                        self.registry.register(Arc::new(p));
                    }
                }
                "openlist" | "webdav" => {
                    let mode = if src.provider == "openlist" {
                        RemoteFsMode::OpenListApi
                    } else {
                        RemoteFsMode::WebDav
                    };
                    if let Some(base) = src.endpoint_url {
                        let cfg = OpenListWebDavConfig {
                            account_id: src.id.clone(),
                            mode,
                            base_url: base,
                            username: src.username.clone(),
                            password: if cred.is_empty() { None } else { Some(cred) },
                            bearer_token: src.bearer_token.clone(),
                        };
                        if let Ok(p) = OpenListWebDavProvider::new(cfg) {
                            self.registry.register(Arc::new(p));
                        }
                    }
                }
                "local" => {
                    let root = Path::new(&src.root_node);
                    let p = LocalStrmProvider::new(&src.id, root);
                    self.registry.register(Arc::new(p));
                }
                "external" => {
                    if let (Some(base), Some(ext_id)) = (src.endpoint_url, src.external_provider_id)
                    {
                        let cfg = ExternalPluginConfig {
                            provider_id: ext_id,
                            account_id: src.id.clone(),
                            endpoint_url: base,
                            bearer_token: src.bearer_token.unwrap_or_default(),
                            credential: cred,
                        };
                        if let Ok(p) = ExternalPluginProvider::new(cfg) {
                            self.registry.register(Arc::new(p));
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    pub async fn upsert_source(&self, mut source: SavedSource) -> anyhow::Result<SavedSource> {
        if !source.encrypted_credential.is_empty() && !source.encrypted_credential.starts_with("v1:")
        {
            source.encrypted_credential = self.encrypt_credential(&source.encrypted_credential);
        }
        {
            let mut cfg = self.config.write().await;
            if let Some(existing) = cfg.sources.iter_mut().find(|s| s.id == source.id) {
                *existing = source.clone();
            } else {
                cfg.sources.push(source.clone());
            }
        }
        self.save_config().await?;
        self.rebuild_providers().await?;
        Ok(source)
    }

    pub async fn remove_source(&self, id: &str) -> anyhow::Result<bool> {
        let removed = {
            let mut cfg = self.config.write().await;
            let before = cfg.sources.len();
            cfg.sources.retain(|s| s.id != id);
            cfg.bindings.retain(|b| b.source_id != id);
            cfg.sources.len() < before
        };
        if removed {
            self.save_config().await?;
        }
        Ok(removed)
    }

    pub async fn upsert_library(
        &self,
        mut lib: LibraryDefinition,
    ) -> anyhow::Result<LibraryDefinition> {
        if lib.id.trim().is_empty() {
            lib.id = format!("lib_{}", &uuid::Uuid::new_v4().simple().to_string()[..10]);
        }
        if lib.name.trim().is_empty() {
            lib.name = lib.category.display_label().to_string();
        } else {
            lib.name = lib.name.trim().to_string();
        }
        lib.output_subdir = sanitize_subdir_name(&lib.output_subdir, lib.category.default_subdir());

        let local_path = {
            let mut cfg = self.config.write().await;
            if let Some(existing) = cfg.libraries.iter_mut().find(|l| l.id == lib.id) {
                *existing = lib.clone();
            } else {
                cfg.libraries.push(lib.clone());
            }
            cfg.library_local_path(&lib)
        };
        std::fs::create_dir_all(&local_path)?;
        self.save_config().await?;
        Ok(lib)
    }

    pub async fn patch_library(
        &self,
        id: &str,
        name: Option<String>,
        category: Option<LibraryCategory>,
        output_subdir: Option<String>,
        enabled: Option<bool>,
    ) -> anyhow::Result<Option<LibraryDefinition>> {
        let updated = {
            let mut cfg = self.config.write().await;
            if let Some(lib) = cfg.libraries.iter_mut().find(|l| l.id == id) {
                if let Some(n) = name {
                    if !n.trim().is_empty() {
                        lib.name = n.trim().to_string();
                    }
                }
                if let Some(cat) = category {
                    lib.category = cat;
                }
                if let Some(sub) = output_subdir {
                    lib.output_subdir = sanitize_subdir_name(&sub, lib.category.default_subdir());
                }
                if let Some(en) = enabled {
                    lib.enabled = en;
                }
                let cloned = lib.clone();
                let dir = cfg.library_local_path(&cloned);
                let _ = std::fs::create_dir_all(dir);
                Some(cloned)
            } else {
                None
            }
        };
        if updated.is_some() {
            self.save_config().await?;
        }
        Ok(updated)
    }

    pub async fn remove_library(&self, id: &str) -> anyhow::Result<bool> {
        let removed = {
            let mut cfg = self.config.write().await;
            let before = cfg.libraries.len();
            cfg.libraries.retain(|l| l.id != id);
            cfg.bindings.retain(|b| b.library_id != id);
            cfg.libraries.len() < before
        };
        if removed {
            self.save_config().await?;
        }
        Ok(removed)
    }

    pub async fn upsert_binding(&self, mut binding: FolderBinding) -> anyhow::Result<FolderBinding> {
        if binding.id.trim().is_empty() {
            binding.id = format!("bind_{}", &uuid::Uuid::new_v4().simple().to_string()[..10]);
        }
        binding.remote_node_id = binding.remote_node_id.trim().to_string();
        if binding.remote_path_label.trim().is_empty() {
            binding.remote_path_label = binding.remote_node_id.clone();
        }
        {
            let mut cfg = self.config.write().await;
            if !cfg.sources.iter().any(|s| s.id == binding.source_id) {
                anyhow::bail!("Unknown source_id: {}", binding.source_id);
            }
            if !cfg.libraries.iter().any(|l| l.id == binding.library_id) {
                anyhow::bail!("Unknown library_id: {}", binding.library_id);
            }
            if let Some(existing) = cfg.bindings.iter_mut().find(|b| {
                b.id == binding.id
                    || (b.source_id == binding.source_id
                        && b.remote_node_id == binding.remote_node_id
                        && b.library_id == binding.library_id)
            }) {
                binding.id = existing.id.clone();
                *existing = binding.clone();
            } else {
                cfg.bindings.push(binding.clone());
            }
        }
        self.save_config().await?;
        Ok(binding)
    }

    pub async fn patch_binding(
        &self,
        id: &str,
        library_id: Option<String>,
        remote_path_label: Option<String>,
        recursive: Option<bool>,
        sync_sidecars: Option<bool>,
        enabled: Option<bool>,
    ) -> anyhow::Result<Option<FolderBinding>> {
        let updated = {
            let mut cfg = self.config.write().await;
            if let Some(ref lid) = library_id {
                if !cfg.libraries.iter().any(|l| &l.id == lid) {
                    anyhow::bail!("Unknown library_id: {lid}");
                }
            }
            if let Some(b) = cfg.bindings.iter_mut().find(|b| b.id == id) {
                if let Some(lid) = library_id {
                    b.library_id = lid;
                }
                if let Some(lbl) = remote_path_label {
                    if !lbl.trim().is_empty() {
                        b.remote_path_label = lbl.trim().to_string();
                    }
                }
                if let Some(r) = recursive {
                    b.recursive = r;
                }
                if let Some(ss) = sync_sidecars {
                    b.sync_sidecars = ss;
                }
                if let Some(en) = enabled {
                    b.enabled = en;
                }
                Some(b.clone())
            } else {
                None
            }
        };
        if updated.is_some() {
            self.save_config().await?;
        }
        Ok(updated)
    }

    pub async fn remove_binding(&self, id: &str) -> anyhow::Result<bool> {
        let removed = {
            let mut cfg = self.config.write().await;
            let before = cfg.bindings.len();
            cfg.bindings.retain(|b| b.id != id);
            cfg.bindings.len() < before
        };
        if removed {
            self.save_config().await?;
        }
        Ok(removed)
    }

    pub async fn patch_source(
        &self,
        id: &str,
        root_node: Option<String>,
        display_name: Option<String>,
        enabled: Option<bool>,
    ) -> anyhow::Result<Option<SavedSource>> {
        let updated = {
            let mut cfg = self.config.write().await;
            if let Some(src) = cfg.sources.iter_mut().find(|s| s.id == id) {
                if let Some(rn) = root_node {
                    src.root_node = rn.trim().to_string();
                }
                if let Some(dn) = display_name {
                    if !dn.trim().is_empty() {
                        src.display_name = dn.trim().to_string();
                    }
                }
                if let Some(en) = enabled {
                    src.enabled = en;
                }
                Some(src.clone())
            } else {
                None
            }
        };
        if updated.is_some() {
            self.save_config().await?;
            self.rebuild_providers().await?;
        }
        Ok(updated)
    }

    pub fn lookup_cached_stream_url(&self, cache_key: &str) -> Option<(String, String)> {
        let entry = self.stream_token_cache.get(cache_key)?;
        let (tok, url, created) = entry.value();
        if now_ms() - *created < 8 * 60 * 1000 && self.proxy.telemetry(tok).is_some() {
            return Some((tok.clone(), url.clone()));
        }
        None
    }
}
