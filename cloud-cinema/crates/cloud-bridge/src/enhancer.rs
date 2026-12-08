//! Jellyfin Web Enhancer assets (`/assets/cloud-jellyfin-enhancer.js`, `.css`, `.user.js`).
//!
//! Features injected cleanly into stock Jellyfin Web (no server binary fork required):
//! 1. Episode-level Tag Chips (`item.Tags`) rendered directly on Season episode rows & Episode detail pages
//! 2. Unwatched Episode Spoiler Blur toggle (blurs unwatched episode stills & plot until hover/click)
//! 3. Floating 5-Player Framework Switcher (`PotPlayer` / `mpv` / `VLC` / `KMPlayer` / `内置 libmpv` / `网页原生`)
//! 4. Play click interceptor calling `POST http://127.0.0.1:19800/api/jellyfin/play` with real-time Jellyfin progress sync

use axum::{
    http::{header, StatusCode},
    response::Response,
};

pub const ENHANCER_CSS: &str = r#"
/* CloudBridge Jellyfin Enhancer — Episode Tags + Spoiler Blur + 5-Player Selector */
.cb-dock {
  position: fixed;
  right: 18px;
  bottom: 18px;
  z-index: 99999;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 12px;
  border-radius: 999px;
  background: rgba(18, 22, 32, 0.88);
  backdrop-filter: blur(14px);
  border: 1px solid rgba(255, 255, 255, 0.14);
  box-shadow: 0 10px 30px rgba(0, 0, 0, 0.45);
  color: #f1f5f9;
  font-family: "Segoe UI", system-ui, -apple-system, sans-serif;
  font-size: 12px;
}
.cb-dock select, .cb-dock button, .cb-dock a {
  background: rgba(255, 255, 255, 0.08);
  color: #f8fafc;
  border: 1px solid rgba(255, 255, 255, 0.15);
  border-radius: 999px;
  padding: 4px 10px;
  font-size: 12px;
  cursor: pointer;
  text-decoration: none;
  outline: none;
}
.cb-dock select option {
  background: #0f172a;
  color: #f8fafc;
}
.cb-dock button.cb-active {
  background: #f59e0b;
  color: #0b1120;
  border-color: #f59e0b;
  font-weight: 600;
}
.cb-ep-tags {
  display: flex;
  flex-wrap: wrap;
  gap: 5px;
  margin-top: 6px;
}
.cb-tag {
  display: inline-flex;
  align-items: center;
  padding: 2px 8px;
  border-radius: 999px;
  font-size: 11px;
  font-weight: 600;
  letter-spacing: 0.2px;
  border: 1px solid transparent;
}
.cb-tag-tech { background: rgba(56, 189, 248, 0.16); color: #7dd3fc; border-color: rgba(56, 189, 248, 0.35); }
.cb-tag-source { background: rgba(245, 158, 11, 0.18); color: #fcd34d; border-color: rgba(245, 158, 11, 0.4); }
.cb-tag-highlight { background: rgba(244, 63, 94, 0.2); color: #fda4af; border-color: rgba(244, 63, 94, 0.4); }
.cb-tag-default { background: rgba(148, 163, 184, 0.18); color: #e2e8f0; border-color: rgba(148, 163, 184, 0.3); }

body.cb-spoiler-blur .listItem[data-type="Episode"]:not(.played) .listItemImage,
body.cb-spoiler-blur .card[data-type="Episode"] .cardImageContainer:not(:has(.playedIndicator)) {
  filter: blur(14px);
  transition: filter 0.25s ease;
}
body.cb-spoiler-blur .listItem[data-type="Episode"]:hover .listItemImage,
body.cb-spoiler-blur .card[data-type="Episode"]:hover .cardImageContainer {
  filter: blur(0);
}
.cb-toast {
  position: fixed;
  right: 18px;
  bottom: 70px;
  z-index: 100000;
  padding: 10px 14px;
  border-radius: 10px;
  background: rgba(15, 23, 42, 0.94);
  border: 1px solid rgba(245, 158, 11, 0.5);
  color: #fef3c7;
  font-size: 13px;
  box-shadow: 0 8px 24px rgba(0, 0, 0, 0.45);
}
"#;

pub const ENHANCER_JS: &str = r#"
(function () {
  if (window.__CLOUD_BRIDGE_ENHANCER_LOADED__) return;
  window.__CLOUD_BRIDGE_ENHANCER_LOADED__ = true;

  const BRIDGE_BASE = (window.CLOUD_BRIDGE_URL || "http://127.0.0.1:19800").replace(/\/$/, "");
  const LS_PLAYER_KEY = "cb_selected_player";
  const LS_SPOILER_KEY = "cb_spoiler_blur";

  const state = {
    player: localStorage.getItem(LS_PLAYER_KEY) || "pot_player",
    spoilerBlur: localStorage.getItem(LS_SPOILER_KEY) === "1",
    tagCache: new Map(),
  };

  function injectCss() {
    if (document.getElementById("cb-enhancer-css")) return;
    const link = document.createElement("link");
    link.id = "cb-enhancer-css";
    link.rel = "stylesheet";
    link.href = BRIDGE_BASE + "/assets/cloud-jellyfin-enhancer.css";
    document.head.appendChild(link);
  }

  function showToast(msg, ms = 3200) {
    const el = document.createElement("div");
    el.className = "cb-toast";
    el.textContent = msg;
    document.body.appendChild(el);
    setTimeout(() => el.remove(), ms);
  }

  function getJellyfinAuth() {
    try {
      if (window.ApiClient) {
        return {
          serverUrl: window.ApiClient.serverAddress(),
          apiKey: window.ApiClient.accessToken(),
          userId: window.ApiClient.getCurrentUserId(),
        };
      }
      const raw = localStorage.getItem("jellyfin_credentials");
      if (raw) {
        const creds = JSON.parse(raw);
        const srv = (creds.Servers && creds.Servers[0]) || null;
        if (srv) {
          return {
            serverUrl: window.location.origin,
            apiKey: srv.AccessToken || "",
            userId: srv.UserId || "",
          };
        }
      }
    } catch (_) {}
    return { serverUrl: window.location.origin, apiKey: "", userId: "" };
  }

  function classifyTag(tag) {
    const t = String(tag || "");
    if (/夸克|115|OpenList|WebDAV|UC|123|139|迅雷|本地|直连/i.test(t)) return "cb-tag-source";
    if (/4K|1080|REMUX|BDMV|ISO|杜比|HDR|Atmos|TrueHD|DTS|中字|弹幕/i.test(t)) return "cb-tag-tech";
    if (/神回|高分|季终|特别篇|OVA|OAD|SP/i.test(t)) return "cb-tag-highlight";
    return "cb-tag-default";
  }

  async function fetchItemDetails(itemId, bypassCache = false) {
    if (!bypassCache && state.tagCache.has(itemId)) return state.tagCache.get(itemId);
    const auth = getJellyfinAuth();
    if (!auth.apiKey || !auth.userId) return null;
    try {
      const url = `${auth.serverUrl}/Users/${auth.userId}/Items/${itemId}?Fields=Tags,Path,MediaSources,Overview,People,RunTimeTicks`;
      const resp = await fetch(url, {
        headers: {
          "Authorization": `MediaBrowser Token="${auth.apiKey}"`,
          "X-Emby-Token": auth.apiKey
        }
      });
      if (!resp.ok) return null;
      const item = await resp.json();
      state.tagCache.set(itemId, item);
      return item;
    } catch (_) {
      return null;
    }
  }

  async function jfGetJson(path, auth) {
    const resp = await fetch(`${auth.serverUrl}${path}`, {
      headers: {
        "Authorization": `MediaBrowser Token="${auth.apiKey}"`,
        "X-Emby-Token": auth.apiKey
      }
    });
    if (!resp.ok) return null;
    return await resp.json();
  }

  // If the user clicked Play on a Series / Season / BoxSet / Folder container,
  // resolve it to the exact NextUp or first unwatched Episode instead of sending a container ID!
  async function resolvePlayableItem(item, auth) {
    if (!item) return null;
    const t = item.Type || "";
    if (t === "Series") {
      const nextUp = await jfGetJson(
        `/Shows/NextUp?SeriesId=${encodeURIComponent(item.Id)}&UserId=${encodeURIComponent(auth.userId)}&Limit=1&Fields=Path,MediaSources,Tags,RunTimeTicks,Overview`,
        auth
      );
      if (nextUp && Array.isArray(nextUp.Items) && nextUp.Items.length > 0) {
        return nextUp.Items[0];
      }
      const eps = await jfGetJson(
        `/Shows/${encodeURIComponent(item.Id)}/Episodes?UserId=${encodeURIComponent(auth.userId)}&Fields=Path,MediaSources,Tags,RunTimeTicks,Overview`,
        auth
      );
      if (eps && Array.isArray(eps.Items) && eps.Items.length > 0) {
        return eps.Items.find((e) => !(e.UserData && e.UserData.Played)) || eps.Items[0];
      }
      return null;
    }
    if (t === "Season") {
      const sid = item.SeriesId || item.ParentId;
      if (sid) {
        const eps = await jfGetJson(
          `/Shows/${encodeURIComponent(sid)}/Episodes?SeasonId=${encodeURIComponent(item.Id)}&UserId=${encodeURIComponent(auth.userId)}&Fields=Path,MediaSources,Tags,RunTimeTicks,Overview`,
          auth
        );
        if (eps && Array.isArray(eps.Items) && eps.Items.length > 0) {
          return eps.Items.find((e) => !(e.UserData && e.UserData.Played)) || eps.Items[0];
        }
      }
      return null;
    }
    if (t === "BoxSet" || t === "Playlist" || t === "Folder" || item.IsFolder) {
      const children = await jfGetJson(
        `/Users/${encodeURIComponent(auth.userId)}/Items?ParentId=${encodeURIComponent(item.Id)}&Recursive=true&IncludeItemTypes=Movie,Episode,Video,MusicVideo&Limit=1&Fields=Path,MediaSources,Tags,RunTimeTicks,Overview`,
        auth
      );
      if (children && Array.isArray(children.Items) && children.Items.length > 0) {
        return children.Items[0];
      }
      return null;
    }
    return item;
  }

  async function renderEpisodeTagsOnPage() {
    const epNodes = document.querySelectorAll(
      '.listItem[data-type="Episode"][data-id], .card[data-type="Episode"][data-id]'
    );
    for (const node of epNodes) {
      if (node.dataset.cbTagsDone === "1") continue;
      node.dataset.cbTagsDone = "1";
      const id = node.getAttribute("data-id");
      if (!id) continue;
      const item = await fetchItemDetails(id);
      if (!item || !Array.isArray(item.Tags) || item.Tags.length === 0) continue;

      const body = node.querySelector(".listItemBody, .cardText, .cardFooter") || node;
      const bar = document.createElement("div");
      bar.className = "cb-ep-tags";
      for (const t of item.Tags) {
        const chip = document.createElement("span");
        chip.className = "cb-tag " + classifyTag(t);
        chip.textContent = t;
        bar.appendChild(chip);
      }
      body.appendChild(bar);
    }

    // Also render on single Episode detail page
    const hash = window.location.hash || "";
    const match = hash.match(/id=([a-f0-9]{32})/i);
    if (match) {
      const detailContainer = document.querySelector(".detailPagePrimaryContent, .itemDetailPage .mainDetailButtons");
      if (detailContainer && detailContainer.dataset.cbDetailId !== match[1]) {
        detailContainer.dataset.cbDetailId = match[1];
        const item = await fetchItemDetails(match[1]);
        if (item && item.Type === "Episode" && Array.isArray(item.Tags) && item.Tags.length > 0) {
          const old = detailContainer.querySelector(".cb-ep-tags");
          if (old) old.remove();
          const bar = document.createElement("div");
          bar.className = "cb-ep-tags";
          for (const t of item.Tags) {
            const chip = document.createElement("span");
            chip.className = "cb-tag " + classifyTag(t);
            chip.textContent = t;
            bar.appendChild(chip);
          }
          detailContainer.appendChild(bar);
        }
      }
    }
  }

  async function launchExternalPlayerForItem(itemId) {
    const auth = getJellyfinAuth();
    // Always bypass cache on Play so we get fresh PlaybackPositionTicks for Resume
    const rawItem = await fetchItemDetails(itemId, true);
    if (!rawItem) {
      showToast("无法获取 Jellyfin 条目信息，请先登录 Jellyfin");
      return false;
    }

    const item = await resolvePlayableItem(rawItem, auth);
    if (!item) {
      showToast(`《${rawItem.Name || itemId}》暂无可播放单集，请确认已完成同步并刷新媒体库`);
      return false;
    }

    // Prefer the exact MediaSource currently selected in Jellyfin's multi-version dropdown!
    let playUrl = "";
    let sources = Array.isArray(item.MediaSources) ? item.MediaSources : [];
    const verSelect = document.querySelector(".selectSource, select.selectSource");
    const selectedSourceId = verSelect && verSelect.value ? verSelect.value : "";
    const ms = (selectedSourceId && sources.find((s) => s.Id === selectedSourceId)) || sources[0] || null;
    if (ms && ms.Path && /^https?:\/\//i.test(ms.Path)) {
      playUrl = ms.Path;
    } else if (item.Path && /^https?:\/\//i.test(item.Path)) {
      playUrl = item.Path;
    } else if (!item.IsFolder) {
      playUrl = `${auth.serverUrl}/Videos/${item.Id}/stream?static=true&api_key=${encodeURIComponent(auth.apiKey)}`;
    } else {
      showToast(`无法解析可播放地址：${item.Name || item.Id}`);
      return false;
    }

    const title = item.SeriesName
      ? `${item.SeriesName} S${String(item.ParentIndexNumber || 1).padStart(2, "0")}E${String(item.IndexNumber || 1).padStart(2, "0")} · ${item.Name || ""}`
      : (item.Name || item.Id);

    const startTicks = (item.UserData && item.UserData.PlaybackPositionTicks) || 0;
    const durationTicks = item.RunTimeTicks || (ms && ms.RunTimeTicks) || 0;
    try {
      const resp = await fetch(BRIDGE_BASE + "/api/jellyfin/play", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          server_url: auth.serverUrl,
          api_key: auth.apiKey,
          user_id: auth.userId,
          item_id: item.Id,
          media_source_id: ms ? ms.Id : item.Id,
          play_url: playUrl,
          title: title,
          start_position_ticks: startTicks,
          duration_ticks: durationTicks,
          subtitle_paths: [],
          is_bluray_disc_root: false,
          framework_override: state.player,
        }),
      });
      const data = await resp.json();
      if (!resp.ok) {
        showToast("拉起播放器失败：" + (data.error || resp.status));
        return false;
      }
      if (data.launched_via_protocol && data.protocol_url) {
        const a = document.createElement("a");
        a.href = data.protocol_url;
        a.style.display = "none";
        document.body.appendChild(a);
        a.click();
        setTimeout(() => a.remove(), 500);
        showToast(`已通过 potplayer:// 唤醒播放《${title}》`, 4200);
      } else {
        const seekHint = startTicks > 0 ? `（续播 ${Math.floor(startTicks / 600000000)}分${Math.floor((startTicks / 10000000) % 60)}秒）` : "";
        showToast(`已调用 ${data.program} 播放《${title}》${seekHint}`, 4200);
      }
      return true;
    } catch (e) {
      showToast("无法连接 CloudBridge (127.0.0.1:19800)：" + e.message);
      return false;
    }
  }

  const NON_VIDEO_TYPES = new Set([
    "Audio",
    "MusicAlbum",
    "MusicArtist",
    "AlbumArtist",
    "AudioBook",
    "Book",
    "Photo",
    "PhotoAlbum",
  ]);

  function setupPlayInterceptor() {
    document.addEventListener(
      "click",
      async (ev) => {
        if (state.player === "web_native") return;
        const btn = ev.target && ev.target.closest
          ? ev.target.closest('[data-action="play"], [data-action="resume"], .btnPlay, .btnResume')
          : null;
        if (!btn) return;

        // Let Jellyfin Web's native player handle Music / Audio / Audiobooks / Books
        const typedNode = btn.closest("[data-type]");
        const domType = (btn.getAttribute("data-type") || (typedNode && typedNode.getAttribute("data-type")) || "").trim();
        if (domType && NON_VIDEO_TYPES.has(domType)) return;
        const mediaType = (btn.getAttribute("data-mediatype") || (typedNode && typedNode.getAttribute("data-mediatype")) || "").trim();
        if (mediaType === "Audio" || mediaType === "Book" || mediaType === "Photo") return;
        if (btn.closest(".nowPlayingBar, .audioPlayer, .musicPage")) return;

        let itemId = btn.getAttribute("data-id");
        if (!itemId) {
          const parent = btn.closest("[data-id]");
          if (parent) itemId = parent.getAttribute("data-id");
        }
        if (!itemId) {
          const m = (window.location.hash || "").match(/id=([a-f0-9]{32})/i);
          if (m) itemId = m[1];
        }
        if (!itemId) return;

        // If we already cached item metadata and know it is Audio/Book, let native player handle it
        const cached = state.tagCache.get(itemId);
        if (cached && (NON_VIDEO_TYPES.has(cached.Type) || cached.MediaType === "Audio" || cached.MediaType === "Book")) {
          return;
        }

        ev.preventDefault();
        ev.stopPropagation();
        ev.stopImmediatePropagation();
        await launchExternalPlayerForItem(itemId);
      },
      true
    );
  }

  function mountDock() {
    if (document.getElementById("cb-dock")) return;
    const dock = document.createElement("div");
    dock.id = "cb-dock";
    dock.className = "cb-dock";
    dock.innerHTML = `
      <span style="font-weight:700;color:#fbbf24;">CloudBridge</span>
      <select id="cb-player-select" title="选择播放框架">
        <option value="pot_player">PotPlayer (默认)</option>
        <option value="mpv">mpv</option>
        <option value="vlc">VLC</option>
        <option value="km_player">KMPlayer</option>
        <option value="builtin_libmpv">内置 libmpv</option>
        <option value="web_native">Jellyfin 原生网页</option>
      </select>
      <button id="cb-spoiler-btn" type="button">防剧透模糊</button>
      <a href="${BRIDGE_BASE}/" target="_blank" rel="noopener">网盘控制台</a>
    `;
    document.body.appendChild(dock);

    const sel = document.getElementById("cb-player-select");
    sel.value = state.player;
    sel.addEventListener("change", () => {
      state.player = sel.value;
      localStorage.setItem(LS_PLAYER_KEY, state.player);
      showToast("播放框架已切换为：" + sel.options[sel.selectedIndex].text);
    });

    const blurBtn = document.getElementById("cb-spoiler-btn");
    const syncBlur = () => {
      document.body.classList.toggle("cb-spoiler-blur", state.spoilerBlur);
      blurBtn.classList.toggle("cb-active", state.spoilerBlur);
    };
    syncBlur();
    blurBtn.addEventListener("click", () => {
      state.spoilerBlur = !state.spoilerBlur;
      localStorage.setItem(LS_SPOILER_KEY, state.spoilerBlur ? "1" : "0");
      syncBlur();
    });
  }

  injectCss();
  const boot = () => {
    mountDock();
    setupPlayInterceptor();
    renderEpisodeTagsOnPage();
    const obs = new MutationObserver(() => {
      renderEpisodeTagsOnPage();
    });
    obs.observe(document.body, { childList: true, subtree: true });
  };

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", boot);
  } else {
    boot();
  }
})();
"#;

pub async fn serve_css() -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/css; charset=utf-8")
        .body(ENHANCER_CSS.into())
        .unwrap()
}

pub async fn serve_js() -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/javascript; charset=utf-8")
        .body(ENHANCER_JS.into())
        .unwrap()
}

pub async fn serve_userscript() -> Response {
    let script = format!(
        "// ==UserScript==\n\
         // @name         CloudBridge Jellyfin Enhancer (Episode Tags + 5 Players)\n\
         // @namespace    https://github.com/NiTianlehaizi/cloud-cinema\n\
         // @version      0.1.0\n\
         // @description  Render Episode Tags, Spoiler Blur, and invoke PotPlayer/mpv/VLC/KMPlayer/libmpv via CloudBridge\n\
         // @match        http://127.0.0.1:8096/*\n\
         // @match        http://localhost:8096/*\n\
         // @grant        none\n\
         // ==/UserScript==\n\
         {ENHANCER_JS}"
    );
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/javascript; charset=utf-8")
        .body(script.into())
        .unwrap()
}
