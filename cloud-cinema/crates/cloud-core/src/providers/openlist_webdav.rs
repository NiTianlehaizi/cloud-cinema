//! Unified OpenList HTTP API + Standard WebDAV Provider (MIT).
//!
//! Pure metadata directory scanning: ZERO `ffprobe` and ZERO video stream reads
//! during library scan — matching direct cloud scraping speed without triggering rate limits.

use crate::error::{CloudError, Result};
use crate::models::{now_ms, AccountStatus, DiscType, RemoteEntry, ResolvedStream};
use crate::providers::StorageProvider;
use async_trait::async_trait;
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use quick_xml::events::Event;
use quick_xml::Reader;
use reqwest::{header, Client, Method};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use tokio::sync::RwLock;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteFsMode {
    OpenListApi,
    WebDav,
}

#[derive(Debug, Clone)]
pub struct OpenListWebDavConfig {
    pub account_id: String,
    pub mode: RemoteFsMode,
    pub base_url: String,
    pub username: Option<String>,
    pub password: Option<String>,
    pub bearer_token: Option<String>,
}

pub struct OpenListWebDavProvider {
    cfg: OpenListWebDavConfig,
    http: Client,
    cached_openlist_token: RwLock<Option<String>>,
}

impl OpenListWebDavProvider {
    pub fn new(cfg: OpenListWebDavConfig) -> Result<Self> {
        let http = Client::builder()
            .gzip(true)
            .deflate(true)
            .timeout(std::time::Duration::from_secs(30))
            .build()?;
        let initial_token = cfg
            .bearer_token
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        Ok(Self {
            cfg,
            http,
            cached_openlist_token: RwLock::new(initial_token),
        })
    }

    fn auth_header_value(&self) -> Option<String> {
        if let Some(tok) = &self.cfg.bearer_token {
            if !tok.trim().is_empty() {
                return Some(tok.trim().to_string());
            }
        }
        if let Some(user) = &self.cfg.username {
            if !user.trim().is_empty() {
                let pass = self.cfg.password.as_deref().unwrap_or("");
                return Some(format!("Basic {}", B64.encode(format!("{user}:{pass}"))));
            }
        }
        None
    }

    /// Resolves an OpenList API JWT token: uses explicit `bearer_token` if set,
    /// otherwise exchanges `username` + `password` via `POST /api/auth/login`.
    async fn openlist_auth_token(&self, force_refresh: bool) -> Result<Option<String>> {
        if !force_refresh {
            if let Some(tok) = self.cached_openlist_token.read().await.clone() {
                return Ok(Some(tok));
            }
        }
        if let Some(tok) = self
            .cfg
            .bearer_token
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return Ok(Some(tok.to_string()));
        }
        let Some(user) = self
            .cfg
            .username
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return Ok(None);
        };
        let pass = self.cfg.password.as_deref().unwrap_or("");
        let login_url = format!(
            "{}/api/auth/login",
            self.cfg.base_url.trim_end_matches('/')
        );
        let resp = self
            .http
            .post(&login_url)
            .json(&json!({
                "username": user,
                "password": pass
            }))
            .send()
            .await?;
        let json: Value = resp.json().await?;
        let code = json.get("code").and_then(|v| v.as_i64()).unwrap_or(200);
        if code != 200 {
            return Err(CloudError::AuthExpired(
                json.get("message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("OpenList login failed")
                    .into(),
            ));
        }
        let token = json
            .pointer("/data/token")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| CloudError::AuthExpired("OpenList login returned empty token".into()))?
            .to_string();
        *self.cached_openlist_token.write().await = Some(token.clone());
        Ok(Some(token))
    }

    fn detect_disc_type(name: &str, is_dir: bool) -> Option<DiscType> {
        let lower = name.to_ascii_lowercase();
        if !is_dir && lower.ends_with(".iso") {
            Some(DiscType::Iso)
        } else if is_dir && lower == "bdmv" {
            Some(DiscType::Bdmv)
        } else if !is_dir && (lower.contains("remux") || lower.ends_with(".m2ts")) {
            Some(DiscType::Remux)
        } else {
            None
        }
    }

    async fn list_openlist(&self, path: &str) -> Result<Vec<RemoteEntry>> {
        let norm_path = if path.is_empty() || path == "0" { "/" } else { path };
        let url = format!("{}/api/fs/list", self.cfg.base_url.trim_end_matches('/'));

        let mut json = Value::Null;
        for attempt in 0..2 {
            let mut req = self.http.post(&url).json(&json!({
                "path": norm_path,
                "password": "",
                "page": 1,
                "per_page": 0,
                "refresh": false
            }));
            if let Some(tok) = self.openlist_auth_token(attempt > 0).await? {
                req = req.header(header::AUTHORIZATION, tok);
            }
            let resp = req.send().await?;
            json = resp.json().await?;
            let code = json.get("code").and_then(|v| v.as_i64()).unwrap_or(200);
            if code == 401 && attempt == 0 && self.cfg.username.is_some() {
                *self.cached_openlist_token.write().await = None;
                continue;
            }
            if code != 200 {
                return Err(CloudError::Upstream {
                    code,
                    message: json
                        .get("message")
                        .and_then(|v| v.as_str())
                        .unwrap_or("OpenList list error")
                        .into(),
                });
            }
            break;
        }
        let mut out = Vec::new();
        if let Some(arr) = json.pointer("/data/content").and_then(|v| v.as_array()) {
            for item in arr {
                let name = item.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
                if name.is_empty() {
                    continue;
                }
                let is_dir = item.get("is_dir").and_then(|v| v.as_bool()).unwrap_or(false);
                let size = item.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
                let full_path = if norm_path == "/" {
                    format!("/{name}")
                } else {
                    format!("{}/{name}", norm_path.trim_end_matches('/'))
                };
                out.push(RemoteEntry {
                    provider: "openlist".into(),
                    account_id: self.cfg.account_id.clone(),
                    node_id: full_path.clone(),
                    pick_code: None,
                    disc_type: Self::detect_disc_type(&name, is_dir),
                    name,
                    path: full_path,
                    size,
                    is_dir,
                    updated_at_ms: 0,
                });
            }
        }
        Ok(out)
    }

    async fn resolve_openlist(&self, entry: &RemoteEntry) -> Result<ResolvedStream> {
        let url = format!("{}/api/fs/get", self.cfg.base_url.trim_end_matches('/'));
        let mut json = Value::Null;
        for attempt in 0..2 {
            let mut req = self.http.post(&url).json(&json!({
                "path": entry.path,
                "password": ""
            }));
            if let Some(tok) = self.openlist_auth_token(attempt > 0).await? {
                req = req.header(header::AUTHORIZATION, tok);
            }
            let resp = req.send().await?;
            json = resp.json().await?;
            let code = json.get("code").and_then(|v| v.as_i64()).unwrap_or(200);
            if code == 401 && attempt == 0 && self.cfg.username.is_some() {
                *self.cached_openlist_token.write().await = None;
                continue;
            }
            if code != 200 {
                return Err(CloudError::Upstream {
                    code,
                    message: json
                        .get("message")
                        .and_then(|v| v.as_str())
                        .unwrap_or("OpenList get error")
                        .into(),
                });
            }
            break;
        }
        let raw_url = json
            .pointer("/data/raw_url")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| CloudError::NotFound("OpenList raw_url missing".into()))?
            .to_string();
        let size = json.pointer("/data/size").and_then(|v| v.as_u64());
        let mut headers = BTreeMap::new();
        if let Some(hdrs) = json.pointer("/data/header").and_then(|v| v.as_object()) {
            for (k, v) in hdrs {
                if let Some(s) = v.as_str() {
                    headers.insert(k.clone(), s.to_string());
                }
            }
        }
        Ok(ResolvedStream {
            url: raw_url,
            headers,
            content_length: size.or(if entry.size > 0 { Some(entry.size) } else { None }),
            expires_at_ms: now_ms() + 10 * 60 * 1000,
            is_hls: false,
            fallback_variants: Vec::new(),
        })
    }

    async fn list_webdav(&self, path: &str) -> Result<Vec<RemoteEntry>> {
        let base = self.cfg.base_url.trim_end_matches('/');
        let rel = path.trim_start_matches('/');
        let url = if rel.is_empty() {
            format!("{base}/")
        } else {
            format!("{base}/{rel}")
        };
        let propfind = Method::from_bytes(b"PROPFIND")
            .map_err(|e| CloudError::InvalidArgument(e.to_string()))?;
        let mut req = self
            .http
            .request(propfind, &url)
            .header("Depth", "1")
            .header(header::CONTENT_TYPE, "application/xml; charset=utf-8")
            .body(r#"<?xml version="1.0" encoding="utf-8"?><D:propfind xmlns:D="DAV:"><D:prop><D:displayname/><D:getcontentlength/><D:resourcetype/></D:prop></D:propfind>"#);
        if let Some(auth) = self.auth_header_value() {
            req = req.header(header::AUTHORIZATION, auth);
        }
        let resp = req.send().await?;
        if !resp.status().is_success() && resp.status().as_u16() != 207 {
            return Err(CloudError::Upstream {
                code: resp.status().as_u16() as i64,
                message: format!("WebDAV PROPFIND failed: {}", resp.status()),
            });
        }
        let xml = resp.text().await?;
        Self::parse_webdav_multistatus(&xml, path, &self.cfg.account_id)
    }

    /// Parses standard RFC 4918 WebDAV `207 Multi-Status` XML without hitting any file streams.
    pub fn parse_webdav_multistatus(
        xml: &str,
        requested_path: &str,
        account_id: &str,
    ) -> Result<Vec<RemoteEntry>> {
        let mut reader = Reader::from_str(xml);
        reader.config_mut().trim_text(true);
        let mut buf = Vec::new();

        let mut entries = Vec::new();
        let mut in_response = false;
        let mut current_tag = String::new();
        let mut href = String::new();
        let mut displayname = String::new();
        let mut size = 0u64;
        let mut is_dir = false;

        let req_norm = requested_path.trim_matches('/');

        loop {
            match reader.read_event_into(&mut buf) {
                Ok(Event::Start(e)) => {
                    let local = String::from_utf8_lossy(e.local_name().as_ref()).to_ascii_lowercase();
                    if local == "response" {
                        in_response = true;
                        href.clear();
                        displayname.clear();
                        size = 0;
                        is_dir = false;
                    } else if in_response {
                        if local == "collection" {
                            is_dir = true;
                        }
                        current_tag = local;
                    }
                }
                Ok(Event::Empty(e)) => {
                    if in_response {
                        let local = String::from_utf8_lossy(e.local_name().as_ref()).to_ascii_lowercase();
                        if local == "collection" {
                            is_dir = true;
                        }
                    }
                }
                Ok(Event::Text(t)) => {
                    if in_response {
                        let text = t.unescape().unwrap_or_default().to_string();
                        match current_tag.as_str() {
                            "href" => href.push_str(&text),
                            "displayname" => displayname.push_str(&text),
                            "getcontentlength" => {
                                if let Ok(n) = text.trim().parse::<u64>() {
                                    size = n;
                                }
                            }
                            _ => {}
                        }
                    }
                }
                Ok(Event::End(e)) => {
                    let local = String::from_utf8_lossy(e.local_name().as_ref()).to_ascii_lowercase();
                    if local == "response" && in_response {
                        in_response = false;
                        let decoded_href = urlencoding::decode(&href)
                            .map(|c| c.into_owned())
                            .unwrap_or_else(|_| href.clone());
                        let clean_href = decoded_href.trim_end_matches('/');
                        let href_norm = clean_href.trim_start_matches('/');
                        // Skip self entry
                        if href_norm == req_norm || href_norm.is_empty() && req_norm.is_empty() {
                            continue;
                        }
                        let name = if !displayname.is_empty() {
                            displayname.clone()
                        } else {
                            clean_href
                                .rsplit('/')
                                .next()
                                .unwrap_or("")
                                .to_string()
                        };
                        if name.is_empty() {
                            continue;
                        }
                        let full_path = format!("/{href_norm}");
                        entries.push(RemoteEntry {
                            provider: "webdav".into(),
                            account_id: account_id.to_string(),
                            node_id: full_path.clone(),
                            pick_code: None,
                            disc_type: Self::detect_disc_type(&name, is_dir),
                            name,
                            path: full_path,
                            size,
                            is_dir,
                            updated_at_ms: 0,
                        });
                    }
                    current_tag.clear();
                }
                Ok(Event::Eof) => break,
                Err(e) => return Err(CloudError::Xml(format!("WebDAV XML parse error: {e}"))),
                _ => {}
            }
            buf.clear();
        }
        Ok(entries)
    }
}

#[async_trait]
impl StorageProvider for OpenListWebDavProvider {
    fn provider_id(&self) -> &str {
        match self.cfg.mode {
            RemoteFsMode::OpenListApi => "openlist",
            RemoteFsMode::WebDav => "webdav",
        }
    }

    fn account_id(&self) -> &str {
        &self.cfg.account_id
    }

    async fn list_dir(&self, node_id: &str) -> Result<Vec<RemoteEntry>> {
        match self.cfg.mode {
            RemoteFsMode::OpenListApi => self.list_openlist(node_id).await,
            RemoteFsMode::WebDav => self.list_webdav(node_id).await,
        }
    }

    async fn resolve_stream(
        &self,
        entry: &RemoteEntry,
        _force_refresh: bool,
    ) -> Result<ResolvedStream> {
        match self.cfg.mode {
            RemoteFsMode::OpenListApi => self.resolve_openlist(entry).await,
            RemoteFsMode::WebDav => {
                let base = self.cfg.base_url.trim_end_matches('/');
                let encoded_path = entry
                    .path
                    .split('/')
                    .map(|seg| urlencoding::encode(seg).into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                let mut headers = BTreeMap::new();
                if let Some(auth) = self.auth_header_value() {
                    headers.insert("Authorization".into(), auth);
                }
                Ok(ResolvedStream {
                    url: format!("{base}{encoded_path}"),
                    headers,
                    content_length: if entry.size > 0 { Some(entry.size) } else { None },
                    expires_at_ms: now_ms() + 30 * 60 * 1000,
                    is_hls: false,
                    fallback_variants: Vec::new(),
                })
            }
        }
    }

    async fn health_check(&self) -> Result<AccountStatus> {
        let _ = self.list_dir("/").await?;
        Ok(AccountStatus {
            provider: self.provider_id().to_string(),
            account_id: self.cfg.account_id.clone(),
            nickname: self.cfg.base_url.clone(),
            member_type: match self.cfg.mode {
                RemoteFsMode::OpenListApi => "OpenList API".into(),
                RemoteFsMode::WebDav => "WebDAV".into(),
            },
            total_bytes: 0,
            used_bytes: 0,
            valid: true,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{routing::post, Json, Router};
    use tokio::net::TcpListener;

    #[test]
    fn webdav_propfind_xml_parses_directories_and_videos() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
        <D:multistatus xmlns:D="DAV:">
          <D:response>
            <D:href>/Shows/</D:href>
            <D:propstat><D:prop><D:resourcetype><D:collection/></D:resourcetype></D:prop></D:propstat>
          </D:response>
          <D:response>
            <D:href>/Shows/Breaking%20Bad%20S01E01.4K.REMUX.mkv</D:href>
            <D:propstat><D:prop>
              <D:displayname>Breaking Bad S01E01.4K.REMUX.mkv</D:displayname>
              <D:getcontentlength>18500000000</D:getcontentlength>
              <D:resourcetype/>
            </D:prop></D:propstat>
          </D:response>
          <D:response>
            <D:href>/Shows/BDMV/</D:href>
            <D:propstat><D:prop>
              <D:displayname>BDMV</D:displayname>
              <D:resourcetype><D:collection/></D:resourcetype>
            </D:prop></D:propstat>
          </D:response>
        </D:multistatus>"#;

        let list = OpenListWebDavProvider::parse_webdav_multistatus(xml, "/Shows", "dav1").unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "Breaking Bad S01E01.4K.REMUX.mkv");
        assert_eq!(list[0].size, 18500000000);
        assert_eq!(list[0].disc_type, Some(DiscType::Remux));
        assert!(list[1].is_dir);
        assert_eq!(list[1].disc_type, Some(DiscType::Bdmv));
    }

    #[tokio::test]
    async fn openlist_api_list_and_resolve() {
        let app = Router::new()
            .route(
                "/api/fs/list",
                post(|| async {
                    Json(json!({
                        "code": 200,
                        "data": {
                            "content": [
                                { "name": "Dune.2021.2160p.REMUX.mkv", "size": 65000000000u64, "is_dir": false }
                            ]
                        }
                    }))
                }),
            )
            .route(
                "/api/fs/get",
                post(|| async {
                    Json(json!({
                        "code": 200,
                        "data": {
                            "raw_url": "https://cdn.example.com/dune.mkv",
                            "size": 65000000000u64,
                            "header": { "Referer": "https://pan.quark.cn/" }
                        }
                    }))
                }),
            );

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let provider = OpenListWebDavProvider::new(OpenListWebDavConfig {
            account_id: "ol1".into(),
            mode: RemoteFsMode::OpenListApi,
            base_url: format!("http://{addr}"),
            username: None,
            password: None,
            bearer_token: Some("tok".into()),
        })
        .unwrap();

        let entries = provider.list_dir("/Movies").await.unwrap();
        assert_eq!(entries.len(), 1);
        let stream = provider.resolve_stream(&entries[0], false).await.unwrap();
        assert_eq!(stream.url, "https://cdn.example.com/dune.mkv");
        assert_eq!(stream.headers.get("Referer").unwrap(), "https://pan.quark.cn/");
    }

    #[tokio::test]
    async fn openlist_api_auto_login_with_username_password() {
        use axum::http::HeaderMap;
        let app = Router::new()
            .route(
                "/api/auth/login",
                post(|Json(body): Json<Value>| async move {
                    if body["username"] == "admin" && body["password"] == "secret" {
                        Json(json!({ "code": 200, "data": { "token": "jwt-demo-token" } }))
                    } else {
                        Json(json!({ "code": 400, "message": "bad credentials" }))
                    }
                }),
            )
            .route(
                "/api/fs/list",
                post(|headers: HeaderMap| async move {
                    let auth = headers
                        .get(header::AUTHORIZATION)
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("");
                    if auth != "jwt-demo-token" {
                        return Json(json!({ "code": 401, "message": "unauthorized" }));
                    }
                    Json(json!({
                        "code": 200,
                        "data": {
                            "content": [
                                { "name": "无损音乐", "size": 0u64, "is_dir": true },
                                { "name": "Track01.flac", "size": 32000000u64, "is_dir": false }
                            ]
                        }
                    }))
                }),
            );

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let provider = OpenListWebDavProvider::new(OpenListWebDavConfig {
            account_id: "ol_login".into(),
            mode: RemoteFsMode::OpenListApi,
            base_url: format!("http://{addr}"),
            username: Some("admin".into()),
            password: Some("secret".into()),
            bearer_token: None,
        })
        .unwrap();

        let entries = provider.list_dir("/").await.unwrap();
        assert_eq!(entries.len(), 2);
        assert!(entries[0].is_dir);
        assert_eq!(entries[1].name, "Track01.flac");
    }
}
