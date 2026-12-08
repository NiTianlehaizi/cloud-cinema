//! Fused & optimized Quark Cloud Drive provider (MIT).
//!
//! Combines:
//! - Pure HTTP QR code login (no embedded Chromium needed)
//! - PC Client UA bypassing `23018` large-file restriction + `sys=win32&ve=3.23.2` params
//! - Proactive 90-minute `__puus` session refresh (`without_puus` + `/1/clouddrive/config`)
//! - `pageSize=50` + `fid` deduplication + zero-new-items early-stop pagination
//! - Strict anti-412 rule: never rewrite CDN host or send pre-download GET probes
//! - Per-account cookie isolation with automatic `Set-Cookie` merge

use crate::error::{CloudError, Result};
use crate::models::{
    now_ms, AccountStatus, DiscType, QrLoginSession, QrPollResult, QrPollState, RemoteEntry,
    ResolvedStream, StreamVariant,
};
use crate::providers::StorageProvider;
use async_trait::async_trait;
use reqwest::{header, Client, Method};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;
use tokio::sync::RwLock;

pub const QUARK_WEB_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
pub const QUARK_PC_CLIENT_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) quark-cloud-drive/3.12.1 Chrome/112.0.5615.165 Electron/24.1.3.8 Safari/537.36 Channel/pckk_other_ch";
pub const QUARK_REFERER: &str = "https://pan.quark.cn/";
pub const QUARK_ORIGIN: &str = "https://pan.quark.cn";
pub const QUARK_PUUS_REFRESH_INTERVAL_MS: i64 = 90 * 60 * 1000;
pub const QUARK_PAGE_SIZE: usize = 50;

#[derive(Debug, Clone)]
pub struct QuarkConfig {
    pub account_id: String,
    pub cookie: String,
    pub drive_api_base: String,
    pub pan_api_base: String,
    pub uop_api_base: String,
    pub pc_client_ua: String,
    pub prefer_original: bool,
}

impl QuarkConfig {
    pub fn new(account_id: impl Into<String>, cookie: impl Into<String>) -> Self {
        Self {
            account_id: account_id.into(),
            cookie: cookie.into(),
            drive_api_base: "https://drive-pc.quark.cn/1/clouddrive".into(),
            pan_api_base: "https://pan.quark.cn".into(),
            uop_api_base: "https://uop.quark.cn".into(),
            pc_client_ua: QUARK_PC_CLIENT_UA.into(),
            prefer_original: true,
        }
    }
}

pub struct QuarkProvider {
    account_id: String,
    drive_api_base: String,
    pan_api_base: String,
    uop_api_base: String,
    pc_client_ua: String,
    prefer_original: bool,
    cookie: Arc<RwLock<String>>,
    last_puus_refresh_ms: AtomicI64,
    http: Client,
    no_redirect_http: Client,
}

impl QuarkProvider {
    pub fn new(cfg: QuarkConfig) -> Result<Self> {
        let http = Client::builder()
            .gzip(true)
            .deflate(true)
            .timeout(std::time::Duration::from_secs(30))
            .build()?;
        let no_redirect_http = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(20))
            .build()?;

        Ok(Self {
            account_id: cfg.account_id,
            drive_api_base: cfg.drive_api_base.trim_end_matches('/').to_string(),
            pan_api_base: cfg.pan_api_base.trim_end_matches('/').to_string(),
            uop_api_base: cfg.uop_api_base.trim_end_matches('/').to_string(),
            pc_client_ua: cfg.pc_client_ua,
            prefer_original: cfg.prefer_original,
            cookie: Arc::new(RwLock::new(cfg.cookie.trim().to_string())),
            last_puus_refresh_ms: AtomicI64::new(now_ms()),
            http,
            no_redirect_http,
        })
    }

    pub async fn current_cookie(&self) -> String {
        self.cookie.read().await.clone()
    }

    pub async fn set_cookie(&self, new_cookie: String) {
        *self.cookie.write().await = new_cookie.trim().to_string();
        self.last_puus_refresh_ms.store(now_ms(), Ordering::SeqCst);
    }

    /// Remove `__puus` from a cookie string so Quark's `/config` endpoint re-issues a fresh one.
    pub fn without_puus(cookie: &str) -> String {
        cookie
            .split(';')
            .map(|s| s.trim())
            .filter(|s| !s.is_empty() && !s.starts_with("__puus="))
            .collect::<Vec<_>>()
            .join("; ")
    }

    /// Merge `Set-Cookie` headers into the account's existing cookie string (only updating non-deleted values).
    pub fn merge_set_cookies(original: &str, set_cookies: &[String]) -> String {
        let mut map = BTreeMap::<String, String>::new();
        for part in original.split(';') {
            let trimmed = part.trim();
            if let Some((k, v)) = trimmed.split_once('=') {
                let k = k.trim();
                let v = v.trim();
                if !k.is_empty() {
                    map.insert(k.to_string(), v.to_string());
                }
            }
        }
        for raw in set_cookies {
            let first = raw.split(';').next().unwrap_or("").trim();
            if let Some((k, v)) = first.split_once('=') {
                let k = k.trim();
                let v = v.trim();
                if !k.is_empty() && !v.is_empty() && v != "deleted" {
                    map.insert(k.to_string(), v.to_string());
                }
            }
        }
        map.into_iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("; ")
    }

    fn extract_set_cookies(headers: &header::HeaderMap) -> Vec<String> {
        headers
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok().map(|s| s.to_string()))
            .collect()
    }

    async fn absorb_set_cookies(&self, headers: &header::HeaderMap) {
        let sc = Self::extract_set_cookies(headers);
        if sc.is_empty() {
            return;
        }
        let mut guard = self.cookie.write().await;
        let merged = Self::merge_set_cookies(&guard, &sc);
        if merged != *guard {
            *guard = merged;
        }
    }

    /// Proactively refreshes `__puus` if >= 90 minutes have elapsed (or when `force == true`).
    pub async fn refresh_puus_if_needed(&self, force: bool) -> Result<()> {
        let elapsed = now_ms() - self.last_puus_refresh_ms.load(Ordering::SeqCst);
        if !force && elapsed < QUARK_PUUS_REFRESH_INTERVAL_MS {
            return Ok(());
        }
        let current = self.current_cookie().await;
        if current.is_empty() {
            return Ok(());
        }
        let stripped = Self::without_puus(&current);
        let url = format!("{}/config?pr=ucpro&fr=pc", self.drive_api_base);
        let resp = self
            .http
            .get(&url)
            .header(header::USER_AGENT, &self.pc_client_ua)
            .header(header::REFERER, QUARK_REFERER)
            .header(header::COOKIE, stripped)
            .send()
            .await?;
        self.absorb_set_cookies(resp.headers()).await;
        self.last_puus_refresh_ms.store(now_ms(), Ordering::SeqCst);
        Ok(())
    }

    async fn request_json(
        &self,
        method: Method,
        url: &str,
        body: Option<Value>,
        ua_override: Option<&str>,
    ) -> Result<Value> {
        let cookie = self.current_cookie().await;
        let ua = ua_override.unwrap_or(&self.pc_client_ua);
        let mut req = self
            .http
            .request(method, url)
            .header(header::ACCEPT, "application/json, text/plain, */*")
            .header(header::REFERER, QUARK_REFERER)
            .header(header::ORIGIN, QUARK_ORIGIN)
            .header(header::USER_AGENT, ua);
        if !cookie.is_empty() {
            req = req.header(header::COOKIE, cookie);
        }
        if let Some(b) = body {
            req = req.json(&b);
        }

        let resp = req.send().await?;
        let status = resp.status();
        self.absorb_set_cookies(resp.headers()).await;
        let text = resp.text().await?;
        let json: Value = serde_json::from_str(&text).map_err(|_| CloudError::Upstream {
            code: status.as_u16() as i64,
            message: format!("Quark non-JSON response (HTTP {})", status.as_u16()),
        })?;

        let code = json.get("code").and_then(|v| v.as_i64()).unwrap_or(0);
        if status.as_u16() == 401 || matches!(code, 31001 | 20002 | 31023) {
            let msg = json
                .get("message")
                .or_else(|| json.get("msg"))
                .and_then(|v| v.as_str())
                .unwrap_or("Quark session expired")
                .to_string();
            return Err(CloudError::AuthExpired(msg));
        }

        let success_false = json
            .get("success")
            .and_then(|v| v.as_bool())
            .map(|b| !b)
            .unwrap_or(false);
        let http_err = status.as_u16() >= 400;
        let code_err = json.get("code").map(|v| !v.is_null() && code != 0).unwrap_or(false);
        if http_err || success_false || code_err {
            let msg = json
                .get("message")
                .or_else(|| json.get("msg"))
                .and_then(|v| v.as_str())
                .unwrap_or("Quark API error")
                .to_string();
            return Err(CloudError::Upstream { code, message: msg });
        }

        Ok(json)
    }

    /// Pure HTTP QR code login step 1 (from QuarkBox MIT flow).
    pub async fn start_qr_login(&self) -> Result<QrLoginSession> {
        let req_id = uuid::Uuid::new_v4().to_string();
        let url = format!(
            "{}/cas/ajax/getTokenForQrcodeLogin?client_id=532&v=1.2&request_id={}",
            self.uop_api_base,
            urlencoding::encode(&req_id)
        );
        let resp = self
            .http
            .get(&url)
            .header(header::USER_AGENT, QUARK_WEB_UA)
            .header(header::REFERER, QUARK_REFERER)
            .send()
            .await?;
        let json: Value = resp.json().await?;
        let status = json.get("status").and_then(|v| v.as_i64()).unwrap_or(0);
        if status != 2000000 {
            return Err(CloudError::Upstream {
                code: status,
                message: json
                    .get("message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Failed to acquire Quark QR token")
                    .to_string(),
            });
        }
        let token = json
            .pointer("/data/members/token")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| CloudError::Upstream {
                code: -1,
                message: "Missing Quark QR token".into(),
            })?
            .to_string();
        let qr_url = format!(
            "https://su.quark.cn/4_eMHBJ?token={}&client_id=532&ssb=weblogin&uc_param_str=&uc_biz_str={}",
            urlencoding::encode(&token),
            urlencoding::encode("S:custom|OPT:SAREA@0|OPT:IMMERSIVE@1|OPT:BACK_BTN_STYLE@0")
        );
        Ok(QrLoginSession {
            provider: "quark".into(),
            session_token: token,
            qr_url,
            extra: BTreeMap::new(),
            expires_at_ms: now_ms() + 5 * 60 * 1000,
        })
    }

    /// Pure HTTP QR code login step 2: poll & exchange `service_ticket` for `__puus`/`__pus` cookies.
    pub async fn poll_qr_login(&self, session_token: &str) -> Result<QrPollResult> {
        let req_id = uuid::Uuid::new_v4().to_string();
        let url = format!(
            "{}/cas/ajax/getServiceTicketByQrcodeToken?client_id=532&v=1.2&token={}&request_id={}",
            self.uop_api_base,
            urlencoding::encode(session_token),
            urlencoding::encode(&req_id)
        );
        let resp = self
            .http
            .get(&url)
            .header(header::USER_AGENT, QUARK_WEB_UA)
            .header(header::REFERER, QUARK_REFERER)
            .send()
            .await?;
        let json: Value = resp.json().await?;
        let status = json.get("status").and_then(|v| v.as_i64()).unwrap_or(0);
        let ticket = json
            .pointer("/data/members/service_ticket")
            .and_then(|v| v.as_str())
            .unwrap_or("");

        if status == 2000000 && !ticket.is_empty() {
            let cookie = self.exchange_ticket(ticket).await?;
            if !cookie.contains("__puus=") && !cookie.contains("__pus=") {
                return Ok(QrPollResult {
                    state: QrPollState::Failed,
                    message: "Ticket exchanged but missing __puus/__pus".into(),
                    credential: None,
                });
            }
            self.set_cookie(cookie.clone()).await;
            return Ok(QrPollResult {
                state: QrPollState::Success,
                message: "Quark QR login succeeded".into(),
                credential: Some(cookie),
            });
        }
        if status == 50004001 {
            return Ok(QrPollResult {
                state: QrPollState::Waiting,
                message: "Waiting for QR confirmation".into(),
                credential: None,
            });
        }
        if matches!(status, 50004002 | 50004003 | 50004004) {
            return Ok(QrPollResult {
                state: QrPollState::Expired,
                message: "QR code expired".into(),
                credential: None,
            });
        }
        Ok(QrPollResult {
            state: QrPollState::Waiting,
            message: json
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("Waiting for scan")
                .to_string(),
            credential: None,
        })
    }

    async fn exchange_ticket(&self, ticket: &str) -> Result<String> {
        let mut cookie = String::new();
        let mut url = format!(
            "{}/account/info?st={}&lw=scan",
            self.pan_api_base,
            urlencoding::encode(ticket)
        );
        for _ in 0..6 {
            let mut req = self
                .no_redirect_http
                .get(&url)
                .header(header::USER_AGENT, QUARK_WEB_UA)
                .header(header::REFERER, QUARK_REFERER);
            if !cookie.is_empty() {
                req = req.header(header::COOKIE, &cookie);
            }
            let resp = req.send().await?;
            let sc = Self::extract_set_cookies(resp.headers());
            if !sc.is_empty() {
                cookie = Self::merge_set_cookies(&cookie, &sc);
            }
            if resp.status().is_redirection() {
                if let Some(loc) = resp.headers().get(header::LOCATION).and_then(|v| v.to_str().ok()) {
                    if let Ok(base) = url::Url::parse(&url) {
                        if let Ok(next) = base.join(loc) {
                            url = next.to_string();
                            continue;
                        }
                    }
                }
            }
            break;
        }
        Ok(cookie)
    }

    async fn fetch_raw_download_url(&self, fid: &str) -> Result<(String, Option<u64>)> {
        let url = format!(
            "{}/file/download?pr=ucpro&fr=pc&sys=win32&ve=3.23.2",
            self.drive_api_base
        );
        let body = json!({ "fids": [fid] });
        let json = self
            .request_json(Method::POST, &url, Some(body), Some(&self.pc_client_ua))
            .await?;
        let first = json
            .get("data")
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.first())
            .ok_or_else(|| CloudError::NotFound(format!("Quark download_url missing for fid={fid}")))?;
        let dl_url = first
            .get("download_url")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| CloudError::NotFound(format!("Empty Quark download_url for fid={fid}")))?
            .to_string();
        let size = first.get("size").and_then(|v| v.as_u64());
        // Anti-412 rule (from YunX QuarkCdn.kt): NEVER rewrite CDN host or pre-probe!
        Ok((dl_url, size))
    }

    async fn fetch_transcode_variants(&self, fid: &str) -> Result<Vec<StreamVariant>> {
        let url = format!("{}/file/v2/play?pr=ucpro&fr=pc", self.drive_api_base);
        let body = json!({
            "fid": fid,
            "resolutions": "low,normal,high,super,2k,4k",
            "supports": "fmp4,m3u8"
        });
        let json = self
            .request_json(Method::POST, &url, Some(body), Some(QUARK_WEB_UA))
            .await?;
        let cookie = self.current_cookie().await;
        let mut variants = Vec::new();
        if let Some(arr) = json.pointer("/data/video_list").and_then(|v| v.as_array()) {
            for item in arr {
                if let Some(vi) = item.get("video_info") {
                    if let Some(u) = vi.get("url").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                        let mut headers = BTreeMap::new();
                        headers.insert("User-Agent".into(), QUARK_WEB_UA.into());
                        headers.insert("Referer".into(), QUARK_REFERER.into());
                        if !cookie.is_empty() {
                            headers.insert("Cookie".into(), cookie.clone());
                        }
                        variants.push(StreamVariant {
                            resolution: item
                                .get("resolution")
                                .and_then(|v| v.as_str())
                                .unwrap_or("high")
                                .to_string(),
                            url: u.to_string(),
                            format: vi
                                .get("format")
                                .and_then(|v| v.as_str())
                                .unwrap_or("m3u8")
                                .to_string(),
                            headers,
                            width: vi.get("width").and_then(|v| v.as_u64()).map(|n| n as u32),
                            height: vi.get("height").and_then(|v| v.as_u64()).map(|n| n as u32),
                            bitrate: vi.get("bitrate").and_then(|v| v.as_u64()),
                        });
                    }
                }
            }
        }
        Ok(variants)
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
}

#[async_trait]
impl StorageProvider for QuarkProvider {
    fn provider_id(&self) -> &str {
        "quark"
    }

    fn account_id(&self) -> &str {
        &self.account_id
    }

    /// Paginates `/file/sort` using `pageSize=50` + `fid` deduplication + zero-new-items early stop.
    async fn list_dir(&self, node_id: &str) -> Result<Vec<RemoteEntry>> {
        self.refresh_puus_if_needed(false).await?;
        let pdir = if node_id.is_empty() { "0" } else { node_id };
        let mut results = Vec::new();
        let mut seen = HashSet::<String>::new();

        for page in 1..=200usize {
            let url = format!(
                "{}/file/sort?pr=ucpro&fr=pc&uc_param_str=&pdir_fid={}&_page={}&_size={}&_fetch_total=1&_fetch_sub_dirs=0&_sort=file_type:asc,file_name:asc&fetch_all_file=1&fetch_risk_file_name=1",
                self.drive_api_base,
                urlencoding::encode(pdir),
                page,
                QUARK_PAGE_SIZE
            );
            let json = self
                .request_json(Method::GET, &url, None, Some(&self.pc_client_ua))
                .await?;
            let list = json
                .pointer("/data/list")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            if list.is_empty() {
                break;
            }
            let total = json
                .pointer("/metadata/_total")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as usize;

            let mut added_this_page = 0usize;
            for item in &list {
                let fid = item
                    .get("fid")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let name = item
                    .get("file_name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                if name.is_empty() {
                    continue;
                }
                let dedup_key = if fid.is_empty() {
                    format!("{pdir}/{name}")
                } else {
                    fid.clone()
                };
                if !seen.insert(dedup_key) {
                    continue;
                }
                let is_dir = item
                    .get("dir")
                    .and_then(|v| v.as_bool())
                    .unwrap_or_else(|| !item.get("file").and_then(|v| v.as_bool()).unwrap_or(true));
                let size = item.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
                let updated = item
                    .get("updated_at")
                    .or_else(|| item.get("l_updated_at"))
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0);

                results.push(RemoteEntry {
                    provider: "quark".into(),
                    account_id: self.account_id.clone(),
                    node_id: fid,
                    pick_code: None,
                    disc_type: Self::detect_disc_type(&name, is_dir),
                    path: format!("/{name}"),
                    name,
                    size,
                    is_dir,
                    updated_at_ms: updated,
                });
                added_this_page += 1;
            }

            if added_this_page == 0 || (total > 0 && results.len() >= total) || list.len() < QUARK_PAGE_SIZE {
                break;
            }
        }
        Ok(results)
    }

    async fn resolve_stream(
        &self,
        entry: &RemoteEntry,
        force_refresh: bool,
    ) -> Result<ResolvedStream> {
        self.refresh_puus_if_needed(force_refresh).await?;
        let mut fallback_variants = Vec::new();
        let raw_attempt = self.fetch_raw_download_url(&entry.node_id).await;

        if self.prefer_original {
            if let Ok((dl_url, size)) = raw_attempt {
                let cookie = self.current_cookie().await;
                let mut headers = BTreeMap::new();
                headers.insert("User-Agent".into(), self.pc_client_ua.clone());
                headers.insert("Referer".into(), QUARK_REFERER.into());
                headers.insert("Origin".into(), QUARK_ORIGIN.into());
                if !cookie.is_empty() {
                    headers.insert("Cookie".into(), cookie);
                }
                return Ok(ResolvedStream {
                    url: dl_url,
                    headers,
                    content_length: size.or(if entry.size > 0 { Some(entry.size) } else { None }),
                    expires_at_ms: now_ms() + 10 * 60 * 1000,
                    is_hls: false,
                    fallback_variants,
                });
            }
        }

        // Fallback to cloud transcode HLS/fMP4 if raw direct link failed or user disabled original
        if let Ok(transcodes) = self.fetch_transcode_variants(&entry.node_id).await {
            fallback_variants = transcodes;
        }
        if let Some(best) = fallback_variants.first().cloned() {
            return Ok(ResolvedStream {
                url: best.url,
                headers: best.headers,
                content_length: None,
                expires_at_ms: now_ms() + 7 * 60 * 1000,
                is_hls: best.format == "m3u8",
                fallback_variants,
            });
        }

        Err(raw_attempt
            .err()
            .unwrap_or_else(|| CloudError::NotFound("No Quark playable stream available".into())))
    }

    async fn health_check(&self) -> Result<AccountStatus> {
        let url = format!("{}/account/info?fr=pc&platform=pc", self.pan_api_base);
        let json = self
            .request_json(Method::GET, &url, None, Some(QUARK_WEB_UA))
            .await?;
        let data = json.get("data").ok_or_else(|| {
            CloudError::AuthExpired("Quark account info missing data field".into())
        })?;
        let nickname = data
            .get("nickname")
            .or_else(|| data.get("nick_name"))
            .and_then(|v| v.as_str())
            .unwrap_or("Quark User")
            .to_string();

        let (mut total, mut used, mut member_type) = (0u64, 0u64, String::new());
        let mem_url = format!("{}/member?pr=ucpro&fr=pc", self.drive_api_base);
        if let Ok(mjson) = self
            .request_json(Method::GET, &mem_url, None, Some(&self.pc_client_ua))
            .await
        {
            if let Some(md) = mjson.get("data") {
                total = md.get("total_capacity").and_then(|v| v.as_u64()).unwrap_or(0);
                used = md.get("use_capacity").and_then(|v| v.as_u64()).unwrap_or(0);
                member_type = md
                    .get("member_type")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
            }
        }
        Ok(AccountStatus {
            provider: "quark".into(),
            account_id: self.account_id.clone(),
            nickname,
            member_type,
            total_bytes: total,
            used_bytes: used,
            valid: true,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        extract::Query,
        http::HeaderMap,
        response::IntoResponse,
        routing::{get, post},
        Json, Router,
    };
    use std::collections::HashMap;
    use tokio::net::TcpListener;

    #[test]
    fn cookie_helpers_strip_puus_and_merge_cleanly() {
        let orig = "__pus=aaa; __puus=old_token; k=v";
        assert_eq!(QuarkProvider::without_puus(orig), "__pus=aaa; k=v");
        let merged = QuarkProvider::merge_set_cookies(
            orig,
            &[
                "__puus=new_token; Path=/; HttpOnly".into(),
                "dead=deleted; Path=/".into(),
            ],
        );
        assert!(merged.contains("__puus=new_token"));
        assert!(merged.contains("__pus=aaa"));
        assert!(!merged.contains("dead=deleted"));
    }

    #[tokio::test]
    async fn quark_mock_pagination_dedup_puus_refresh_and_download() {
        let app = Router::new()
            .route(
                "/1/clouddrive/config",
                get(|headers: HeaderMap| async move {
                    let ck = headers
                        .get(header::COOKIE)
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("");
                    assert!(
                        !ck.contains("__puus="),
                        "refresh must strip old __puus before calling /config"
                    );
                    let mut resp_headers = HeaderMap::new();
                    resp_headers.insert(
                        header::SET_COOKIE,
                        "__puus=refreshed_90m_token; Path=/".parse().unwrap(),
                    );
                    (resp_headers, Json(json!({ "status": 200, "code": 0, "data": {} })))
                }),
            )
            .route(
                "/1/clouddrive/file/sort",
                get(|Query(q): Query<HashMap<String, String>>| async move {
                    assert_eq!(q.get("_size").map(|s| s.as_str()), Some("50"));
                    let page: usize = q.get("_page").and_then(|s| s.parse().ok()).unwrap_or(1);
                    if page == 1 {
                        // Return 50 items to trigger page 2
                        let items: Vec<Value> = (1..=50)
                            .map(|i| {
                                json!({
                                    "fid": format!("fid_{i}"),
                                    "file_name": format!("Show.S01E{i:02}.4K.REMUX.mkv"),
                                    "size": 10_000_000_000u64,
                                    "file": true,
                                    "dir": false,
                                    "updated_at": 1700000000000i64
                                })
                            })
                            .collect();
                        Json(json!({
                            "status": 200,
                            "code": 0,
                            "data": { "list": items },
                            "metadata": { "_total": 51 }
                        }))
                    } else {
                        // Include a duplicate fid_50 + one new fid_51 to verify dedup!
                        Json(json!({
                            "status": 200,
                            "code": 0,
                            "data": {
                                "list": [
                                    { "fid": "fid_50", "file_name": "dup.mkv", "size": 100, "file": true, "dir": false },
                                    { "fid": "fid_51", "file_name": "Show.S01E51.iso", "size": 45_000_000_000u64, "file": true, "dir": false }
                                ]
                            },
                            "metadata": { "_total": 51 }
                        }))
                    }
                }),
            )
            .route(
                "/1/clouddrive/file/download",
                post(|headers: HeaderMap, Json(body): Json<Value>| async move {
                    let ua = headers
                        .get(header::USER_AGENT)
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("");
                    assert!(
                        ua.contains("quark-cloud-drive/"),
                        "must use PC Client UA to bypass 23018"
                    );
                    let fid = body["fids"][0].as_str().unwrap_or("");
                    Json(json!({
                        "status": 200,
                        "code": 0,
                        "data": [{
                            "fid": fid,
                            "download_url": format!("https://dl-pc.quark.cn/raw/{fid}.mkv"),
                            "size": 45_000_000_000u64
                        }]
                    }))
                    .into_response()
                }),
            );

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let mut cfg = QuarkConfig::new("acc1", "__pus=abc; __puus=stale");
        cfg.drive_api_base = format!("http://{addr}/1/clouddrive");
        cfg.pan_api_base = format!("http://{addr}");
        let provider = QuarkProvider::new(cfg).unwrap();

        // Trigger forced __puus refresh
        provider.refresh_puus_if_needed(true).await.unwrap();
        assert!(provider.current_cookie().await.contains("__puus=refreshed_90m_token"));

        // Paginate 51 items with dedup
        let entries = provider.list_dir("0").await.unwrap();
        assert_eq!(entries.len(), 51);
        assert_eq!(entries[50].disc_type, Some(DiscType::Iso));

        // Resolve original raw download link
        let resolved = provider.resolve_stream(&entries[0], false).await.unwrap();
        assert_eq!(resolved.url, "https://dl-pc.quark.cn/raw/fid_1.mkv");
        assert!(resolved
            .headers
            .get("User-Agent")
            .unwrap()
            .contains("quark-cloud-drive/"));
        assert!(resolved
            .headers
            .get("Cookie")
            .unwrap()
            .contains("__puus=refreshed_90m_token"));
    }
}
