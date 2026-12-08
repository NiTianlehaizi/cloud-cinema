pub mod external_plugin;
pub mod local_strm;
pub mod openlist_webdav;
pub mod pan115;
pub mod quark;

use crate::error::Result;
use crate::models::{AccountStatus, RemoteEntry, ResolvedStream};
use async_trait::async_trait;
use dashmap::DashMap;
use std::sync::Arc;

#[async_trait]
pub trait StorageProvider: Send + Sync {
    fn provider_id(&self) -> &str;
    fn account_id(&self) -> &str;
    async fn list_dir(&self, node_id: &str) -> Result<Vec<RemoteEntry>>;
    async fn resolve_stream(
        &self,
        entry: &RemoteEntry,
        force_refresh: bool,
    ) -> Result<ResolvedStream>;
    async fn health_check(&self) -> Result<AccountStatus>;
}

/// Thread-safe registry mapping `(provider_id:account_id)` -> `Arc<dyn StorageProvider>`.
#[derive(Default)]
pub struct ProviderRegistry {
    providers: DashMap<String, Arc<dyn StorageProvider>>,
}

impl ProviderRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn key(provider_id: &str, account_id: &str) -> String {
        format!("{provider_id}:{account_id}")
    }

    pub fn register(&self, provider: Arc<dyn StorageProvider>) {
        let key = Self::key(provider.provider_id(), provider.account_id());
        self.providers.insert(key, provider);
    }

    pub fn get(&self, provider_id: &str, account_id: &str) -> Option<Arc<dyn StorageProvider>> {
        let key = Self::key(provider_id, account_id);
        self.providers.get(&key).map(|v| Arc::clone(v.value()))
    }

    pub fn list_keys(&self) -> Vec<String> {
        self.providers.iter().map(|e| e.key().clone()).collect()
    }
}
