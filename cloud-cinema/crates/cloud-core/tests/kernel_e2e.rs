//! End-to-end kernel integration test verifying all `cloud-core` subsystems wired together:
//! ProviderRegistry (Quark + 115 + Local/STRM + ExternalPlugin) -> Anti-censorship Parser ->
//! SQLite Multi-Source + Dual-Layer Tags -> Episode NFO Export -> LocalStreamProxy (412 auto-refresh) ->
//! Selectable Player Command Builder -> Playback Progress & Auto-Watched Sync.

use axum::{
    body::Body,
    http::{header, HeaderMap, StatusCode},
    response::Response,
    routing::{get, post},
    Json, Router,
};
use cloud_core::crypto::CredentialCipher;
use cloud_core::db::{Database, EpisodeRow, MediaFileRow, MediaItemRow};
use cloud_core::models::{MediaKind, RemoteEntry, ResolvedStream};
use cloud_core::player::{build_launch_command, LaunchRequest, PlayerFramework, PlayerSettings};
use cloud_core::providers::external_plugin::{ExternalPluginConfig, ExternalPluginProvider};
use cloud_core::providers::local_strm::LocalStrmProvider;
use cloud_core::providers::quark::{QuarkConfig, QuarkProvider};
use cloud_core::providers::{ProviderRegistry, StorageProvider};
use cloud_core::proxy::{parse_range_header, LocalStreamProxy, ProxyTuning};
use cloud_core::scraper::nfo::{parse_episode_nfo, serialize_episode_nfo};
use cloud_core::scraper::parser::parse_media_filename;
use cloud_core::scraper::tmdb::TmdbClient;
use provider_plugin_sdk::{HealthResponse, ListRequest, ListResponse, PluginRemoteEntry};
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::net::TcpListener;

#[tokio::test]
async fn kernel_end_to_end_pipeline() {
    // 1. Vault encrypts & decrypts account cookie
    let vault = CredentialCipher::from_passphrase("master-key");
    let enc_cookie = vault.encrypt("__pus=ok; __puus=v1").unwrap();
    let dec_cookie = vault.decrypt(&enc_cookie).unwrap();
    assert_eq!(dec_cookie, "__pus=ok; __puus=v1");

    // 2. Spin up mock Quark + TMDB + External AGPL-3.0 Plugin + Upstream CDN (1st 412 -> 2nd OK)
    let media_bytes: Vec<u8> = (0..(512 * 1024usize)).map(|i| (i % 199) as u8).collect();
    let media_arc = Arc::new(media_bytes.clone());
    let dl_calls = Arc::new(AtomicUsize::new(0));
    let dl_calls_c = Arc::clone(&dl_calls);

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mock_addr = listener.local_addr().unwrap();
    let mock_base = format!("http://{mock_addr}");
    let mock_base_c = mock_base.clone();

    let app = Router::new()
        .route(
            "/1/clouddrive/file/sort",
            get(|| async {
                Json(json!({
                    "status": 200, "code": 0,
                    "data": { "list": [{
                        "fid": "q_ep14",
                        "file_name": "EP14.2160p.REMUX.DV.Atmos.中英双字.mkv",
                        "size": 524288u64,
                        "file": true, "dir": false
                    }]},
                    "metadata": { "_total": 1 }
                }))
            }),
        )
        .route(
            "/1/clouddrive/config",
            get(|| async { Json(json!({ "status": 200, "code": 0, "data": {} })) }),
        )
        .route(
            "/1/clouddrive/file/download",
            post(move || {
                let c = Arc::clone(&dl_calls_c);
                let base = mock_base_c.clone();
                async move {
                    let n = c.fetch_add(1, Ordering::SeqCst);
                    let target = if n == 0 {
                        format!("{base}/cdn/stale.mkv")
                    } else {
                        format!("{base}/cdn/fresh.mkv")
                    };
                    Json(json!({
                        "status": 200, "code": 0,
                        "data": [{ "fid": "q_ep14", "download_url": target, "size": 524288u64 }]
                    }))
                }
            }),
        )
        .route(
            "/cdn/stale.mkv",
            get(|| async { (StatusCode::PRECONDITION_FAILED, "expired") }),
        )
        .route(
            "/cdn/fresh.mkv",
            get({
                let data = Arc::clone(&media_arc);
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
        )
        .route(
            "/tmdb/tv/1396/season/1",
            get(|| async {
                Json(json!({
                    "episodes": [{
                        "episode_number": 14,
                        "name": "高能回",
                        "overview": "全季名场面。",
                        "still_path": "/s1e14.jpg",
                        "air_date": "2026-01-01",
                        "runtime": 50,
                        "vote_average": 9.6,
                        "crew": [{ "job": "Director", "name": "Demo Director" }],
                        "guest_stars": [{ "name": "Guest Star A" }]
                    }]
                }))
            }),
        )
        .route(
            "/provider/health",
            get(|| async {
                Json(HealthResponse {
                    protocol_version: "1.0".into(),
                    plugin_name: "providers-extra".into(),
                    plugin_version: "0.1.0".into(),
                    license: "AGPL-3.0".into(),
                    providers: vec!["uc".into(), "123".into()],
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
                        node_id: "uc_1".into(),
                        pick_code: None,
                        name: "EP14.4K.mkv".into(),
                        path: "/EP14.4K.mkv".into(),
                        size: 524288,
                        is_dir: false,
                        updated_at_ms: 0,
                    }],
                    updated_credential: None,
                })
            }),
        );

    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    // 3. Register Quark + ExternalPlugin (UC) + LocalStrm in ProviderRegistry
    let registry = ProviderRegistry::new();
    let mut q_cfg = QuarkConfig::new("q_main", dec_cookie);
    q_cfg.drive_api_base = format!("{mock_base}/1/clouddrive");
    q_cfg.pan_api_base = mock_base.clone();
    let quark = Arc::new(QuarkProvider::new(q_cfg).unwrap());
    registry.register(quark.clone());

    let ext_uc = Arc::new(
        ExternalPluginProvider::new(ExternalPluginConfig {
            provider_id: "uc".into(),
            account_id: "uc_main".into(),
            endpoint_url: mock_base.clone(),
            bearer_token: "tok".into(),
            credential: "uc_cookie".into(),
        })
        .unwrap(),
    );
    registry.register(ext_uc.clone());

    let tmp_local = tempfile::tempdir().unwrap();
    let local = Arc::new(LocalStrmProvider::new("local_main", tmp_local.path()));
    registry.register(local);
    assert_eq!(registry.list_keys().len(), 3);

    // 4. Scan Quark + Parse anti-censorship parent dir + TMDB batch scrape
    let entries = quark.list_dir("0").await.unwrap();
    assert_eq!(entries.len(), 1);
    let parsed = parse_media_filename(&entries[0].name, Some("绝丨命丨毒丨师 4K修复版"));
    assert_eq!(parsed.clean_title, "绝命毒师");
    assert_eq!(parsed.episode, Some(14));
    assert!(parsed.tech_badges.contains(&"杜比视界".to_string()));

    let tmdb = TmdbClient::new("k", "zh-CN")
        .unwrap()
        .with_api_base(format!("{mock_base}/tmdb"));
    let mut ep_meta = tmdb.fetch_season_episodes(1396, 1).await.unwrap().remove(0);
    for badge in &parsed.tech_badges {
        ep_meta.tags.push(badge.clone());
    }
    ep_meta.tags.push("夸克直连".into());

    // 5. Persist into SQLite with dual-layer tags & multi-source files + export episode NFO
    let db = Database::open_in_memory().unwrap();
    db.upsert_media_item(&MediaItemRow {
        id: "tv_1".into(),
        kind: MediaKind::Tv,
        tmdb_id: Some(1396),
        title: parsed.clean_title.clone(),
        year: Some(2008),
        overview: Some("Series overview".into()),
        manual_locked: false,
    })
    .unwrap();
    db.upsert_episode(&EpisodeRow {
        id: "ep_1_14".into(),
        media_id: "tv_1".into(),
        season_number: 1,
        episode_number: 14,
        title: ep_meta.title.clone(),
        overview: ep_meta.overview.clone(),
        still_local: ep_meta.still_url.clone(),
        rating: ep_meta.rating,
        watched: false,
        position_sec: 0,
        duration_sec: 3000,
    })
    .unwrap();
    db.attach_media_file(&MediaFileRow {
        id: "f_quark".into(),
        episode_id: "ep_1_14".into(),
        source_id: "q_main".into(),
        provider: "quark".into(),
        remote_id: entries[0].node_id.clone(),
        file_name: entries[0].name.clone(),
        file_size: entries[0].size,
        disc_type: Some("remux".into()),
        mpls_playlist: None,
    })
    .unwrap();

    for t in &ep_meta.tags {
        db.add_episode_tag("ep_1_14", t, "scraped", "scraped").unwrap();
    }
    assert!(db.find_episodes_by_tag("高分神回").unwrap().contains(&"ep_1_14".to_string()));
    assert!(db.find_episodes_by_tag("夸克直连").unwrap().contains(&"ep_1_14".to_string()));

    let nfo_xml = serialize_episode_nfo(&ep_meta).unwrap();
    let nfo_back = parse_episode_nfo(&nfo_xml).unwrap();
    assert!(nfo_back.tags.contains(&"夸克直连".to_string()));

    // 6. Stream via LocalStreamProxy -> stale 412 -> singleflight auto-refresh -> exact bytes!
    let mut tuning = ProxyTuning::default();
    tuning.chunk_size = 128 * 1024;
    tuning.cold_head_bytes = 32 * 1024;
    let proxy = LocalStreamProxy::new(tuning).unwrap();
    proxy.start("127.0.0.1:0").await.unwrap();

    let initial: ResolvedStream = quark.resolve_stream(&entries[0], false).await.unwrap();
    let (tok, local_url) = proxy
        .register_stream(entries[0].clone(), initial, Some(quark.clone()))
        .await
        .unwrap();

    let fetched = reqwest::Client::new()
        .get(&local_url)
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    assert_eq!(fetched.as_ref(), media_bytes.as_slice());
    assert_eq!(proxy.telemetry(&tok).unwrap().refresh_count, 1);

    // 7. Build PotPlayer launch command & record >=90% watched progress
    let cmd = build_launch_command(
        &PlayerSettings {
            framework: PlayerFramework::PotPlayer,
            ..Default::default()
        },
        &LaunchRequest {
            target: local_url,
            title: format!("{} S01E14 · {}", parsed.clean_title, ep_meta.title),
            start_sec: 120,
            subtitle_paths: vec![],
            is_bluray_disc_root: false,
            session_id: "e2e_1".into(),
        },
    )
    .unwrap();
    assert_eq!(cmd.program, "PotPlayerMini64.exe");
    assert!(cmd.args.contains(&"/seek=00:02:00".to_string()));

    let watched = db.update_playback_progress("ep_1_14", 2750, 3000, 90).unwrap();
    assert!(watched);

    // 8. Verify ExternalPlugin (AGPL-3.0 sidecar mock) lists files cleanly alongside MIT core
    let uc_files: Vec<RemoteEntry> = ext_uc.list_dir("0").await.unwrap();
    assert_eq!(uc_files.len(), 1);
    assert_eq!(uc_files[0].provider, "uc");
    let _unused: BTreeMap<String, String> = BTreeMap::new();
}
