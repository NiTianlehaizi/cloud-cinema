//! Deterministic `/stream/{provider}/{account_id}/{node_id}` handler bridging `.strm` URLs
//! to `LocalStreamProxy` (multi-threaded 2MB Range prefetch + 403/412 auto-refresh) or
//! local filesystem Range streaming.

use crate::state::BridgeState;
use axum::{
    body::Body,
    extract::{Path, Query, State},
    http::{header, HeaderMap, Method, StatusCode},
    response::Response,
};
use cloud_core::models::{now_ms, RemoteEntry};
use cloud_core::proxy::parse_range_header;
use serde::Deserialize;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

#[derive(Debug, Deserialize)]
pub struct StreamQuery {
    pub pick_code: Option<String>,
    pub name: Option<String>,
    pub path: Option<String>,
    pub size: Option<u64>,
}

pub async fn handle_bridge_stream(
    State(state): State<Arc<BridgeState>>,
    Path((provider_id, account_id, node_id_raw)): Path<(String, String, String)>,
    Query(q): Query<StreamQuery>,
    method: Method,
    headers: HeaderMap,
) -> Response {
    if method != Method::GET && method != Method::HEAD {
        return text_error(StatusCode::METHOD_NOT_ALLOWED, "Method Not Allowed");
    }

    let decoded_node = urlencoding::decode(&node_id_raw)
        .map(|s| s.into_owned())
        .unwrap_or(node_id_raw);

    // Strip synthetic extension suffix if the caller appended `.mkv`/`.mp4` onto an opaque fid
    let (node_id, inferred_name) = if let Some(explicit_name) = &q.name {
        (decoded_node.clone(), explicit_name.clone())
    } else {
        (decoded_node.clone(), decoded_node.clone())
    };

    // Fast path for local files (e.g., local demo / local mounted files exposed via /stream/local/...)
    if provider_id == "local" {
        let local_path = q.path.as_deref().unwrap_or(&node_id);
        let p = PathBuf::from(local_path);
        if p.is_file() {
            return serve_local_file_range(&p, method, &headers).await;
        }
    }

    let Some(provider) = state.registry.get(&provider_id, &account_id) else {
        return text_error(
            StatusCode::NOT_FOUND,
            &format!("Provider not registered: {provider_id}:{account_id}"),
        );
    };

    let cache_key = format!(
        "{provider_id}:{account_id}:{node_id}:{}",
        q.pick_code.as_deref().unwrap_or("")
    );

    let proxy_url = if let Some((_tok, cached_url)) = state.lookup_cached_stream_url(&cache_key) {
        cached_url
    } else {
        let entry = RemoteEntry {
            provider: provider_id.clone(),
            account_id: account_id.clone(),
            node_id: node_id.clone(),
            pick_code: q.pick_code.clone(),
            name: inferred_name,
            path: q.path.clone().unwrap_or_else(|| format!("/{node_id}")),
            size: q.size.unwrap_or(0),
            is_dir: false,
            updated_at_ms: 0,
            disc_type: None,
        };

        let resolved = match provider.resolve_stream(&entry, false).await {
            Ok(r) => r,
            Err(e) => {
                return text_error(
                    StatusCode::BAD_GATEWAY,
                    &format!("Failed to resolve upstream stream: {e}"),
                );
            }
        };

        // If resolved URL points to a local file on disk, stream directly with full Range support
        let resolved_path = PathBuf::from(&resolved.url);
        if !resolved.url.starts_with("http://")
            && !resolved.url.starts_with("https://")
            && resolved_path.is_file()
        {
            return serve_local_file_range(&resolved_path, method, &headers).await;
        }

        match state
            .proxy
            .register_stream(entry, resolved, Some(provider))
            .await
        {
            Ok((tok, url)) => {
                state
                    .stream_token_cache
                    .insert(cache_key, (tok, url.clone(), now_ms()));
                url
            }
            Err(e) => {
                return text_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    &format!("Proxy registration failed: {e}"),
                );
            }
        }
    };

    // Forward client's HTTP GET/HEAD + Range directly to our internal LocalStreamProxy
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let req_method = if method == Method::HEAD {
        reqwest::Method::HEAD
    } else {
        reqwest::Method::GET
    };
    let mut fwd = client.request(req_method, &proxy_url);
    if let Some(range) = headers.get(header::RANGE) {
        fwd = fwd.header(header::RANGE, range);
    }

    match fwd.send().await {
        Ok(up) => {
            let status = up.status();
            let mut builder = Response::builder().status(status);
            for key in [
                header::CONTENT_TYPE,
                header::CONTENT_LENGTH,
                header::CONTENT_RANGE,
                header::ACCEPT_RANGES,
            ] {
                if let Some(val) = up.headers().get(&key) {
                    builder = builder.header(key, val);
                }
            }
            if method == Method::HEAD {
                builder.body(Body::empty()).unwrap()
            } else {
                builder
                    .body(Body::from_stream(up.bytes_stream()))
                    .unwrap()
            }
        }
        Err(e) => text_error(StatusCode::BAD_GATEWAY, &format!("Local proxy error: {e}")),
    }
}

pub async fn serve_local_file_range(
    path: &PathBuf,
    method: Method,
    headers: &HeaderMap,
) -> Response {
    let meta = match tokio::fs::metadata(path).await {
        Ok(m) => m,
        Err(_) => return text_error(StatusCode::NOT_FOUND, "Local file not found"),
    };
    let total = meta.len();
    let range_hdr = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
    let (start, end, is_range) = match parse_range_header(range_hdr, total) {
        Ok(r) => r,
        Err(()) => {
            return Response::builder()
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{total}"))
                .body(Body::empty())
                .unwrap();
        }
    };

    let len = end - start + 1;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let ctype = match ext.as_str() {
        // Video
        "mp4" | "m4v" => "video/mp4",
        "mkv" => "video/x-matroska",
        "ts" | "m2ts" => "video/mp2t",
        "webm" => "video/webm",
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
        // Subtitles / Lyrics / Books
        "srt" => "application/x-subrip; charset=utf-8",
        "ass" | "ssa" => "text/x-ssa; charset=utf-8",
        "vtt" => "text/vtt; charset=utf-8",
        "lrc" => "text/plain; charset=utf-8",
        "epub" => "application/epub+zip",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    };

    let mut builder = Response::builder()
        .status(if is_range {
            StatusCode::PARTIAL_CONTENT
        } else {
            StatusCode::OK
        })
        .header(header::CONTENT_TYPE, ctype)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, len.to_string());
    if is_range {
        builder = builder.header(
            header::CONTENT_RANGE,
            format!("bytes {start}-{end}/{total}"),
        );
    }

    if method == Method::HEAD {
        return builder.body(Body::empty()).unwrap();
    }

    let mut file = match tokio::fs::File::open(path).await {
        Ok(f) => f,
        Err(_) => return text_error(StatusCode::INTERNAL_SERVER_ERROR, "Failed to open file"),
    };
    if file.seek(std::io::SeekFrom::Start(start)).await.is_err() {
        return text_error(StatusCode::INTERNAL_SERVER_ERROR, "Seek failed");
    }

    let limited = file.take(len);
    let stream = futures::stream::unfold(limited, |mut r| async move {
        let mut buf = vec![0u8; 64 * 1024];
        match r.read(&mut buf).await {
            Ok(0) => None,
            Ok(n) => {
                buf.truncate(n);
                Some((Ok::<bytes::Bytes, std::io::Error>(bytes::Bytes::from(buf)), r))
            }
            Err(e) => Some((Err(e), r)),
        }
    });
    builder.body(Body::from_stream(stream)).unwrap()
}

fn text_error(status: StatusCode, msg: &str) -> Response {
    Response::builder()
        .status(status)
        .body(Body::from(msg.to_string()))
        .unwrap()
}
