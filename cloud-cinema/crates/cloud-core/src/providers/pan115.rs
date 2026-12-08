//! Fused & optimized 115 Cloud Drive provider (MIT).
//!
//! Combines:
//! - Pure HTTP QR code login (from QuarkBox MIT)
//! - Dynamic Windows 115Browser version fetch via `appversion.115.com` (prevents `50029`)
//! - Strict separation of persistent `login_cookie` vs ephemeral 900s `cdn_cookie`
//! - Built-in async rate-limit throttle (300ms default) to prevent account risk-control
//! - 3-tier stream resolution: `proapi/app/chrome/downurl` (M115Crypto) ->
//!   `proapi/android/2.0/ufile/download` -> `webapi/files/download` / HLS fallback
//! - Separate Chrome `WEB_UA` + `X-Requested-With: XMLHttpRequest` for webapi vs dynamic `CLIENT_UA` for downloads

use crate::crypto::M115Crypto;
use crate::error::{CloudError, Result};
use crate::models::{
    now_ms, AccountStatus, DiscType, QrLoginSession, QrPollResult, QrPollState, RemoteEntry,
    ResolvedStream, StreamVariant,
};
use crate::providers::StorageProvider;
use async_trait::async_trait;
use reqwest::{header, Client};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::Arc;
use tokio::sync::{Mutex, RwLock};

pub const PAN115_WEB_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
pub const PAN115_CLIENT_VER_FALLBACK: &str = "36.0.1";
pub const PAN115_REFERER: &str = "https://115.com/";

#[derive(Debug, Clone)]
pub struct Pan115Config {
    pub account_id: String,
    pub login_cookie: String,
    pub webapi_base: String,
    pub proapi_base: String,
    pub my_base: String,
    pub qr_base: String,
    pub passport_base: String,
    pub app_version_url: String,
    pub throttle_ms: i64,
}

impl Pan115Config {
    pub fn new(account_id: impl Into<String>, login_cookie: impl Into<String>) -> Self {
        Self {
            account_id: account_id.into(),
            login_cookie: login_cookie.into(),
            webapi_base: "https://webapi.115.com".into(),
            proapi_base: "https://proapi.115.com".into(),
            my_base: "https://my.115.com".into(),
            qr_base: "https://qrcodeapi.115.com".into(),
            passport_base: "https://passportapi.115.com".into(),
            app_version_url: "https://appversion.115.com/1/web/1.0/api/chrome".into(),
            throttle_ms: 300,
        }
    }
}

pub struct Pan115Provider {
    account_id: String,
    webapi_base: String,
    proapi_base: String,
    my_base: String,
    qr_base: String,
    passport_base: String,
    app_version_url: String,
    throttle_ms: i64,
    login_cookie: Arc<RwLock<String>>,
    client_ua: Arc<RwLock<String>>,
    version_fetched: AtomicBool,
    rate_gate: Mutex<()>,
    last_req_ms: AtomicI64,
    http: Client,
}

impl Pan115Provider {
    pub fn new(cfg: Pan115Config) -> Result<Self> {
        let http = Client::builder()
            .gzip(true)
            .deflate(true)
            .timeout(std::time::Duration::from_secs(30))
            .build()?;

        Ok(Self {
            account_id: cfg.account_id,
            webapi_base: cfg.webapi_base.trim_end_matches('/').to_string(),
            proapi_base: cfg.proapi_base.trim_end_matches('/').to_string(),
            my_base: cfg.my_base.trim_end_matches('/').to_string(),
            qr_base: cfg.qr_base.trim_end_matches('/').to_string(),
            passport_base: cfg.passport_base.trim_end_matches('/').to_string(),
            app_version_url: cfg.app_version_url,
            throttle_ms: cfg.throttle_ms,
            login_cookie: Arc::new(RwLock::new(cfg.login_cookie.trim().to_string())),
            client_ua: Arc::new(RwLock::new(Self::format_client_ua(PAN115_CLIENT_VER_FALLBACK))),
            version_fetched: AtomicBool::new(false),
            rate_gate: Mutex::new(()),
            last_req_ms: AtomicI64::new(0),
            http,
        })
    }

    pub fn format_client_ua(version: &str) -> String {
        format!("Mozilla/5.0 115Browser/{version}")
    }

    pub async fn login_cookie(&self) -> String {
        self.login_cookie.read().await.clone()
    }

    pub async fn client_ua(&self) -> String {
        self.client_ua.read().await.clone()
    }

    pub async fn set_login_cookie(&self, cookie: String) {
        *self.login_cookie.write().await = cookie.trim().to_string();
    }

    /// Combines persistent `login_cookie` with ephemeral 900s `cdn_cookie` WITHOUT mutating stored login cookie.
    pub fn combine_stream_cookie(login_cookie: &str, cdn_cookie: &str) -> String {
        let a = login_cookie.trim();
        let b = cdn_cookie.trim();
        match (a.is_empty(), b.is_empty()) {
            (true, true) => String::new(),
            (false, true) => a.to_string(),
            (true, false) => b.to_string(),
            (false, false) => format!("{a}; {b}"),
        }
    }

    fn extract_cdn_cookie(headers: &header::HeaderMap) -> String {
        headers
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .filter_map(|raw| raw.split(';').next().map(|s| s.trim().to_string()))
            .filter(|kv| !kv.is_empty() && !kv.ends_with("=deleted"))
            .collect::<Vec<_>>()
            .join("; ")
    }

    async fn wait_throttle(&self) {
        if self.throttle_ms <= 0 {
            return;
        }
        let _guard = self.rate_gate.lock().await;
        let now = now_ms();
        let prev = self.last_req_ms.load(Ordering::SeqCst);
        let wait = self.throttle_ms - (now - prev);
        if wait > 0 && wait < 5000 {
            tokio::time::sleep(std::time::Duration::from_millis(wait as u64)).await;
        }
        self.last_req_ms.store(now_ms(), Ordering::SeqCst);
    }

    /// Dynamically refreshes `115Browser/<version>` from `appversion.115.com` (once per process unless forced).
    pub async fn refresh_client_version(&self, force: bool) -> String {
        if !force && self.version_fetched.load(Ordering::SeqCst) {
            return self.client_ua().await;
        }
        self.version_fetched.store(true, Ordering::SeqCst);
        if let Ok(resp) = self
            .http
            .get(&self.app_version_url)
            .header(header::USER_AGENT, PAN115_WEB_UA)
            .header(header::REFERER, PAN115_REFERER)
            .send()
            .await
        {
            if let Ok(json) = resp.json::<Value>().await {
                if let Some(ver) = json
                    .pointer("/data/win/version_code")
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim())
                {
                    if !ver.is_empty()
                        && ver.len() <= 16
                        && ver.chars().next().is_some_and(|c| c.is_ascii_digit())
                        && ver.chars().all(|c| c.is_ascii_digit() || c == '.')
                    {
                        *self.client_ua.write().await = Self::format_client_ua(ver);
                    }
                }
            }
        }
        self.client_ua().await
    }

    /// Pure HTTP 115 QR login step 1.
    pub async fn start_qr_login(&self) -> Result<QrLoginSession> {
        let url = format!("{}/api/1.0/web/1.0/token", self.qr_base);
        let resp = self
            .http
            .get(&url)
            .header(header::USER_AGENT, PAN115_WEB_UA)
            .header(header::REFERER, PAN115_REFERER)
            .send()
            .await?;
        let json: Value = resp.json().await?;
        if json.get("state").and_then(|v| v.as_i64()).unwrap_or(0) != 1 {
            return Err(CloudError::Upstream {
                code: -1,
                message: json
                    .get("message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Failed to fetch 115 QR token")
                    .into(),
            });
        }
        let data = json.get("data").cloned().unwrap_or(Value::Null);
        let uid = data.get("uid").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let sign = data.get("sign").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let time = data.get("time").and_then(|v| v.as_i64()).unwrap_or(0);
        let qr_url = data
            .get("qrcode")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if uid.is_empty() || qr_url.is_empty() {
            return Err(CloudError::Upstream {
                code: -1,
                message: "115 QR response missing uid/qrcode".into(),
            });
        }
        let mut extra = BTreeMap::new();
        extra.insert("sign".into(), sign);
        extra.insert("time".into(), time.to_string());
        Ok(QrLoginSession {
            provider: "115".into(),
            session_token: uid,
            qr_url,
            extra,
            expires_at_ms: now_ms() + 4 * 60 * 1000,
        })
    }

    /// Pure HTTP 115 QR login step 2.
    pub async fn poll_qr_login(&self, session: &QrLoginSession) -> Result<QrPollResult> {
        let sign = session.extra.get("sign").cloned().unwrap_or_default();
        let time = session.extra.get("time").cloned().unwrap_or_default();
        let url = format!(
            "{}/get/status/?uid={}&time={}&sign={}&_={}",
            self.qr_base,
            urlencoding::encode(&session.session_token),
            urlencoding::encode(&time),
            urlencoding::encode(&sign),
            now_ms() / 1000
        );
        let resp = self
            .http
            .get(&url)
            .header(header::USER_AGENT, PAN115_WEB_UA)
            .header(header::REFERER, PAN115_REFERER)
            .send()
            .await?;
        let json: Value = resp.json().await?;
        if json.get("state").and_then(|v| v.as_i64()).unwrap_or(0) != 1 {
            let code = json.get("code").and_then(|v| v.as_i64()).unwrap_or(0);
            if code == 40199002 {
                return Ok(QrPollResult {
                    state: QrPollState::Expired,
                    message: "115 QR expired".into(),
                    credential: None,
                });
            }
            return Ok(QrPollResult {
                state: QrPollState::Waiting,
                message: "Waiting for scan".into(),
                credential: None,
            });
        }
        let st = json
            .pointer("/data/status")
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        match st {
            1 => Ok(QrPollResult {
                state: QrPollState::Scanned,
                message: "Scanned, confirm on 115 App".into(),
                credential: None,
            }),
            -1 | -2 => Ok(QrPollResult {
                state: QrPollState::Expired,
                message: "QR expired or canceled".into(),
                credential: None,
            }),
            2 => {
                let login_url = format!("{}/app/1.0/web/1.0/login/qrcode", self.passport_base);
                let lresp = self
                    .http
                    .post(&login_url)
                    .header(header::USER_AGENT, PAN115_WEB_UA)
                    .header(header::REFERER, PAN115_REFERER)
                    .form(&[("account", session.session_token.as_str()), ("app", "web")])
                    .send()
                    .await?;
                let ljson: Value = lresp.json().await?;
                if ljson.get("state").and_then(|v| v.as_i64()).unwrap_or(0) != 1 {
                    return Ok(QrPollResult {
                        state: QrPollState::Failed,
                        message: ljson
                            .get("message")
                            .and_then(|v| v.as_str())
                            .unwrap_or("115 QR confirm failed")
                            .into(),
                        credential: None,
                    });
                }
                let ck = ljson.pointer("/data/cookie").cloned().unwrap_or(Value::Null);
                let uid = ck.get("UID").and_then(|v| v.as_str()).unwrap_or("");
                let cid = ck.get("CID").and_then(|v| v.as_str()).unwrap_or("");
                let seid = ck.get("SEID").and_then(|v| v.as_str()).unwrap_or("");
                let kid = ck.get("KID").and_then(|v| v.as_str()).unwrap_or("");
                if uid.is_empty() || cid.is_empty() || seid.is_empty() {
                    return Ok(QrPollResult {
                        state: QrPollState::Failed,
                        message: "Incomplete 115 cookie".into(),
                        credential: None,
                    });
                }
                let mut cookie_str = format!("UID={uid}; CID={cid}; SEID={seid}");
                if !kid.is_empty() {
                    cookie_str.push_str(&format!("; KID={kid}"));
                }
                self.set_login_cookie(cookie_str.clone()).await;
                Ok(QrPollResult {
                    state: QrPollState::Success,
                    message: "115 login succeeded".into(),
                    credential: Some(cookie_str),
                })
            }
            _ => Ok(QrPollResult {
                state: QrPollState::Waiting,
                message: "Waiting for 115 App scan".into(),
                credential: None,
            }),
        }
    }

    async fn fetch_app_downurl(&self, pick_code: &str, client_ua: &str) -> Result<(String, String, Option<u64>)> {
        self.wait_throttle().await;
        let login_cookie = self.login_cookie().await;
        let key = M115Crypto::generate_key();
        let payload = json!({ "pickcode": pick_code }).to_string();
        let encoded = M115Crypto::encode(payload.as_bytes(), &key);
        let url = format!("{}/app/chrome/downurl?t={}", self.proapi_base, now_ms() / 1000);

        let resp = self
            .http
            .post(&url)
            .header(header::USER_AGENT, client_ua)
            .header(header::REFERER, PAN115_REFERER)
            .header(header::COOKIE, &login_cookie)
            .form(&[("data", encoded.as_str())])
            .send()
            .await?;

        // Ephemeral 900s CDN cookie — NEVER saved into login_cookie!
        let cdn_cookie = Self::extract_cdn_cookie(resp.headers());
        let json: Value = resp.json().await?;
        let state = json.get("state").and_then(|v| v.as_bool()).unwrap_or(false);
        if !state {
            let errno = json
                .get("errno")
                .or_else(|| json.get("errNo"))
                .and_then(|v| v.as_i64())
                .unwrap_or(-1);
            if errno == 990001 || errno == 99 {
                return Err(CloudError::AuthExpired("115 login expired".into()));
            }
            return Err(CloudError::Upstream {
                code: errno,
                message: json
                    .get("msg")
                    .or_else(|| json.get("error"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("115 chrome downurl failed")
                    .into(),
            });
        }
        let enc_data = json
            .get("data")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| CloudError::Upstream {
                code: -1,
                message: "115 chrome downurl returned empty data".into(),
            })?;
        let dec_bytes = M115Crypto::decode(enc_data, &key)?;
        let decoded: Value = serde_json::from_slice(&dec_bytes)?;
        if let Some(obj) = decoded.as_object() {
            for (_k, item) in obj {
                if let Some(dl_url) = item
                    .pointer("/url/url")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                {
                    let size = item
                        .get("file_size")
                        .and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())));
                    return Ok((dl_url.to_string(), cdn_cookie, size));
                }
            }
        }
        Err(CloudError::NotFound("115 decoded payload contained no URL".into()))
    }

    async fn fetch_web_downurl(&self, pick_code: &str, client_ua: &str) -> Result<(String, String, Option<u64>)> {
        self.wait_throttle().await;
        let login_cookie = self.login_cookie().await;
        let url = format!(
            "{}/files/download?pickcode={}",
            self.webapi_base,
            urlencoding::encode(pick_code)
        );
        let resp = self
            .http
            .get(&url)
            .header(header::USER_AGENT, client_ua)
            .header(header::REFERER, PAN115_REFERER)
            .header("X-Requested-With", "XMLHttpRequest")
            .header(header::COOKIE, &login_cookie)
            .send()
            .await?;
        let cdn_cookie = Self::extract_cdn_cookie(resp.headers());
        let json: Value = resp.json().await?;
        if !json.get("state").and_then(|v| v.as_bool()).unwrap_or(false) {
            let errno = json
                .get("errno")
                .or_else(|| json.get("errNo"))
                .and_then(|v| v.as_i64())
                .unwrap_or(-1);
            return Err(CloudError::Upstream {
                code: errno,
                message: json
                    .get("msg")
                    .or_else(|| json.get("error"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("115 web download failed")
                    .into(),
            });
        }
        let dl_url = json
            .pointer("/data/file_url")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| CloudError::NotFound("115 web file_url missing".into()))?
            .to_string();
        let size = json
            .pointer("/data/file_size")
            .and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())));
        Ok((dl_url, cdn_cookie, size))
    }

    async fn fetch_hls_fallback(&self, pick_code: &str, client_ua: &str) -> Result<Vec<StreamVariant>> {
        self.wait_throttle().await;
        let login_cookie = self.login_cookie().await;
        let url = format!(
            "{}/files/video?pickcode={}&share_id=0&local=1",
            self.webapi_base,
            urlencoding::encode(pick_code)
        );
        let resp = self
            .http
            .get(&url)
            .header(header::USER_AGENT, client_ua)
            .header(header::REFERER, PAN115_REFERER)
            .header(header::COOKIE, &login_cookie)
            .send()
            .await?;
        let json: Value = resp.json().await?;
        let mut out = Vec::new();
        if json.get("state").and_then(|v| v.as_bool()).unwrap_or(false) {
            if let Some(u) = json.get("video_url").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                let mut headers = BTreeMap::new();
                headers.insert("User-Agent".into(), client_ua.to_string());
                headers.insert("Referer".into(), PAN115_REFERER.into());
                headers.insert("Cookie".into(), login_cookie);
                out.push(StreamVariant {
                    resolution: "hls".into(),
                    url: u.to_string(),
                    format: "m3u8".into(),
                    headers,
                    width: json.get("width").and_then(|v| v.as_u64()).map(|n| n as u32),
                    height: json.get("height").and_then(|v| v.as_u64()).map(|n| n as u32),
                    bitrate: None,
                });
            }
        }
        Ok(out)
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
impl StorageProvider for Pan115Provider {
    fn provider_id(&self) -> &str {
        "115"
    }

    fn account_id(&self) -> &str {
        &self.account_id
    }

    async fn list_dir(&self, node_id: &str) -> Result<Vec<RemoteEntry>> {
        let cid = if node_id.is_empty() { "0" } else { node_id };
        let login_cookie = self.login_cookie().await;
        let mut results = Vec::new();
        let mut offset = 0usize;
        const LIMIT: usize = 100;

        for _ in 0..100 {
            self.wait_throttle().await;
            let url = format!(
                "{}/files?aid=1&cid={}&o=user_ptime&asc=0&offset={}&show_dir=1&limit={}&snap=0&natsort=1&record_open_time=1&count_folders=1&format=json&fc_mix=0",
                self.webapi_base,
                urlencoding::encode(cid),
                offset,
                LIMIT
            );
            let resp = self
                .http
                .get(&url)
                .header(header::USER_AGENT, PAN115_WEB_UA)
                .header(header::REFERER, PAN115_REFERER)
                .header("X-Requested-With", "XMLHttpRequest")
                .header(header::COOKIE, &login_cookie)
                .send()
                .await?;
            let json: Value = resp.json().await?;
            if !json.get("state").and_then(|v| v.as_bool()).unwrap_or(false) {
                let errno = json
                    .get("errNo")
                    .or_else(|| json.get("errno"))
                    .and_then(|v| v.as_i64())
                    .unwrap_or(-1);
                if errno == 99 || errno == 990001 {
                    return Err(CloudError::AuthExpired("115 cookie expired".into()));
                }
                return Err(CloudError::Upstream {
                    code: errno,
                    message: json
                        .get("error")
                        .and_then(|v| v.as_str())
                        .unwrap_or("115 list_dir failed")
                        .into(),
                });
            }
            let total = json.get("count").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let list = json
                .get("data")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            if list.is_empty() {
                break;
            }
            for item in &list {
                let fid = item.get("fid").and_then(|v| v.as_str()).unwrap_or("");
                let sub_cid = item.get("cid").and_then(|v| v.as_str()).unwrap_or("");
                let pc = item.get("pc").and_then(|v| v.as_str()).unwrap_or("");
                let name = item.get("n").and_then(|v| v.as_str()).unwrap_or("").to_string();
                if name.is_empty() {
                    continue;
                }
                let is_dir = fid.is_empty();
                let size = item.get("s").and_then(|v| v.as_u64()).unwrap_or(0);
                let tp = item.get("tp").and_then(|v| v.as_i64()).unwrap_or(0) * 1000;
                results.push(RemoteEntry {
                    provider: "115".into(),
                    account_id: self.account_id.clone(),
                    node_id: if is_dir { sub_cid.to_string() } else { fid.to_string() },
                    pick_code: if pc.is_empty() { None } else { Some(pc.to_string()) },
                    disc_type: Self::detect_disc_type(&name, is_dir),
                    path: format!("/{name}"),
                    name,
                    size,
                    is_dir,
                    updated_at_ms: tp,
                });
            }
            offset += list.len();
            if offset >= total || list.len() < LIMIT {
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
        let pick_code = entry
            .pick_code
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(&entry.node_id);
        let client_ua = self.refresh_client_version(force_refresh).await;
        let login_cookie = self.login_cookie().await;

        // Tier 1: proapi M115Crypto encrypted downurl
        let primary = self.fetch_app_downurl(pick_code, &client_ua).await;
        // Tier 2: webapi downurl (small files / fallback)
        let resolved = match primary {
            Ok(ok) => Ok(ok),
            Err(_) => self.fetch_web_downurl(pick_code, &client_ua).await,
        };

        if let Ok((dl_url, cdn_cookie, size)) = resolved {
            let mut headers = BTreeMap::new();
            headers.insert("User-Agent".into(), client_ua);
            headers.insert("Referer".into(), PAN115_REFERER.into());
            let stream_cookie = Self::combine_stream_cookie(&login_cookie, &cdn_cookie);
            if !stream_cookie.is_empty() {
                headers.insert("Cookie".into(), stream_cookie);
            }
            return Ok(ResolvedStream {
                url: dl_url,
                headers,
                content_length: size.or(if entry.size > 0 { Some(entry.size) } else { None }),
                expires_at_ms: now_ms() + 14 * 60 * 1000, // 900s CDN cookie window
                is_hls: false,
                fallback_variants: Vec::new(),
            });
        }

        // Tier 3: cloud HLS fallback
        let hls = self.fetch_hls_fallback(pick_code, &client_ua).await?;
        if let Some(best) = hls.first().cloned() {
            return Ok(ResolvedStream {
                url: best.url,
                headers: best.headers,
                content_length: None,
                expires_at_ms: now_ms() + 10 * 60 * 1000,
                is_hls: true,
                fallback_variants: hls,
            });
        }

        Err(CloudError::NotFound(format!(
            "Unable to resolve 115 stream for pickcode={pick_code}"
        )))
    }

    async fn health_check(&self) -> Result<AccountStatus> {
        self.wait_throttle().await;
        let login_cookie = self.login_cookie().await;
        let url = format!("{}/?ct=ajax&ac=nav&_={}", self.my_base, now_ms() / 1000);
        let resp = self
            .http
            .get(&url)
            .header(header::USER_AGENT, PAN115_WEB_UA)
            .header(header::REFERER, PAN115_REFERER)
            .header(header::COOKIE, &login_cookie)
            .send()
            .await?;
        let json: Value = resp.json().await?;
        if !json.get("state").and_then(|v| v.as_bool()).unwrap_or(false) {
            return Err(CloudError::AuthExpired("115 nav session invalid".into()));
        }
        let data = json.get("data").cloned().unwrap_or(Value::Null);
        let nickname = data
            .get("user_name")
            .and_then(|v| v.as_str())
            .unwrap_or("115 User")
            .to_string();
        let vip = data.get("vip").and_then(|v| v.as_i64()).unwrap_or(0);
        let member_type = if vip > 0 { "115 VIP" } else { "115 Standard" }.to_string();
        Ok(AccountStatus {
            provider: "115".into(),
            account_id: self.account_id.clone(),
            nickname,
            member_type,
            total_bytes: 0,
            used_bytes: 0,
            valid: true,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{http::HeaderMap, routing::{get, post}, Json, Router};
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn pan115_dynamic_version_and_cdn_cookie_separation() {
        let app = Router::new()
            .route(
                "/appver",
                get(|| async {
                    Json(json!({
                        "state": 1,
                        "data": { "win": { "version_code": "37.2.5" } }
                    }))
                }),
            )
            .route(
                "/app/chrome/downurl",
                post(|| async {
                    // Simulate proapi failure to exercise Tier 2 web fallback & CDN cookie capture
                    Json(json!({ "state": false, "errno": 50000 }))
                }),
            )
            .route(
                "/files/download",
                get(|headers: HeaderMap| async move {
                    let ua = headers.get(header::USER_AGENT).unwrap().to_str().unwrap();
                    assert_eq!(ua, "Mozilla/5.0 115Browser/37.2.5");
                    let mut resp_h = HeaderMap::new();
                    resp_h.insert(
                        header::SET_COOKIE,
                        "acw_tc=ephemeral_900s_cdn_cookie; Path=/".parse().unwrap(),
                    );
                    (
                        resp_h,
                        Json(json!({
                            "state": true,
                            "data": {
                                "file_url": "https://cdnfhnfile.115cdn.net/movie.mkv",
                                "file_size": "21474836480"
                            }
                        })),
                    )
                }),
            );

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let mut cfg = Pan115Config::new("acc115", "UID=123_A1_1; CID=c; SEID=s");
        cfg.webapi_base = format!("http://{addr}");
        cfg.proapi_base = format!("http://{addr}");
        cfg.app_version_url = format!("http://{addr}/appver");
        cfg.throttle_ms = 0;

        let provider = Pan115Provider::new(cfg).unwrap();
        let entry = RemoteEntry {
            provider: "115".into(),
            account_id: "acc115".into(),
            node_id: "999".into(),
            pick_code: Some("pc_abc".into()),
            name: "Movie.4K.mkv".into(),
            path: "/Movie.4K.mkv".into(),
            size: 21474836480,
            is_dir: false,
            updated_at_ms: 0,
            disc_type: None,
        };

        let resolved = provider.resolve_stream(&entry, false).await.unwrap();
        assert_eq!(resolved.url, "https://cdnfhnfile.115cdn.net/movie.mkv");
        assert_eq!(
            resolved.headers.get("User-Agent").unwrap(),
            "Mozilla/5.0 115Browser/37.2.5"
        );
        // Ephemeral CDN cookie MUST be attached to stream headers...
        let stream_ck = resolved.headers.get("Cookie").unwrap();
        assert!(stream_ck.contains("acw_tc=ephemeral_900s_cdn_cookie"));
        assert!(stream_ck.contains("UID=123_A1_1"));
        // ...and MUST NOT pollute the persistent login_cookie!
        assert!(!provider.login_cookie().await.contains("acw_tc="));
    }
}
