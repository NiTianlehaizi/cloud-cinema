//! Upgraded multi-stream localhost HTTP Range accelerator (`LocalStreamProxy`).
//!
//! Improvements over QuarkBox's single-stream proxy:
//! - Concurrent multi-stream session pool (`DashMap`, never kills sibling BDMV/subtitle streams)
//! - Bounded parallel Range chunk prefetch (default 8 threads x 2 MB chunks, 16-chunk LRU cap)
//! - 256 KB cold-start header fast-path + near-EOF 2 MB Cues/moov fast-path
//! - Singleflight automatic upstream URL refresh on HTTP 403 / 412 / 410
//! - Rolling throughput bps & `last_served_byte / total_size` progress telemetry

use crate::error::{CloudError, Result};
use crate::models::{now_ms, RemoteEntry, ResolvedStream};
use crate::providers::StorageProvider;
use axum::{
    body::Body,
    extract::{Path, State},
    http::{header, HeaderMap, Method, StatusCode},
    response::Response,
    routing::any,
    Router,
};
use bytes::Bytes;
use dashmap::DashMap;
use futures::stream;
use reqwest::Client;
use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio::sync::{Mutex, RwLock, Semaphore};

#[derive(Debug, Clone)]
pub struct ProxyTuning {
    pub chunk_size: u64,
    pub max_concurrency: usize,
    pub prefetch_ahead: u64,
    pub max_cached_chunks_per_stream: usize,
    pub cold_head_bytes: u64,
    pub near_eof_window_bytes: u64,
}

impl Default for ProxyTuning {
    fn default() -> Self {
        Self {
            chunk_size: 2 * 1024 * 1024, // 2 MB
            max_concurrency: 8,
            prefetch_ahead: 8,
            max_cached_chunks_per_stream: 16,
            cold_head_bytes: 256 * 1024,          // 256 KB
            near_eof_window_bytes: 2 * 1024 * 1024, // 2 MB
        }
    }
}

#[derive(Debug, Clone)]
pub struct StreamTelemetry {
    pub token: String,
    pub total_size: u64,
    pub last_served_byte: u64,
    pub progress_ratio: f64,
    pub bytes_fetched: u64,
    pub refresh_count: u64,
}

struct ChunkCache {
    chunks: HashMap<u64, Bytes>,
    lru: VecDeque<u64>,
    last_read_chunk: i64,
}

impl ChunkCache {
    fn new() -> Self {
        Self {
            chunks: HashMap::new(),
            lru: VecDeque::new(),
            last_read_chunk: -1,
        }
    }

    fn get(&mut self, idx: u64) -> Option<Bytes> {
        if let Some(b) = self.chunks.get(&idx).cloned() {
            if let Some(pos) = self.lru.iter().position(|&k| k == idx) {
                self.lru.remove(pos);
            }
            self.lru.push_back(idx);
            return Some(b);
        }
        None
    }

    fn insert(&mut self, idx: u64, data: Bytes, max_chunks: usize, prefetch_ahead: u64) {
        self.chunks.insert(idx, data);
        if let Some(pos) = self.lru.iter().position(|&k| k == idx) {
            self.lru.remove(pos);
        }
        self.lru.push_back(idx);

        while self.chunks.len() > max_chunks {
            let head = self.last_read_chunk.max(0) as u64;
            let evict_pos = self
                .lru
                .iter()
                .position(|&k| k < head || k > head + prefetch_ahead + 2)
                .unwrap_or(0);
            if let Some(evict_key) = self.lru.remove(evict_pos) {
                self.chunks.remove(&evict_key);
            } else {
                break;
            }
        }
    }
}

struct StreamSession {
    token: String,
    entry: RemoteEntry,
    provider: Option<Arc<dyn StorageProvider>>,
    stream: RwLock<ResolvedStream>,
    refresh_lock: Mutex<()>,
    content_type: RwLock<String>,
    total_size: AtomicU64,
    last_served_byte: AtomicU64,
    bytes_fetched: AtomicU64,
    refresh_count: AtomicU64,
    last_access_ms: AtomicI64,
    cache: Mutex<ChunkCache>,
    inflight: DashMap<u64, Arc<tokio::sync::Notify>>,
}

pub struct LocalStreamProxy {
    tuning: ProxyTuning,
    http: Client,
    net_slots: Arc<Semaphore>,
    sessions: DashMap<String, Arc<StreamSession>>,
    bound_addr: RwLock<Option<SocketAddr>>,
    window_bytes: AtomicU64,
    window_start_ms: AtomicI64,
    last_bps: AtomicU64,
}

impl LocalStreamProxy {
    pub fn new(tuning: ProxyTuning) -> Result<Arc<Self>> {
        let http = Client::builder()
            .no_proxy() // Direct domestic CDN connection
            .timeout(std::time::Duration::from_secs(35))
            .build()?;

        Ok(Arc::new(Self {
            net_slots: Arc::new(Semaphore::new(tuning.max_concurrency)),
            tuning,
            http,
            sessions: DashMap::new(),
            bound_addr: RwLock::new(None),
            window_bytes: AtomicU64::new(0),
            window_start_ms: AtomicI64::new(now_ms()),
            last_bps: AtomicU64::new(0),
        }))
    }

    pub async fn start(self: &Arc<Self>, bind_addr: &str) -> Result<SocketAddr> {
        let listener = TcpListener::bind(bind_addr).await?;
        let addr = listener.local_addr()?;
        *self.bound_addr.write().await = Some(addr);

        let app = self.router();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        Ok(addr)
    }

    pub fn router(self: &Arc<Self>) -> Router {
        Router::new()
            .route("/s/{token_and_ext}", any(handle_stream_request))
            .with_state(Arc::clone(self))
    }

    pub async fn bound_addr(&self) -> Option<SocketAddr> {
        *self.bound_addr.read().await
    }

    pub async fn register_stream(
        &self,
        entry: RemoteEntry,
        resolved: ResolvedStream,
        provider: Option<Arc<dyn StorageProvider>>,
    ) -> Result<(String, String)> {
        let ext = entry
            .name
            .rsplit('.')
            .next()
            .filter(|s| s.len() <= 6 && s.chars().all(|c| c.is_ascii_alphanumeric()))
            .unwrap_or("mkv")
            .to_ascii_lowercase();
        let token = uuid::Uuid::new_v4().simple().to_string()[..16].to_string();
        let total = resolved.content_length.unwrap_or(entry.size);

        let session = Arc::new(StreamSession {
            token: token.clone(),
            entry,
            provider,
            stream: RwLock::new(resolved),
            refresh_lock: Mutex::new(()),
            content_type: RwLock::new(guess_content_type(&ext).to_string()),
            total_size: AtomicU64::new(total),
            last_served_byte: AtomicU64::new(0),
            bytes_fetched: AtomicU64::new(0),
            refresh_count: AtomicU64::new(0),
            last_access_ms: AtomicI64::new(now_ms()),
            cache: Mutex::new(ChunkCache::new()),
            inflight: DashMap::new(),
        });
        self.sessions.insert(token.clone(), session);

        let addr = self
            .bound_addr()
            .await
            .ok_or_else(|| CloudError::InvalidArgument("LocalStreamProxy not started".into()))?;
        let url = format!("http://{addr}/s/{token}.{ext}");
        Ok((token, url))
    }

    pub fn unregister_stream(&self, token: &str) {
        self.sessions.remove(token);
    }

    pub fn active_stream_count(&self) -> usize {
        self.sessions.len()
    }

    pub fn telemetry(&self, token: &str) -> Option<StreamTelemetry> {
        let s = self.sessions.get(token)?;
        let total = s.total_size.load(Ordering::Relaxed);
        let served = s.last_served_byte.load(Ordering::Relaxed);
        let ratio = if total > 0 {
            (served as f64 / total as f64).clamp(0.0, 1.0)
        } else {
            0.0
        };
        Some(StreamTelemetry {
            token: s.token.clone(),
            total_size: total,
            last_served_byte: served,
            progress_ratio: ratio,
            bytes_fetched: s.bytes_fetched.load(Ordering::Relaxed),
            refresh_count: s.refresh_count.load(Ordering::Relaxed),
        })
    }

    pub fn current_speed_bps(&self) -> u64 {
        let elapsed = now_ms() - self.window_start_ms.load(Ordering::Relaxed);
        if elapsed > 5000 {
            return 0;
        }
        self.last_bps.load(Ordering::Relaxed)
    }

    fn record_bytes(&self, n: u64) {
        if n == 0 {
            return;
        }
        let total = self.window_bytes.fetch_add(n, Ordering::Relaxed) + n;
        let now = now_ms();
        let start = self.window_start_ms.load(Ordering::Relaxed);
        let elapsed = now - start;
        if elapsed >= 1200 {
            if self
                .window_start_ms
                .compare_exchange(start, now, Ordering::SeqCst, Ordering::Relaxed)
                .is_ok()
            {
                let snap = self.window_bytes.swap(0, Ordering::Relaxed);
                let bps = (snap * 1000) / (elapsed.max(100) as u64);
                self.last_bps.store(bps, Ordering::Relaxed);
            }
        } else if elapsed >= 250 {
            let bps = (total * 1000) / (elapsed as u64);
            self.last_bps.store(bps, Ordering::Relaxed);
        }
    }

    async fn ensure_size(&self, session: &Arc<StreamSession>) -> Result<u64> {
        let existing = session.total_size.load(Ordering::Acquire);
        if existing > 0 {
            return Ok(existing);
        }
        let (resp_status, total, ctype) = self.probe_upstream(session).await?;
        if !resp_status.is_success() && resp_status != StatusCode::PARTIAL_CONTENT {
            return Err(CloudError::Upstream {
                code: resp_status.as_u16() as i64,
                message: "Upstream probe failed".into(),
            });
        }
        if let Some(ct) = ctype {
            *session.content_type.write().await = ct;
        }
        if total == 0 {
            return Err(CloudError::Upstream {
                code: 502,
                message: "Unable to determine upstream content length".into(),
            });
        }
        session.total_size.store(total, Ordering::Release);
        Ok(total)
    }

    async fn probe_upstream(
        &self,
        session: &Arc<StreamSession>,
    ) -> Result<(StatusCode, u64, Option<String>)> {
        for attempt in 0..2 {
            let resolved = session.stream.read().await.clone();
            let mut req = self
                .http
                .get(&resolved.url)
                .header(header::RANGE, "bytes=0-65535");
            for (k, v) in &resolved.headers {
                req = req.header(k.as_str(), v.as_str());
            }
            let resp = req.send().await?;
            let status = resp.status();
            if matches!(status.as_u16(), 403 | 410 | 412) && attempt == 0 {
                if self.refresh_session_url(session, &resolved.url).await {
                    continue;
                }
            }
            let total = parse_total_from_headers(resp.headers());
            let ctype = resp
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string());
            return Ok((status, total, ctype));
        }
        Err(CloudError::Upstream {
            code: 502,
            message: "Probe failed after refresh".into(),
        })
    }

    /// Singleflight URL refresh when upstream returns 403 / 410 / 412.
    async fn refresh_session_url(&self, session: &Arc<StreamSession>, failed_url: &str) -> bool {
        let Some(provider) = &session.provider else {
            return false;
        };
        let _guard = session.refresh_lock.lock().await;
        // Another concurrent task may have already refreshed while we waited!
        if session.stream.read().await.url != failed_url {
            return true;
        }
        match provider.resolve_stream(&session.entry, true).await {
            Ok(fresh) => {
                *session.stream.write().await = fresh;
                session.refresh_count.fetch_add(1, Ordering::Relaxed);
                true
            }
            Err(_) => false,
        }
    }

    async fn fetch_range_bytes(
        &self,
        session: &Arc<StreamSession>,
        start: u64,
        end: u64,
    ) -> Result<Bytes> {
        let _permit = self
            .net_slots
            .acquire()
            .await
            .map_err(|e| CloudError::InvalidArgument(e.to_string()))?;

        for attempt in 0..3 {
            let resolved = session.stream.read().await.clone();
            let mut req = self
                .http
                .get(&resolved.url)
                .header(header::RANGE, format!("bytes={start}-{end}"));
            for (k, v) in &resolved.headers {
                req = req.header(k.as_str(), v.as_str());
            }
            let resp = match req.send().await {
                Ok(r) => r,
                Err(e) if attempt < 2 => {
                    tracing::debug!("upstream range fetch transient error: {e}");
                    tokio::time::sleep(std::time::Duration::from_millis(120)).await;
                    continue;
                }
                Err(e) => return Err(CloudError::Http(e)),
            };
            let status = resp.status();
            if matches!(status.as_u16(), 403 | 410 | 412) && attempt < 2 {
                if self.refresh_session_url(session, &resolved.url).await {
                    continue;
                }
            }
            if !status.is_success() && status != StatusCode::PARTIAL_CONTENT {
                if attempt == 0 {
                    tokio::time::sleep(std::time::Duration::from_millis(120)).await;
                    continue;
                }
                return Err(CloudError::Upstream {
                    code: status.as_u16() as i64,
                    message: format!("Upstream range HTTP {status}"),
                });
            }
            let data = resp.bytes().await?;
            let len = data.len() as u64;
            session.bytes_fetched.fetch_add(len, Ordering::Relaxed);
            self.record_bytes(len);
            return Ok(data);
        }

        Err(CloudError::Upstream {
            code: 502,
            message: "Upstream range fetch exhausted retries".into(),
        })
    }

    async fn get_or_fetch_chunk(
        self: &Arc<Self>,
        session: &Arc<StreamSession>,
        chunk_idx: u64,
    ) -> Result<Bytes> {
        loop {
            {
                let mut cache = session.cache.lock().await;
                if let Some(hit) = cache.get(chunk_idx) {
                    return Ok(hit);
                }
            }
            if let Some(waiter) = session.inflight.get(&chunk_idx).map(|v| Arc::clone(v.value())) {
                waiter.notified().await;
                continue;
            }
            let notify = Arc::new(tokio::sync::Notify::new());
            if session
                .inflight
                .insert(chunk_idx, Arc::clone(&notify))
                .is_some()
            {
                // Race with another fetcher
                continue;
            }

            let total = session.total_size.load(Ordering::Acquire);
            let start = chunk_idx * self.tuning.chunk_size;
            let end = (start + self.tuning.chunk_size - 1).min(total.saturating_sub(1));
            let fetched = self.fetch_range_bytes(session, start, end).await;
            if let Ok(ref data) = fetched {
                let mut cache = session.cache.lock().await;
                cache.insert(
                    chunk_idx,
                    data.clone(),
                    self.tuning.max_cached_chunks_per_stream,
                    self.tuning.prefetch_ahead,
                );
            }
            session.inflight.remove(&chunk_idx);
            notify.notify_waiters();
            return fetched;
        }
    }

    fn trigger_prefetch(self: &Arc<Self>, session: &Arc<StreamSession>, current_chunk: i64) {
        let total = session.total_size.load(Ordering::Acquire);
        if total == 0 {
            return;
        }
        let max_chunk = (total - 1) / self.tuning.chunk_size;
        for offset in 1..=self.tuning.prefetch_ahead {
            let idx = (current_chunk + offset as i64) as u64;
            if idx > max_chunk {
                break;
            }
            if session.inflight.contains_key(&idx) {
                continue;
            }
            let proxy = Arc::clone(self);
            let sess = Arc::clone(session);
            tokio::spawn(async move {
                let already = {
                    let cache = sess.cache.lock().await;
                    cache.chunks.contains_key(&idx)
                };
                if !already {
                    let _ = proxy.get_or_fetch_chunk(&sess, idx).await;
                }
            });
        }
    }
}

async fn handle_stream_request(
    State(proxy): State<Arc<LocalStreamProxy>>,
    Path(token_and_ext): Path<String>,
    method: Method,
    headers: HeaderMap,
) -> Response {
    if method != Method::GET && method != Method::HEAD {
        return simple_response(StatusCode::METHOD_NOT_ALLOWED, "Method Not Allowed");
    }

    let token = token_and_ext.split('.').next().unwrap_or("");
    let Some(session) = proxy.sessions.get(token).map(|s| Arc::clone(s.value())) else {
        return simple_response(StatusCode::NOT_FOUND, "Stream Expired");
    };
    session.last_access_ms.store(now_ms(), Ordering::Relaxed);

    let total = match proxy.ensure_size(&session).await {
        Ok(n) => n,
        Err(_) => return simple_response(StatusCode::BAD_GATEWAY, "Upstream Unavailable"),
    };

    let range_hdr = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
    let (range_start, range_end, is_range) = match parse_range_header(range_hdr, total) {
        Ok(r) => r,
        Err(()) => {
            return Response::builder()
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{total}"))
                .body(Body::empty())
                .unwrap();
        }
    };

    let content_len = range_end - range_start + 1;
    let content_type = session.content_type.read().await.clone();
    let status = if is_range {
        StatusCode::PARTIAL_CONTENT
    } else {
        StatusCode::OK
    };

    let mut builder = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, content_len.to_string());
    if is_range {
        builder = builder.header(
            header::CONTENT_RANGE,
            format!("bytes {range_start}-{range_end}/{total}"),
        );
    }

    if method == Method::HEAD {
        return builder.body(Body::empty()).unwrap();
    }

    // Build async streaming body using cold-head / near-EOF fast-paths + chunked prefetch loop
    let proxy_c = Arc::clone(&proxy);
    let session_c = Arc::clone(&session);
    let body_stream = stream::unfold(
        (range_start, true),
        move |(pos, is_first)| {
            let proxy = Arc::clone(&proxy_c);
            let session = Arc::clone(&session_c);
            async move {
                if pos > range_end {
                    return None;
                }
                let remaining = range_end - pos + 1;

                // Fast-path 1: Cold header 256 KB probe for instant first-frame start
                if is_first && pos == 0 {
                    let has_chunk0 = {
                        let cache = session.cache.lock().await;
                        cache.chunks.contains_key(&0)
                    };
                    if !has_chunk0 {
                        proxy.trigger_prefetch(&session, -1);
                        let fast_end = range_end.min(proxy.tuning.cold_head_bytes - 1);
                        if let Ok(bytes) = proxy.fetch_range_bytes(&session, 0, fast_end).await {
                            let take = (bytes.len() as u64).min(remaining) as usize;
                            let out = bytes.slice(0..take);
                            let next_pos = pos + take as u64;
                            session
                                .last_served_byte
                                .fetch_max(next_pos, Ordering::Relaxed);
                            return Some((Ok::<Bytes, std::io::Error>(out), (next_pos, false)));
                        }
                    }
                }

                // Fast-path 2: Near-EOF seek (MKV Cues / MP4 moov) or small range request
                let near_eof = total > 8 * 1024 * 1024
                    && pos > total.saturating_sub(proxy.tuning.near_eof_window_bytes);
                if is_first && (remaining <= 512 * 1024 || near_eof) {
                    let fast_end = range_end.min(pos + proxy.tuning.chunk_size - 1);
                    if let Ok(bytes) = proxy.fetch_range_bytes(&session, pos, fast_end).await {
                        let take = (bytes.len() as u64).min(remaining) as usize;
                        let out = bytes.slice(0..take);
                        let next_pos = pos + take as u64;
                        session
                            .last_served_byte
                            .fetch_max(next_pos, Ordering::Relaxed);
                        return Some((Ok::<Bytes, std::io::Error>(out), (next_pos, false)));
                    }
                }

                // Standard multi-threaded bounded chunk loop
                let chunk_idx = pos / proxy.tuning.chunk_size;
                {
                    let mut cache = session.cache.lock().await;
                    cache.last_read_chunk = chunk_idx as i64;
                }
                proxy.trigger_prefetch(&session, chunk_idx as i64);

                match proxy.get_or_fetch_chunk(&session, chunk_idx).await {
                    Ok(chunk) => {
                        let offset = (pos - chunk_idx * proxy.tuning.chunk_size) as usize;
                        if offset >= chunk.len() {
                            return None;
                        }
                        let avail = chunk.len() - offset;
                        let need = (avail as u64).min(remaining) as usize;
                        let slice = chunk.slice(offset..offset + need);
                        let next_pos = pos + need as u64;
                        session
                            .last_served_byte
                            .fetch_max(next_pos, Ordering::Relaxed);
                        Some((Ok::<Bytes, std::io::Error>(slice), (next_pos, false)))
                    }
                    Err(e) => Some((
                        Err(std::io::Error::new(
                            std::io::ErrorKind::BrokenPipe,
                            e.to_string(),
                        )),
                        (range_end + 1, false),
                    )),
                }
            }
        },
    );

    builder.body(Body::from_stream(body_stream)).unwrap()
}

fn simple_response(status: StatusCode, msg: &str) -> Response {
    Response::builder()
        .status(status)
        .body(Body::from(msg.to_string()))
        .unwrap()
}

fn parse_total_from_headers(headers: &HeaderMap) -> u64 {
    if let Some(cr) = headers
        .get(header::CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
    {
        if let Some((_, total_str)) = cr.rsplit_once('/') {
            if let Ok(n) = total_str.trim().parse::<u64>() {
                return n;
            }
        }
    }
    headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(0)
}

pub fn parse_range_header(range_hdr: Option<&str>, total: u64) -> std::result::Result<(u64, u64, bool), ()> {
    if total == 0 {
        return Err(());
    }
    let Some(raw) = range_hdr else {
        return Ok((0, total - 1, false));
    };
    let Some(spec) = raw
        .trim()
        .strip_prefix("bytes=")
        .or_else(|| raw.trim().strip_prefix("BYTES="))
    else {
        return Ok((0, total - 1, false));
    };
    let first = spec.split(',').next().unwrap_or("").trim();
    let Some((s_part, e_part)) = first.split_once('-') else {
        return Err(());
    };
    let s_part = s_part.trim();
    let e_part = e_part.trim();

    let (start, end) = if s_part.is_empty() && !e_part.is_empty() {
        let suffix: u64 = e_part.parse().map_err(|_| ())?;
        if suffix == 0 {
            return Err(());
        }
        (total.saturating_sub(suffix), total - 1)
    } else if !s_part.is_empty() {
        let start: u64 = s_part.parse().map_err(|_| ())?;
        let end = if e_part.is_empty() {
            total - 1
        } else {
            e_part.parse::<u64>().map_err(|_| ())?.min(total - 1)
        };
        (start, end)
    } else {
        return Err(());
    };

    if start >= total || end < start {
        return Err(());
    }
    Ok((start, end, true))
}

fn guess_content_type(ext: &str) -> &'static str {
    match ext {
        // Video
        "mp4" | "m4v" => "video/mp4",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "ts" | "m2ts" => "video/mp2t",
        "mov" => "video/quicktime",
        "avi" => "video/x-msvideo",
        "wmv" => "video/x-ms-wmv",
        "flv" => "video/x-flv",
        // Audio / Music / Audiobook
        "flac" => "audio/flac",
        "mp3" => "audio/mpeg",
        "m4a" | "m4b" | "alac" => "audio/mp4",
        "aac" => "audio/aac",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "opus" => "audio/opus",
        "wma" => "audio/x-ms-wma",
        "ape" => "audio/x-ape",
        "dsf" | "dff" => "audio/x-dsf",
        // Subtitles / Lyrics
        "srt" => "application/x-subrip; charset=utf-8",
        "ass" | "ssa" => "text/x-ssa; charset=utf-8",
        "vtt" => "text/vtt; charset=utf-8",
        "lrc" => "text/plain; charset=utf-8",
        // Books / Comics / Images
        "epub" => "application/epub+zip",
        "pdf" => "application/pdf",
        "cbz" => "application/vnd.comicbook+zip",
        "cbr" => "application/vnd.comicbook-rar",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "iso" => "application/octet-stream",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::AccountStatus;
    use async_trait::async_trait;
    use axum::routing::get;
    use std::collections::BTreeMap;
    use std::sync::atomic::AtomicUsize;

    struct RefreshingMockProvider {
        fresh_url: String,
        calls: AtomicUsize,
    }

    #[async_trait]
    impl StorageProvider for RefreshingMockProvider {
        fn provider_id(&self) -> &str {
            "mock"
        }
        fn account_id(&self) -> &str {
            "m1"
        }
        async fn list_dir(&self, _node_id: &str) -> Result<Vec<RemoteEntry>> {
            Ok(vec![])
        }
        async fn resolve_stream(&self, entry: &RemoteEntry, force_refresh: bool) -> Result<ResolvedStream> {
            assert!(force_refresh, "403/412 recovery must call resolve_stream(force_refresh=true)");
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(ResolvedStream {
                url: self.fresh_url.clone(),
                headers: BTreeMap::new(),
                content_length: Some(entry.size),
                expires_at_ms: now_ms() + 600_000,
                is_hls: false,
                fallback_variants: vec![],
            })
        }
        async fn health_check(&self) -> Result<AccountStatus> {
            unimplemented!()
        }
    }

    #[tokio::test]
    async fn proxy_multi_stream_range_and_412_auto_refresh_recovery() {
        // Deterministic 1.2 MB test payload
        let payload: Vec<u8> = (0..(1200 * 1024usize)).map(|i| (i % 251) as u8).collect();
        let payload_arc = Arc::new(payload.clone());

        let app = Router::new()
            .route(
                "/expired.mkv",
                get(|| async { (StatusCode::PRECONDITION_FAILED, "412 link expired") }),
            )
            .route(
                "/fresh.mkv",
                get({
                    let data = Arc::clone(&payload_arc);
                    move |headers: HeaderMap| {
                        let data = Arc::clone(&data);
                        async move {
                            let total = data.len() as u64;
                            let range = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
                            let (s, e, is_r) = parse_range_header(range, total).unwrap();
                            let slice = data[s as usize..=e as usize].to_vec();
                            let mut b = Response::builder()
                                .status(if is_r { StatusCode::PARTIAL_CONTENT } else { StatusCode::OK })
                                .header(header::CONTENT_LENGTH, slice.len().to_string());
                            if is_r {
                                b = b.header(header::CONTENT_RANGE, format!("bytes {s}-{e}/{total}"));
                            }
                            b.body(Body::from(slice)).unwrap()
                        }
                    }
                }),
            );

        let up_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let up_addr = up_listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(up_listener, app).await.unwrap();
        });

        let mut tuning = ProxyTuning::default();
        tuning.chunk_size = 256 * 1024; // 256 KB chunks for fast test
        tuning.cold_head_bytes = 64 * 1024;
        let proxy = LocalStreamProxy::new(tuning).unwrap();
        proxy.start("127.0.0.1:0").await.unwrap();

        let provider = Arc::new(RefreshingMockProvider {
            fresh_url: format!("http://{up_addr}/fresh.mkv"),
            calls: AtomicUsize::new(0),
        });

        let entry1 = RemoteEntry {
            provider: "mock".into(),
            account_id: "m1".into(),
            node_id: "f1".into(),
            pick_code: None,
            name: "Movie.4K.REMUX.mkv".into(),
            path: "/Movie.4K.REMUX.mkv".into(),
            size: payload.len() as u64,
            is_dir: false,
            updated_at_ms: 0,
            disc_type: None,
        };
        let expired_stream = ResolvedStream {
            url: format!("http://{up_addr}/expired.mkv"),
            headers: BTreeMap::new(),
            content_length: Some(payload.len() as u64),
            expires_at_ms: now_ms() + 60_000,
            is_hls: false,
            fallback_variants: vec![],
        };

        let (tok1, url1) = proxy
            .register_stream(entry1.clone(), expired_stream, Some(provider.clone()))
            .await
            .unwrap();

        // Register a second concurrent stream and confirm tok1 is NOT evicted!
        let fresh_stream2 = ResolvedStream {
            url: format!("http://{up_addr}/fresh.mkv"),
            headers: BTreeMap::new(),
            content_length: Some(payload.len() as u64),
            expires_at_ms: now_ms() + 60_000,
            is_hls: false,
            fallback_variants: vec![],
        };
        let (_tok2, _url2) = proxy
            .register_stream(entry1, fresh_stream2, None)
            .await
            .unwrap();
        assert_eq!(proxy.active_stream_count(), 2);

        // Request full stream on tok1 -> hits 412 -> auto-refreshes -> returns exact payload!
        let client = Client::new();
        let resp = client.get(&url1).send().await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let got = resp.bytes().await.unwrap();
        assert_eq!(got.as_ref(), payload.as_slice());
        assert_eq!(provider.calls.load(Ordering::SeqCst), 1);

        // Verify Range 206 partial request & 416 out-of-range
        let partial = client
            .get(&url1)
            .header(header::RANGE, "bytes=1000-2023")
            .send()
            .await
            .unwrap();
        assert_eq!(partial.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(partial.bytes().await.unwrap().as_ref(), &payload[1000..=2023]);

        let oob = client
            .get(&url1)
            .header(header::RANGE, "bytes=99999999-")
            .send()
            .await
            .unwrap();
        assert_eq!(oob.status(), StatusCode::RANGE_NOT_SATISFIABLE);

        // Verify telemetry recorded refresh & 100% progress
        let tel = proxy.telemetry(&tok1).unwrap();
        assert_eq!(tel.refresh_count, 1);
        assert!((tel.progress_ratio - 1.0).abs() < 1e-6);
    }
}
