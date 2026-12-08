//! MIT Host Adapter for Process-Isolated External Cloud Provider Plugins.
//!
//! Communicates over loopback HTTP + JSON with any independent external provider binary
//! (for example, an AGPL-3.0 `providers-extra.exe` hosting UC / 123 / 139 / Xunlei / GuangYa)
//! using the 4-endpoint contract defined in `provider-plugin-sdk`.

use crate::error::{CloudError, Result};
use crate::models::{AccountStatus, RemoteEntry, ResolvedStream};
use crate::providers::StorageProvider;
use async_trait::async_trait;
use provider_plugin_sdk::{
    AuthAction, AuthRequest, AuthResponse, HealthResponse, ListRequest, ListResponse,
    PluginRemoteEntry, ResolveRequest, ResolveResponse,
};
use reqwest::{header, Client};
use std::sync::Arc;
use tokio::sync::RwLock;

#[derive(Debug, Clone)]
pub struct ExternalPluginConfig {
    pub provider_id: String, // e.g. "uc" | "123" | "139" | "xunlei" | "guangya"
    pub account_id: String,
    pub endpoint_url: String, // e.g. "http://127.0.0.1:19850"
    pub bearer_token: String, // per-session loopback auth token
    pub credential: String,
}

pub struct ExternalPluginProvider {
    provider_id: String,
    account_id: String,
    endpoint_url: String,
    bearer_token: String,
    credential: Arc<RwLock<String>>,
    http: Client,
}

impl ExternalPluginProvider {
    pub fn new(cfg: ExternalPluginConfig) -> Result<Self> {
        let http = Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()?;
        Ok(Self {
            provider_id: cfg.provider_id,
            account_id: cfg.account_id,
            endpoint_url: cfg.endpoint_url.trim_end_matches('/').to_string(),
            bearer_token: cfg.bearer_token,
            credential: Arc::new(RwLock::new(cfg.credential)),
            http,
        })
    }

    pub async fn probe_plugin_health(&self) -> Result<HealthResponse> {
        let url = format!("{}/provider/health", self.endpoint_url);
        let resp = self
            .http
            .get(&url)
            .header(header::AUTHORIZATION, format!("Bearer {}", self.bearer_token))
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(CloudError::ExternalPlugin(format!(
                "plugin health check failed: HTTP {}",
                resp.status()
            )));
        }
        Ok(resp.json::<HealthResponse>().await?)
    }

    pub async fn credential(&self) -> String {
        self.credential.read().await.clone()
    }

    async fn maybe_update_credential(&self, updated: Option<String>) {
        if let Some(new_cred) = updated {
            if !new_cred.is_empty() {
                *self.credential.write().await = new_cred;
            }
        }
    }
}

#[async_trait]
impl StorageProvider for ExternalPluginProvider {
    fn provider_id(&self) -> &str {
        &self.provider_id
    }

    fn account_id(&self) -> &str {
        &self.account_id
    }

    async fn list_dir(&self, node_id: &str) -> Result<Vec<RemoteEntry>> {
        let url = format!("{}/provider/list", self.endpoint_url);
        let payload = ListRequest {
            provider: self.provider_id.clone(),
            account_id: self.account_id.clone(),
            credential: self.credential().await,
            node_id: node_id.to_string(),
        };
        let resp = self
            .http
            .post(&url)
            .header(header::AUTHORIZATION, format!("Bearer {}", self.bearer_token))
            .json(&payload)
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(CloudError::ExternalPlugin(format!(
                "plugin /provider/list failed: HTTP {}",
                resp.status()
            )));
        }
        let body: ListResponse = resp.json().await?;
        self.maybe_update_credential(body.updated_credential).await;

        Ok(body
            .entries
            .into_iter()
            .map(|e| RemoteEntry {
                provider: e.provider,
                account_id: e.account_id,
                node_id: e.node_id,
                pick_code: e.pick_code,
                name: e.name,
                path: e.path,
                size: e.size,
                is_dir: e.is_dir,
                updated_at_ms: e.updated_at_ms,
                disc_type: None,
            })
            .collect())
    }

    async fn resolve_stream(
        &self,
        entry: &RemoteEntry,
        force_refresh: bool,
    ) -> Result<ResolvedStream> {
        let url = format!("{}/provider/resolve", self.endpoint_url);
        let payload = ResolveRequest {
            provider: self.provider_id.clone(),
            account_id: self.account_id.clone(),
            credential: self.credential().await,
            entry: PluginRemoteEntry {
                provider: entry.provider.clone(),
                account_id: entry.account_id.clone(),
                node_id: entry.node_id.clone(),
                pick_code: entry.pick_code.clone(),
                name: entry.name.clone(),
                path: entry.path.clone(),
                size: entry.size,
                is_dir: entry.is_dir,
                updated_at_ms: entry.updated_at_ms,
            },
            force_refresh,
        };
        let resp = self
            .http
            .post(&url)
            .header(header::AUTHORIZATION, format!("Bearer {}", self.bearer_token))
            .json(&payload)
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(CloudError::ExternalPlugin(format!(
                "plugin /provider/resolve failed: HTTP {}",
                resp.status()
            )));
        }
        let body: ResolveResponse = resp.json().await?;
        self.maybe_update_credential(body.updated_credential).await;

        Ok(ResolvedStream {
            url: body.url,
            headers: body.headers,
            content_length: body.content_length,
            expires_at_ms: body.expires_at_ms,
            is_hls: body.is_hls,
            fallback_variants: Vec::new(),
        })
    }

    async fn health_check(&self) -> Result<AccountStatus> {
        let url = format!("{}/provider/auth", self.endpoint_url);
        let payload = AuthRequest {
            provider: self.provider_id.clone(),
            account_id: self.account_id.clone(),
            action: AuthAction::CheckStatus {
                credential: self.credential().await,
            },
        };
        let resp = self
            .http
            .post(&url)
            .header(header::AUTHORIZATION, format!("Bearer {}", self.bearer_token))
            .json(&payload)
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(CloudError::ExternalPlugin(format!(
                "plugin /provider/auth failed: HTTP {}",
                resp.status()
            )));
        }
        let body: AuthResponse = resp.json().await?;
        self.maybe_update_credential(body.updated_credential).await;

        Ok(AccountStatus {
            provider: self.provider_id.clone(),
            account_id: self.account_id.clone(),
            nickname: body.nickname.unwrap_or_else(|| self.provider_id.clone()),
            member_type: "External Plugin".into(),
            total_bytes: body.total_bytes.unwrap_or(0),
            used_bytes: body.used_bytes.unwrap_or(0),
            valid: body.status == "ok",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        http::{HeaderMap, StatusCode},
        routing::{get, post},
        Json, Router,
    };
    use std::collections::BTreeMap;
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn external_plugin_four_endpoint_contract_works() {
        let token = "secret-session-token";
        let app = Router::new()
            .route(
                "/provider/health",
                get(move |headers: HeaderMap| async move {
                    assert_eq!(
                        headers.get(header::AUTHORIZATION).unwrap().to_str().unwrap(),
                        format!("Bearer {token}")
                    );
                    Json(HealthResponse {
                        protocol_version: provider_plugin_sdk::PROTOCOL_VERSION.into(),
                        plugin_name: "providers-extra".into(),
                        plugin_version: "0.1.0".into(),
                        license: "AGPL-3.0".into(),
                        providers: vec!["uc".into(), "123".into(), "139".into(), "xunlei".into()],
                    })
                }),
            )
            .route(
                "/provider/auth",
                post(|Json(_req): Json<AuthRequest>| async {
                    Json(AuthResponse {
                        status: "ok".into(),
                        message: "valid".into(),
                        nickname: Some("123User".into()),
                        updated_credential: Some("jwt_refreshed".into()),
                        qr_url: None,
                        session_token: None,
                        total_bytes: Some(2_000_000_000_000),
                        used_bytes: Some(500_000_000),
                    })
                }),
            )
            .route(
                "/provider/list",
                post(|Json(req): Json<ListRequest>| async move {
                    Json(ListResponse {
                        entries: vec![PluginRemoteEntry {
                            provider: req.provider,
                            account_id: req.account_id,
                            node_id: "f123".into(),
                            pick_code: None,
                            name: "Anime.S01E01.mkv".into(),
                            path: "/Anime/Anime.S01E01.mkv".into(),
                            size: 1_500_000_000,
                            is_dir: false,
                            updated_at_ms: 1700000000000,
                        }],
                        updated_credential: None,
                    })
                }),
            )
            .route(
                "/provider/resolve",
                post(|Json(_req): Json<ResolveRequest>| async {
                    let mut headers = BTreeMap::new();
                    headers.insert("User-Agent".into(), "123Pan/2.0".into());
                    (
                        StatusCode::OK,
                        Json(ResolveResponse {
                            url: "https://cdn.123pan.cn/anime.mkv".into(),
                            headers,
                            content_length: Some(1_500_000_000),
                            expires_at_ms: 9999999999999,
                            is_hls: false,
                            updated_credential: None,
                        }),
                    )
                }),
            );

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let adapter = ExternalPluginProvider::new(ExternalPluginConfig {
            provider_id: "123".into(),
            account_id: "acc123".into(),
            endpoint_url: format!("http://{addr}"),
            bearer_token: token.into(),
            credential: "jwt_initial".into(),
        })
        .unwrap();

        let health = adapter.probe_plugin_health().await.unwrap();
        assert_eq!(health.license, "AGPL-3.0");
        assert!(health.providers.contains(&"123".to_string()));

        let status = adapter.health_check().await.unwrap();
        assert!(status.valid);
        assert_eq!(adapter.credential().await, "jwt_refreshed");

        let files = adapter.list_dir("0").await.unwrap();
        assert_eq!(files.len(), 1);
        let stream = adapter.resolve_stream(&files[0], false).await.unwrap();
        assert_eq!(stream.url, "https://cdn.123pan.cn/anime.mkv");
    }
}
