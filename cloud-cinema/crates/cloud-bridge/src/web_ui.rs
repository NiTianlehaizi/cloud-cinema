//! Built-in Control Panel UI served at `GET /` on `http://127.0.0.1:19800/`.
//! Zero external CDN dependencies — loads instantly on local/offline networks.

use axum::{
    http::{header, StatusCode},
    response::Response,
};

pub async fn serve_dashboard() -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .body(DASHBOARD_HTML.into())
        .unwrap()
}

const DASHBOARD_HTML: &str = r##"<!DOCTYPE html>
<html lang="zh-CN">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width,initial-scale=1" />
<title>CloudBridge 控制台 · 多网盘/OpenList 自定义媒体库与 Jellyfin 导入</title>
<style>
  :root {
    --bg: #0b1020;
    --panel: #131b2e;
    --panel2: #0f1627;
    --border: rgba(148,163,184,0.18);
    --text: #f1f5f9;
    --muted: #94a3b8;
    --accent: #f59e0b;
    --blue: #38bdf8;
    --green: #34d399;
    --red: #fb7185;
    --purple: #a78bfa;
  }
  * { box-sizing: border-box; }
  body {
    margin: 0;
    background: radial-gradient(circle at top right, #1e293b 0%, var(--bg) 52%);
    color: var(--text);
    font-family: "Segoe UI", system-ui, -apple-system, "PingFang SC", "Microsoft YaHei", sans-serif;
    line-height: 1.5;
  }
  .wrap { max-width: 1220px; margin: 0 auto; padding: 24px 20px 72px; }
  header {
    display: flex; flex-wrap: wrap; justify-content: space-between; align-items: center;
    gap: 12px; margin-bottom: 20px; padding-bottom: 16px; border-bottom: 1px solid var(--border);
  }
  h1 { margin: 0; font-size: 23px; display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
  h2 { margin: 0 0 12px; font-size: 16px; color: #f8fafc; display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  h3 { margin: 14px 0 8px; font-size: 13px; color: var(--muted); font-weight: 600; }
  .badge {
    font-size: 11px; padding: 3px 9px; border-radius: 999px; font-weight: 600;
    background: rgba(245,158,11,0.16); color: #fcd34d; border: 1px solid rgba(245,158,11,0.38);
    white-space: nowrap;
  }
  .badge-blue { background: rgba(56,189,248,0.15); color: #7dd3fc; border-color: rgba(56,189,248,0.35); }
  .badge-green { background: rgba(52,211,153,0.15); color: #6ee7b7; border-color: rgba(52,211,153,0.35); }
  .badge-red { background: rgba(251,113,133,0.15); color: #fda4af; border-color: rgba(251,113,133,0.35); }
  .badge-purple { background: rgba(167,139,250,0.15); color: #c4b5fd; border-color: rgba(167,139,250,0.35); }

  .grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(360px, 1fr)); gap: 16px; }
  .card {
    background: rgba(19, 27, 46, 0.9);
    border: 1px solid var(--border);
    border-radius: 14px;
    padding: 18px;
    box-shadow: 0 8px 24px rgba(0,0,0,0.28);
  }
  .full-card { margin-top: 16px; }
  label { display: block; font-size: 12px; color: var(--muted); margin: 8px 0 4px; }
  input, select {
    width: 100%; padding: 9px 11px; border-radius: 8px;
    border: 1px solid var(--border); background: #0f172a; color: var(--text); font-size: 13px;
  }
  input[readonly] { background: #090e1c; color: #7dd3fc; font-family: Consolas, "Courier New", monospace; font-size: 12px; }
  .row { display: flex; gap: 8px; flex-wrap: wrap; align-items: center; }
  .row-nowrap { display: flex; gap: 8px; align-items: center; }
  .grow { flex: 1; min-width: 0; }

  button, .btn {
    display: inline-flex; align-items: center; justify-content: center; gap: 5px;
    padding: 8px 13px; border-radius: 8px; border: 1px solid var(--border);
    background: #1e293b; color: var(--text); cursor: pointer; font-size: 12.5px; font-weight: 600;
    text-decoration: none; white-space: nowrap; transition: opacity .15s, border-color .15s;
  }
  button:hover, .btn:hover { opacity: 0.92; border-color: rgba(148,163,184,0.45); }
  button:disabled { opacity: 0.45; cursor: not-allowed; }
  .btn-primary { background: var(--accent); color: #0b1020; border-color: var(--accent); }
  .btn-blue { background: rgba(56,189,248,0.16); color: #7dd3fc; border-color: rgba(56,189,248,0.42); }
  .btn-green { background: rgba(52,211,153,0.16); color: #6ee7b7; border-color: rgba(52,211,153,0.42); }
  .btn-danger { background: rgba(251,113,133,0.14); color: #fda4af; border-color: rgba(251,113,133,0.35); }
  .btn-sm { padding: 5px 10px; font-size: 12px; }

  .item-row {
    display: flex; justify-content: space-between; align-items: center; gap: 10px; flex-wrap: wrap;
    padding: 10px 12px; border-radius: 10px; background: rgba(15,23,42,0.75);
    border: 1px solid var(--border); margin-top: 8px;
  }
  .lib-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(460px, 1fr)); gap: 14px; margin-top: 12px; }
  .lib-card {
    background: var(--panel2);
    border: 1px solid var(--border);
    border-radius: 12px;
    padding: 14px 16px;
    display: flex; flex-direction: column; gap: 10px;
  }
  .lib-head { display: flex; justify-content: space-between; align-items: flex-start; gap: 8px; flex-wrap: wrap; }
  .lib-title { font-size: 16px; font-weight: 700; display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .path-box {
    background: rgba(2,6,23,0.7); border: 1px solid rgba(56,189,248,0.28);
    border-radius: 10px; padding: 9px 10px;
  }
  .path-label { font-size: 11px; color: var(--muted); margin-bottom: 5px; display: flex; justify-content: space-between; }
  .binding-chips { display: flex; flex-direction: column; gap: 6px; }
  .binding-chip {
    display: flex; justify-content: space-between; align-items: center; gap: 8px;
    padding: 6px 10px; border-radius: 8px; background: rgba(30,41,59,0.65);
    border: 1px solid rgba(148,163,184,0.16); font-size: 12px;
  }
  .binding-meta { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .muted { color: var(--muted); font-size: 12px; }
  .mono { font-family: Consolas, "Courier New", monospace; font-size: 12px; }
  .qr-box {
    margin-top: 10px; padding: 12px; border-radius: 10px; background: #0f172a;
    border: 1px dashed var(--accent); display: none;
  }
  pre {
    background: #070b15; padding: 11px; border-radius: 10px; overflow: auto;
    font-size: 12px; color: #cbd5e1; max-height: 220px; border: 1px solid var(--border);
    margin: 10px 0 0;
  }
  .create-lib-form {
    display: grid; grid-template-columns: 1.2fr 1.1fr 1fr auto; gap: 10px; align-items: end;
    padding: 12px; border-radius: 10px; background: rgba(15,23,42,0.65); border: 1px dashed rgba(56,189,248,0.35);
  }
  @media (max-width: 820px) {
    .create-lib-form { grid-template-columns: 1fr; }
    .lib-grid { grid-template-columns: 1fr; }
  }

  /* Modal: Visual Directory Tree Browser */
  .modal-backdrop {
    position: fixed; inset: 0; background: rgba(2,6,23,0.78); backdrop-filter: blur(4px);
    display: none; align-items: center; justify-content: center; z-index: 1000; padding: 16px;
  }
  .modal-backdrop.open { display: flex; }
  .modal {
    width: min(860px, 100%); max-height: 88vh; display: flex; flex-direction: column;
    background: #11182c; border: 1px solid rgba(148,163,184,0.28); border-radius: 16px;
    box-shadow: 0 24px 60px rgba(0,0,0,0.6); overflow: hidden;
  }
  .modal-head {
    padding: 14px 18px; border-bottom: 1px solid var(--border);
    display: flex; justify-content: space-between; align-items: center; gap: 10px;
  }
  .modal-toolbar {
    padding: 12px 18px; background: #0c1324; border-bottom: 1px solid var(--border);
    display: flex; flex-wrap: wrap; gap: 10px; align-items: center; justify-content: space-between;
  }
  .breadcrumbs {
    display: flex; flex-wrap: wrap; align-items: center; gap: 4px;
    padding: 8px 18px; background: #090f1d; border-bottom: 1px solid var(--border); font-size: 12.5px;
  }
  .crumb {
    cursor: pointer; color: #7dd3fc; padding: 2px 7px; border-radius: 6px;
  }
  .crumb:hover { background: rgba(56,189,248,0.14); }
  .modal-body {
    flex: 1; overflow-y: auto; padding: 10px 18px;
  }
  .tree-row {
    display: flex; justify-content: space-between; align-items: center; gap: 10px;
    padding: 9px 10px; border-bottom: 1px solid rgba(148,163,184,0.1);
  }
  .tree-row:hover { background: rgba(30,41,59,0.5); }
  .tree-name {
    display: flex; align-items: center; gap: 8px; flex: 1; min-width: 0;
    overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
  }
  .tree-dir { cursor: pointer; color: #f8fafc; font-weight: 600; }
  .tree-dir:hover { color: #fcd34d; }
  .modal-foot {
    padding: 12px 18px; border-top: 1px solid var(--border); background: #0c1324;
    display: flex; flex-wrap: wrap; justify-content: space-between; align-items: center; gap: 10px;
  }
  .toast {
    position: fixed; right: 20px; bottom: 20px; z-index: 2000;
    padding: 11px 16px; border-radius: 10px; background: rgba(15,23,42,0.96);
    border: 1px solid rgba(56,189,248,0.55); color: #e0f2fe; font-size: 13px;
    box-shadow: 0 10px 30px rgba(0,0,0,0.45); max-width: 440px;
  }
  .check-inline {
    display: inline-flex; align-items: center; gap: 6px; font-size: 12px; color: #cbd5e1; margin: 0; cursor: pointer;
  }
  .check-inline input { width: auto; margin: 0; }
</style>
</head>
<body>
<div class="wrap">
  <header>
    <div>
      <h1>
        CloudBridge Sidecar
        <span class="badge">MIT · 方案 2A</span>
        <span class="badge badge-blue">自定义媒体库 · 目录树绑定 · 一键导入 Jellyfin</span>
      </h1>
      <div class="muted" id="health-line">正在连接 CloudBridge 内核...</div>
    </div>
    <div class="row">
      <a class="btn btn-blue" id="open-jf-link" href="http://127.0.0.1:8096" target="_blank">打开 Jellyfin</a>
      <button class="btn-primary" onclick="triggerSync(null)">⚡ 一键同步全部媒体库</button>
    </div>
  </header>

  <!-- Step 1: Custom Libraries & Jellyfin Import Paths -->
  <div class="card">
    <h2>
      <span>1. 自定义媒体库与 Jellyfin 导入地址</span>
      <span class="row">
        <button class="btn-sm btn-blue" onclick="refreshLibraries()">🔄 刷新导入状态</button>
      </span>
    </h2>
    <div class="muted" style="margin-bottom:10px;">
      自由创建「电影 / 剧集 / 动漫 / 音乐 / MV演唱会 / 电子书有声书 / 家庭视频 / 混合影音」等媒体库；绑定网盘或 OpenList 文件夹后，下方会直接给出 <b>Jellyfin 导入目录地址</b>，支持 <b>一键复制</b> 或 <b>一键自动创建/导入到 Jellyfin</b>。
    </div>

    <div class="create-lib-form">
      <div>
        <label style="margin-top:0;">媒体库名称（显示在 Jellyfin 中）</label>
        <input id="new-lib-name" placeholder="例如：无损音乐、4K 电影、日漫番剧、演唱会" />
      </div>
      <div>
        <label style="margin-top:0;">内容分类（对应 Jellyfin 媒体库类型）</label>
        <select id="new-lib-category" onchange="onCategoryChanged()">
          <option value="movies">🎬 电影 (movies)</option>
          <option value="tv_shows">📺 电视节目 / 剧集 (tvshows)</option>
          <option value="anime">🌸 动漫 / 番剧 (tvshows)</option>
          <option value="music">🎵 音乐 / 无损音频 (music)</option>
          <option value="music_videos">🎤 音乐视频 / 演唱会 (musicvideos)</option>
          <option value="books">📚 电子书 / 有声书 (books)</option>
          <option value="home_videos">📹 家庭视频 (homevideos)</option>
          <option value="mixed">🗂️ 混合影音 (电影+剧集+音频)</option>
        </select>
      </div>
      <div>
        <label style="margin-top:0;">本地子目录名（自动拼接到 cloud-library）</label>
        <input id="new-lib-subdir" value="Movies" placeholder="例如：Music / Anime / Concerts" />
      </div>
      <div>
        <button class="btn-primary" style="width:100%;height:36px;" onclick="createLibrary()">＋ 新建媒体库</button>
      </div>
    </div>
    <div class="muted" style="margin-top:6px;">
      预计导入地址：<span class="mono" id="new-lib-preview" style="color:#7dd3fc;">...</span>
    </div>

    <div id="libraries-list" class="lib-grid"></div>
  </div>

  <!-- Step 2: Connected Sources + Add Source -->
  <div class="grid full-card">
    <div class="card">
      <h2>2. 已接入网盘 / OpenList 来源</h2>
      <div class="muted">接入后点击任意来源的 <b>「📂 浏览目录并绑定分类」</b>，即可像资源管理器一样点选具体文件夹（电影、音乐、动漫等）绑定到上方媒体库。</div>
      <div id="sources-list" style="margin-top:8px;"></div>

      <h3>网盘扫码登录（直连免中转）</h3>
      <div class="row">
        <button class="btn-primary btn-sm" onclick="startQr('quark')">夸克网盘扫码登录</button>
        <button class="btn-blue btn-sm" onclick="startQr('115')">115 网盘扫码登录</button>
      </div>
      <div id="qr-box" class="qr-box">
        <div id="qr-status" style="font-weight:600;color:#fcd34d;"></div>
        <div class="muted" style="margin-top:4px;">请用对应网盘 App 扫码，或在浏览器打开下方认证链接：</div>
        <a id="qr-link" href="#" target="_blank" style="color:#38bdf8;word-break:break-all;font-size:12px;"></a>
      </div>
    </div>

    <div class="card">
      <h2>3. 接入 OpenList / WebDAV / 本地 / 外部网盘插件</h2>
      <label>来源类型</label>
      <select id="src-provider" onchange="onProviderTypeChange()">
        <option value="openlist">OpenList HTTP API（推荐：聚合多网盘，支持 Token 或账密登录）</option>
        <option value="webdav">WebDAV（NAS / Alist / OpenList /dav）</option>
        <option value="local">本地硬盘目录（直连本地文件夹）</option>
        <option value="external">AGPL 外部网盘插件（UC / 123 / 139 / 迅雷）</option>
        <option value="quark">夸克网盘（手动 Cookie）</option>
        <option value="115">115 网盘（手动 Cookie）</option>
      </select>
      <label>显示名称</label>
      <input id="src-name" placeholder="例如：本机 OpenList / 家庭 NAS / 我的夸克" />
      <div id="field-endpoint">
        <label id="lbl-endpoint">服务地址（OpenList 默认 http://127.0.0.1:5244）</label>
        <input id="src-url" placeholder="http://127.0.0.1:5244" />
      </div>
      <div id="field-ext-id" style="display:none;">
        <label>外部插件网盘 ID（如 uc / 123 / 139 / xunlei）</label>
        <input id="src-ext-id" placeholder="uc" />
      </div>
      <div id="field-auth-userpass" class="row">
        <div class="grow">
          <label>用户名（OpenList 账密登录 / WebDAV 账号，可留空）</label>
          <input id="src-user" placeholder="admin" />
        </div>
        <div class="grow">
          <label id="lbl-cred">密码 / Cookie</label>
          <input id="src-cred" type="password" placeholder="OpenList 密码或 Cookie" />
        </div>
      </div>
      <div id="field-token">
        <label>OpenList Token（可选：若填写了上方用户名+密码，系统会自动登录换取 Token）</label>
        <input id="src-token" placeholder="alist-xxxx...（留空则自动用用户名密码或游客访问）" />
      </div>
      <label id="lbl-root">初始浏览目录（OpenList/WebDAV 填 /，夸克/115 填 0，本地填 D:\Media）</label>
      <input id="src-root" value="/" />
      <div class="row" style="margin-top:12px;">
        <button class="btn-green" onclick="addSource()">保存接入来源</button>
      </div>
    </div>
  </div>

  <!-- Step 3 & 4: Sync Report + Jellyfin Config + Player -->
  <div class="grid full-card">
    <div class="card">
      <h2>4. 同步日志与 Jellyfin 服务器设置</h2>
      <div class="row">
        <button class="btn-primary btn-sm" onclick="triggerSync(null)">⚡ 同步全部已绑定目录</button>
        <button class="btn-blue btn-sm" onclick="generateDemo()">✨ 生成单集标签演示剧集</button>
      </div>
      <pre id="sync-log">等待同步操作...</pre>

      <h3>Jellyfin 连接与总存储目录</h3>
      <label>Jellyfin 地址</label>
      <input id="cfg-jf-url" value="http://127.0.0.1:8096" />
      <label>Jellyfin API Key（用于一键导入媒体库与自动刷新扫描）</label>
      <input id="cfg-jf-key" placeholder="在 Jellyfin 控制台 -> API 密钥 创建并粘贴" />
      <label>本地云盘媒体库总根目录（各自定义分类作为子目录存放在此处）</label>
      <input id="cfg-strm-dir" />
      <div class="row" style="margin-top:10px;">
        <button class="btn-green btn-sm" onclick="saveCoreConfig()">保存服务器配置</button>
      </div>
    </div>

    <div class="card">
      <h2>5. 外部播放器框架设置</h2>
      <div class="muted">视频条目（电影/剧集/MV）在 Jellyfin 点击播放时自动调用所选播放器；音乐/有声书默认放行给 Jellyfin 原生网页播放条。</div>
      <label>默认视频播放器框架</label>
      <select id="player-framework">
        <option value="pot_player">PotPlayer（自动探测 + Win32 实时进度回传）</option>
        <option value="mpv">mpv（外置 IPC 精确进度）</option>
        <option value="vlc">VLC（RC/HTTP 进度轮询）</option>
        <option value="km_player">KMPlayer</option>
        <option value="builtin_libmpv">内置 libmpv 播放器框架</option>
      </select>
      <label>自定义可执行文件路径（留空自动探测）</label>
      <input id="player-custom-path" placeholder="例如：C:\Program Files\DAUM\PotPlayer\PotPlayerMini64.exe" />
      <div class="row" style="margin-top:10px;">
        <button class="btn-primary btn-sm" onclick="savePlayerSettings()">保存播放器设置</button>
        <button class="btn-sm" onclick="detectPlayers()">重新探测本机播放器</button>
      </div>
      <div id="players-list" style="margin-top:10px;"></div>
    </div>
  </div>
</div>

<!-- Visual Folder Picker Modal -->
<div id="browser-modal" class="modal-backdrop" onclick="if(event.target===this) closeBrowserModal()">
  <div class="modal">
    <div class="modal-head">
      <div>
        <div style="font-weight:700;font-size:16px;" id="modal-title">📂 浏览网盘 / OpenList 目录</div>
        <div class="muted" id="modal-sub">点进目标文件夹后，选择归属的媒体库分类并点击绑定</div>
      </div>
      <button class="btn-sm" onclick="closeBrowserModal()">✕ 关闭</button>
    </div>
    <div class="modal-toolbar">
      <div class="row grow">
        <span class="muted">绑定到目标媒体库：</span>
        <select id="modal-target-lib" style="width:auto;min-width:220px;"></select>
        <label class="check-inline"><input type="checkbox" id="modal-recursive" checked /> 递归子目录</label>
        <label class="check-inline"><input type="checkbox" id="modal-sidecars" checked /> 同步字幕/歌词/封面</label>
      </div>
    </div>
    <div class="breadcrumbs" id="modal-crumbs"></div>
    <div class="modal-body" id="modal-entries">
      <div class="muted">正在加载目录...</div>
    </div>
    <div class="modal-foot">
      <div class="muted mono" id="modal-current-node">当前节点：-</div>
      <div class="row">
        <button class="btn-sm" onclick="reloadModalDir()">🔄 刷新目录</button>
        <button class="btn-primary btn-sm" onclick="bindCurrentFolder()">＋ 绑定当前所在目录到选中媒体库</button>
      </div>
    </div>
  </div>
</div>

<script>
const CATEGORY_META = {
  movies:       { icon: "🎬", subdir: "Movies",      label: "电影" },
  tv_shows:     { icon: "📺", subdir: "TV",          label: "电视节目 / 剧集" },
  anime:        { icon: "🌸", subdir: "Anime",       label: "动漫 / 番剧" },
  music:        { icon: "🎵", subdir: "Music",       label: "音乐" },
  music_videos: { icon: "🎤", subdir: "MusicVideos", label: "音乐视频 / 演唱会" },
  books:        { icon: "📚", subdir: "Books",       label: "电子书 / 有声书" },
  home_videos:  { icon: "📹", subdir: "HomeVideos",  label: "家庭视频" },
  mixed:        { icon: "🗂️", subdir: "Mixed",       label: "混合影音" }
};

let appConfig = null;
let appLibraries = [];
let qrTimer = null;

// Folder browser modal state
const modalState = {
  source: null,
  stack: [], // [{ nodeId, label }]
  entries: []
};

async function api(path, opts = {}) {
  const res = await fetch(path, opts);
  const text = await res.text();
  let data = null;
  try { data = JSON.parse(text); } catch { data = text; }
  if (!res.ok) {
    const msg = (data && data.error) ? data.error : (typeof data === 'string' ? data : res.statusText);
    throw new Error(msg || ('HTTP ' + res.status));
  }
  return data;
}

function showToast(msg, ms = 3600) {
  const old = document.querySelector('.toast');
  if (old) old.remove();
  const el = document.createElement('div');
  el.className = 'toast';
  el.textContent = msg;
  document.body.appendChild(el);
  setTimeout(() => el.remove(), ms);
}

function escHtml(s) {
  return String(s == null ? '' : s)
    .replace(/&/g, '&amp;').replace(/</g, '&lt;')
    .replace(/>/g, '&gt;').replace(/"/g, '&quot;');
}

function formatSize(bytes) {
  if (!bytes || bytes <= 0) return '';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let v = bytes, i = 0;
  while (v >= 1024 && i < units.length - 1) { v /= 1024; i++; }
  return v.toFixed(i >= 2 ? 2 : 0) + ' ' + units[i];
}

function onCategoryChanged() {
  const cat = document.getElementById('new-lib-category').value;
  const meta = CATEGORY_META[cat] || CATEGORY_META.movies;
  document.getElementById('new-lib-subdir').value = meta.subdir;
  updateNewLibPreview();
}

function updateNewLibPreview() {
  const root = (appConfig && appConfig.strm_output_dir) ? appConfig.strm_output_dir.replace(/[\\/]+$/, '') : '.\\cloud-library';
  const sub = (document.getElementById('new-lib-subdir').value || '').trim() || 'Movies';
  document.getElementById('new-lib-preview').textContent = root + '\\' + sub;
}

function onProviderTypeChange() {
  const p = document.getElementById('src-provider').value;
  document.getElementById('field-endpoint').style.display = (p === 'openlist' || p === 'webdav' || p === 'external') ? 'block' : 'none';
  document.getElementById('field-ext-id').style.display = (p === 'external') ? 'block' : 'none';
  document.getElementById('field-token').style.display = (p === 'openlist' || p === 'external') ? 'block' : 'none';
  document.getElementById('field-auth-userpass').style.display = (p === 'local') ? 'none' : 'flex';

  const rootEl = document.getElementById('src-root');
  if (p === 'openlist' || p === 'webdav') {
    if (!rootEl.value || rootEl.value === '0') rootEl.value = '/';
    document.getElementById('lbl-endpoint').textContent = p === 'openlist'
      ? 'OpenList 地址（如 http://127.0.0.1:5244）'
      : 'WebDAV 地址（如 http://127.0.0.1:5244/dav）';
    document.getElementById('src-url').placeholder = p === 'openlist' ? 'http://127.0.0.1:5244' : 'http://127.0.0.1:5244/dav';
    document.getElementById('lbl-cred').textContent = '密码';
  } else if (p === 'quark' || p === '115') {
    rootEl.value = '0';
    document.getElementById('lbl-cred').textContent = '网盘 Cookie';
  } else if (p === 'local') {
    rootEl.value = 'D:\\Media';
  } else if (p === 'external') {
    rootEl.value = '0';
    document.getElementById('lbl-endpoint').textContent = '外部插件 HTTP 地址（如 http://127.0.0.1:19901）';
  }
}

async function copyText(text) {
  try {
    await navigator.clipboard.writeText(text);
    showToast('已复制导入路径：' + text);
  } catch {
    const ta = document.createElement('textarea');
    ta.value = text;
    document.body.appendChild(ta);
    ta.select();
    document.execCommand('copy');
    ta.remove();
    showToast('已复制导入路径：' + text);
  }
}

async function loadAll() {
  const [h, cfg, players] = await Promise.all([
    api('/health'),
    api('/api/config'),
    api('/api/player/detect')
  ]);
  appConfig = cfg;
  document.getElementById('health-line').textContent =
    `内核运行中 · 代理端口 ${h.proxy_addr || '-'} · 已加载 ${h.registered_providers.length} 个存储源 · STRM 根目录: ${h.strm_output_dir}`;
  document.getElementById('open-jf-link').href = cfg.jellyfin_url || 'http://127.0.0.1:8096';
  document.getElementById('cfg-jf-url').value = cfg.jellyfin_url || 'http://127.0.0.1:8096';
  document.getElementById('cfg-jf-key').value = cfg.jellyfin_api_key || '';
  document.getElementById('cfg-strm-dir').value = cfg.strm_output_dir || '';
  document.getElementById('player-framework').value = (cfg.player && cfg.player.framework) || 'pot_player';
  document.getElementById('player-custom-path').value = (cfg.player && cfg.player.custom_executable_path) || '';
  updateNewLibPreview();

  renderSources(cfg.sources || []);
  renderPlayers(players || []);
  await refreshLibraries();
}

function renderSources(sources) {
  const box = document.getElementById('sources-list');
  if (!sources.length) {
    box.innerHTML = '<div class="muted" style="padding:10px 0;">尚未接入网盘或 OpenList 来源，请使用下方扫码或在右侧表单添加 OpenList / WebDAV / 本地目录。</div>';
    return;
  }
  box.innerHTML = sources.map(s => `
    <div class="item-row">
      <div style="min-width:0;flex:1;">
        <div style="font-weight:700;display:flex;align-items:center;gap:8px;flex-wrap:wrap;">
          <span>${escHtml(s.display_name)}</span>
          <span class="badge badge-blue">${escHtml(s.provider)}</span>
        </div>
        <div class="muted mono" style="margin-top:3px;overflow:hidden;text-overflow:ellipsis;">
          ID: ${escHtml(s.id)}${s.endpoint_url ? ' · ' + escHtml(s.endpoint_url) : ''}
        </div>
      </div>
      <div class="row">
        <button class="btn-primary btn-sm" onclick="openBrowserModal('${escHtml(s.id)}', null)">📂 浏览目录并绑定分类</button>
        <button class="btn-danger btn-sm" onclick="removeSource('${escHtml(s.id)}')">删除</button>
      </div>
    </div>
  `).join('');
}

function renderPlayers(players) {
  const pbox = document.getElementById('players-list');
  pbox.innerHTML = players.map(p => `
    <div class="item-row">
      <div>
        <strong>${escHtml(p.display_name)}</strong>
        ${p.installed ? '<span class="badge badge-green">已探测</span>' : '<span class="badge badge-red">未安装</span>'}
        <div class="muted">${escHtml(p.path || p.notes)}</div>
      </div>
    </div>
  `).join('');
}

async function refreshLibraries() {
  appLibraries = await api('/api/libraries');
  renderLibraries();
  populateModalLibSelect();
}

function renderLibraries() {
  const box = document.getElementById('libraries-list');
  if (!appLibraries.length) {
    box.innerHTML = '<div class="muted">暂无媒体库，请在上方表单新建。</div>';
    return;
  }
  const hasSources = appConfig && appConfig.sources && appConfig.sources.length > 0;
  box.innerHTML = appLibraries.map(lib => {
    const meta = CATEGORY_META[lib.category] || { icon: '📁', label: lib.category_label };
    const jfBadge = lib.jellyfin_imported
      ? `<span class="badge badge-green">✅ 已导入 Jellyfin${lib.jellyfin_library_name ? '（' + escHtml(lib.jellyfin_library_name) + '）' : ''}</span>`
      : `<span class="badge badge-red">未导入 Jellyfin</span>`;

    const bindingsHtml = (lib.bindings && lib.bindings.length)
      ? lib.bindings.map(b => `
          <div class="binding-chip">
            <div class="binding-meta" title="${escHtml(b.remote_path_label)} (${escHtml(b.remote_node_id)})">
              <span class="badge badge-blue" style="margin-right:6px;">${escHtml(b.source_provider)}</span>
              <b>${escHtml(b.source_name)}</b>：${escHtml(b.remote_path_label)}
            </div>
            <button class="btn-danger btn-sm" style="padding:3px 8px;" onclick="removeBinding('${escHtml(b.id)}')">解绑</button>
          </div>
        `).join('')
      : `<div class="muted" style="padding:4px 2px;">尚未绑定任何网盘/OpenList 文件夹。${hasSources ? '点击右侧按钮从网盘选择文件夹。' : '请先在下方接入夸克/115/OpenList。'}</div>`;

    const bindQuickBtn = hasSources
      ? `<button class="btn-sm btn-blue" onclick="openBrowserForLibrary('${escHtml(lib.id)}')">＋ 绑定网盘目录</button>`
      : '';

    return `
      <div class="lib-card">
        <div class="lib-head">
          <div class="lib-title">
            <span>${meta.icon} ${escHtml(lib.name)}</span>
            <span class="badge badge-purple">${escHtml(lib.category_label)}</span>
            ${jfBadge}
          </div>
          <span class="muted">已生成 <b>${lib.synced_file_count}</b> 项</span>
        </div>

        <div class="path-box">
          <div class="path-label">
            <span>Jellyfin 媒体库导入地址（本地目录）</span>
            <span>collectionType: <b class="mono">${escHtml(lib.jellyfin_collection_type || 'mixed')}</b></span>
          </div>
          <div class="row-nowrap">
            <input readonly value="${escHtml(lib.local_import_path)}" onclick="this.select()" />
            <button class="btn-sm btn-blue" data-copy-path="${escHtml(lib.local_import_path)}" onclick="copyText(this.dataset.copyPath)">📋 复制地址</button>
          </div>
        </div>

        <div>
          <div class="row" style="justify-content:space-between;margin-bottom:6px;">
            <span class="muted">已绑定的网盘 / OpenList 目录（${lib.bindings.length}）</span>
            ${bindQuickBtn}
          </div>
          <div class="binding-chips">${bindingsHtml}</div>
        </div>

        <div id="lib-status-${escHtml(lib.id)}" class="muted" style="display:none;padding:8px 10px;border-radius:8px;background:rgba(52,211,153,0.12);border:1px solid rgba(52,211,153,0.32);color:#a7f3d0;"></div>

        <div class="row" style="margin-top:auto;padding-top:6px;border-top:1px solid rgba(148,163,184,0.12);justify-content:space-between;">
          <div class="row">
            <button class="btn-sm btn-primary" onclick="triggerSync('${escHtml(lib.id)}', this)">⚡ 仅同步此库</button>
            <button class="btn-sm btn-green" onclick="importToJellyfin('${escHtml(lib.id)}', this)">🚀 一键同步并导入 Jellyfin</button>
          </div>
          <button class="btn-sm btn-danger" data-lib-id="${escHtml(lib.id)}" data-lib-name="${escHtml(lib.name)}" onclick="deleteLibrary(this.dataset.libId, this.dataset.libName)">删除</button>
        </div>
      </div>
    `;
  }).join('');
}

function populateModalLibSelect(preferredId) {
  const sel = document.getElementById('modal-target-lib');
  if (!sel) return;
  const current = preferredId || sel.value;
  sel.innerHTML = appLibraries.map(l => {
    const meta = CATEGORY_META[l.category] || { icon: '📁' };
    return `<option value="${escHtml(l.id)}">${meta.icon} ${escHtml(l.name)} (${escHtml(l.output_subdir)})</option>`;
  }).join('');
  if (current && appLibraries.some(l => l.id === current)) {
    sel.value = current;
  }
}

async function createLibrary() {
  const name = document.getElementById('new-lib-name').value.trim();
  const category = document.getElementById('new-lib-category').value;
  const output_subdir = document.getElementById('new-lib-subdir').value.trim();
  if (!name) {
    showToast('请先填写媒体库名称，例如：无损音乐、4K 电影');
    return;
  }
  try {
    const res = await api('/api/libraries', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ name, category, output_subdir, enabled: true })
    });
    document.getElementById('new-lib-name').value = '';
    showToast(`已创建媒体库「${res.library.name}」，导入地址：${res.local_import_path}`);
    await refreshLibraries();
  } catch (e) {
    showToast('创建失败：' + e.message);
  }
}

async function deleteLibrary(id, name) {
  if (!confirm(`确认删除媒体库「${name}」及其目录绑定？（不会删除网盘原文件）`)) return;
  try {
    await api('/api/libraries/' + encodeURIComponent(id), { method: 'DELETE' });
    showToast('已删除媒体库：' + name);
    await refreshLibraries();
  } catch (e) {
    showToast('删除失败：' + e.message);
  }
}

async function removeBinding(id) {
  try {
    await api('/api/bindings/' + encodeURIComponent(id), { method: 'DELETE' });
    showToast('已解除该目录绑定');
    await refreshLibraries();
  } catch (e) {
    showToast('解绑失败：' + e.message);
  }
}

function setLibInlineStatus(libraryId, html, isError = false) {
  const el = document.getElementById('lib-status-' + libraryId);
  if (!el) return;
  el.style.display = 'block';
  el.style.background = isError ? 'rgba(251,113,133,0.14)' : 'rgba(52,211,153,0.12)';
  el.style.borderColor = isError ? 'rgba(251,113,133,0.4)' : 'rgba(52,211,153,0.35)';
  el.style.color = isError ? '#fecdd3' : '#a7f3d0';
  el.innerHTML = html;
}

async function importToJellyfin(libraryId, btnEl) {
  const lib = appLibraries.find(l => l.id === libraryId);
  const origText = btnEl ? btnEl.textContent : '';
  if (btnEl) {
    btnEl.disabled = true;
    btnEl.textContent = '⏳ 正在同步并导入...';
  }
  try {
    let syncSummary = '';
    if (lib && lib.bindings && lib.bindings.length > 0) {
      setLibInlineStatus(libraryId, '⏳ 第 1/2 步：正在扫描已绑定的网盘/OpenList 目录并生成本地媒体文件...');
      const syncRes = await api('/api/sync', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ library_id: libraryId })
      });
      syncSummary = `同步写入 ${syncRes.strm_written} 个媒体 / ${syncRes.nfo_written} 个 NFO / ${syncRes.subtitles_synced} 个字幕；`;
      document.getElementById('sync-log').textContent = JSON.stringify(syncRes, null, 2);
    }

    setLibInlineStatus(libraryId, '⏳ 第 2/2 步：正在调用 Jellyfin API 创建/挂载媒体库并触发扫描...');
    const res = await api('/api/jellyfin/import-library', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ library_id: libraryId })
    });
    document.getElementById('sync-log').textContent = JSON.stringify(res, null, 2);
    const jfUrl = (appConfig && appConfig.jellyfin_url) || 'http://127.0.0.1:8096';
    await refreshLibraries();
    setLibInlineStatus(
      libraryId,
      `✅ ${escHtml(syncSummary + res.message)} <a href="${escHtml(jfUrl)}" target="_blank" style="color:#7dd3fc;margin-left:8px;text-decoration:underline;">打开 Jellyfin 查看（请刷新页面）→</a>`
    );
    showToast('✅ ' + res.message, 5000);
  } catch (e) {
    setLibInlineStatus(libraryId, '❌ 导入失败：' + escHtml(e.message), true);
    showToast('❌ 导入失败：' + e.message, 5500);
    document.getElementById('sync-log').textContent = '导入 Jellyfin 失败：' + e.message;
  } finally {
    if (btnEl) {
      btnEl.disabled = false;
      btnEl.textContent = origText;
    }
  }
}

function openBrowserForLibrary(libraryId) {
  const sources = (appConfig && appConfig.sources) || [];
  if (!sources.length) {
    showToast('请先在下方接入至少一个网盘或 OpenList 来源');
    return;
  }
  openBrowserModal(sources[0].id, libraryId);
}

async function openBrowserModal(sourceId, targetLibId) {
  const src = (appConfig && appConfig.sources || []).find(s => s.id === sourceId);
  if (!src) return;
  modalState.source = src;
  const rootNode = (src.provider === 'quark' || src.provider === '115')
    ? '0'
    : ((src.provider === 'openlist' || src.provider === 'webdav') ? '/' : (src.root_node || '/'));
  modalState.stack = [{ nodeId: rootNode, label: '根目录' }];
  document.getElementById('modal-title').textContent = `📂 浏览「${src.display_name}」(${src.provider})`;
  populateModalLibSelect(targetLibId);
  document.getElementById('browser-modal').classList.add('open');
  await loadModalCurrentDir();
}

function closeBrowserModal() {
  document.getElementById('browser-modal').classList.remove('open');
}

function currentModalPathLabel(extraName) {
  const parts = modalState.stack.map(x => x.label);
  if (extraName) parts.push(extraName);
  return parts.join(' / ');
}

function renderModalBreadcrumbs() {
  const el = document.getElementById('modal-crumbs');
  el.innerHTML = modalState.stack.map((item, idx) =>
    `<span class="crumb" onclick="jumpCrumb(${idx})">${escHtml(item.label)}</span>`
  ).join('<span class="muted">/</span>');
  const cur = modalState.stack[modalState.stack.length - 1];
  document.getElementById('modal-current-node').textContent =
    `当前节点：${cur.nodeId}  (${currentModalPathLabel()})`;
}

async function jumpCrumb(idx) {
  modalState.stack = modalState.stack.slice(0, idx + 1);
  await loadModalCurrentDir();
}

async function reloadModalDir() {
  await loadModalCurrentDir();
}

async function loadModalCurrentDir() {
  renderModalBreadcrumbs();
  const body = document.getElementById('modal-entries');
  body.innerHTML = '<div class="muted" style="padding:18px 0;">正在读取远端目录列表...</div>';
  const cur = modalState.stack[modalState.stack.length - 1];
  try {
    const entries = await api(`/api/sources/${encodeURIComponent(modalState.source.id)}/browse?node_id=${encodeURIComponent(cur.nodeId)}`);
    modalState.entries = entries || [];
    entries.sort((a, b) => (b.is_dir - a.is_dir) || a.name.localeCompare(b.name, 'zh-CN'));
    if (!entries.length) {
      body.innerHTML = '<div class="muted" style="padding:18px 0;">该目录为空，您仍可点击右下角绑定当前目录。</div>';
      return;
    }
    body.innerHTML = entries.map((e, idx) => {
      if (e.is_dir) {
        return `
          <div class="tree-row">
            <div class="tree-name tree-dir" onclick="enterModalDir(${idx})">
              <span>📁</span>
              <span title="${escHtml(e.name)}">${escHtml(e.name)}</span>
            </div>
            <div class="row">
              <button class="btn-sm" onclick="enterModalDir(${idx})">打开</button>
              <button class="btn-sm btn-primary" onclick="bindChildFolder(${idx})">＋ 绑定到此库</button>
            </div>
          </div>
        `;
      }
      return `
        <div class="tree-row">
          <div class="tree-name" style="color:#cbd5e1;">
            <span>📄</span>
            <span title="${escHtml(e.name)}">${escHtml(e.name)}</span>
          </div>
          <span class="muted mono">${formatSize(e.size)}</span>
        </div>
      `;
    }).join('');
  } catch (e) {
    body.innerHTML = `<div style="color:#fda4af;padding:14px 0;">读取目录失败：${escHtml(e.message)}</div>`;
  }
}

async function enterModalDir(idx) {
  const item = modalState.entries[idx];
  if (!item || !item.is_dir) return;
  modalState.stack.push({ nodeId: item.node_id, label: item.name });
  await loadModalCurrentDir();
}

async function saveBinding(nodeId, pathLabel) {
  const libraryId = document.getElementById('modal-target-lib').value;
  if (!libraryId) {
    showToast('请先创建一个目标媒体库');
    return;
  }
  const recursive = document.getElementById('modal-recursive').checked;
  const syncSidecars = document.getElementById('modal-sidecars').checked;
  try {
    await api('/api/bindings', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        source_id: modalState.source.id,
        remote_node_id: nodeId,
        remote_path_label: pathLabel,
        library_id: libraryId,
        recursive,
        sync_sidecars: syncSidecars,
        enabled: true
      })
    });
    const lib = appLibraries.find(l => l.id === libraryId);
    showToast(`✅ 已绑定「${pathLabel}」→ 媒体库「${lib ? lib.name : libraryId}」`);
    await refreshLibraries();
  } catch (e) {
    showToast('绑定失败：' + e.message);
  }
}

async function bindChildFolder(idx) {
  const item = modalState.entries[idx];
  if (!item || !item.is_dir) return;
  await saveBinding(item.node_id, currentModalPathLabel(item.name));
}

async function bindCurrentFolder() {
  const cur = modalState.stack[modalState.stack.length - 1];
  await saveBinding(cur.nodeId, currentModalPathLabel());
}

async function saveCoreConfig() {
  try {
    await api('/api/config', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        jellyfin_url: document.getElementById('cfg-jf-url').value.trim(),
        jellyfin_api_key: document.getElementById('cfg-jf-key').value.trim(),
        strm_output_dir: document.getElementById('cfg-strm-dir').value.trim()
      })
    });
    showToast('✅ 服务器配置已保存');
    await loadAll();
  } catch (e) {
    showToast('保存失败：' + e.message);
  }
}

async function savePlayerSettings() {
  try {
    await api('/api/player/settings', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        framework: document.getElementById('player-framework').value,
        custom_executable_path: document.getElementById('player-custom-path').value.trim() || null,
        extra_args: [],
        enable_hw_decode: true,
        prefer_bluray_native_menu: true
      })
    });
    showToast('✅ 播放器框架已保存');
  } catch (e) {
    showToast('保存失败：' + e.message);
  }
}

async function detectPlayers() {
  const players = await api('/api/player/detect');
  renderPlayers(players || []);
  showToast('已重新探测本机播放器');
}

async function addSource() {
  const provider = document.getElementById('src-provider').value;
  const id = provider + '_' + Math.random().toString(16).slice(2, 10);
  const displayName = document.getElementById('src-name').value.trim() || (provider.toUpperCase() + ' 存储源');
  const rootNode = document.getElementById('src-root').value.trim() || ((provider === 'openlist' || provider === 'webdav') ? '/' : '0');
  const endpointUrl = document.getElementById('src-url').value.trim() || null;
  const username = document.getElementById('src-user').value.trim() || null;
  const cred = document.getElementById('src-cred').value.trim();
  const bearerToken = document.getElementById('src-token').value.trim() || null;
  const externalProviderId = document.getElementById('src-ext-id').value.trim() || null;

  if ((provider === 'openlist' || provider === 'webdav' || provider === 'external') && !endpointUrl) {
    showToast('请填写服务地址（如 http://127.0.0.1:5244）');
    return;
  }
  try {
    await api('/api/sources', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        id,
        provider,
        display_name: displayName,
        root_node: rootNode,
        encrypted_credential: cred,
        endpoint_url: endpointUrl,
        username,
        bearer_token: bearerToken,
        external_provider_id: externalProviderId,
        enabled: true
      })
    });
    document.getElementById('src-name').value = '';
    document.getElementById('src-cred').value = '';
    showToast(`✅ 已接入「${displayName}」，现在可以点击「浏览目录并绑定分类」`);
    await loadAll();
  } catch (e) {
    showToast('接入失败：' + e.message);
  }
}

async function removeSource(id) {
  if (!confirm('确认删除该来源？（同时移除该来源下的目录绑定）')) return;
  await api('/api/sources/' + encodeURIComponent(id), { method: 'DELETE' });
  showToast('已删除来源');
  await loadAll();
}

async function startQr(kind) {
  if (qrTimer) clearInterval(qrTimer);
  const box = document.getElementById('qr-box');
  box.style.display = 'block';
  document.getElementById('qr-status').textContent = '正在请求二维码会话...';
  try {
    const res = await api(`/api/auth/${kind}/qr/start`, { method: 'POST' });
    document.getElementById('qr-status').textContent = `等待 ${kind === 'quark' ? '夸克' : '115'} 扫码确认...`;
    const link = document.getElementById('qr-link');
    link.href = res.qr_url;
    link.textContent = res.qr_url;
    qrTimer = setInterval(async () => {
      try {
        const poll = await api(`/api/auth/${kind}/qr/poll/${res.session_id}`);
        document.getElementById('qr-status').textContent = `[${poll.state}] ${poll.message}`;
        if (poll.state === 'success') {
          clearInterval(qrTimer);
          showToast('✅ 扫码登录成功！请点击「浏览目录并绑定分类」选择目录');
          await loadAll();
        } else if (poll.state === 'expired' || poll.state === 'failed') {
          clearInterval(qrTimer);
        }
      } catch (e) {
        clearInterval(qrTimer);
        document.getElementById('qr-status').textContent = '轮询结束: ' + e.message;
      }
    }, 2200);
  } catch (e) {
    document.getElementById('qr-status').textContent = '二维码获取失败: ' + e.message;
  }
}

async function triggerSync(libraryId, btnEl) {
  const origText = btnEl ? btnEl.textContent : '';
  if (btnEl) {
    btnEl.disabled = true;
    btnEl.textContent = '⏳ 同步中...';
  }
  if (libraryId) {
    setLibInlineStatus(libraryId, '⏳ 正在扫描网盘/OpenList 目录并写入本地媒体库...');
  }
  document.getElementById('sync-log').textContent = libraryId
    ? `正在同步媒体库 ${libraryId}...`
    : '正在同步全部已绑定的网盘 / OpenList 媒体库...';
  try {
    const res = await api('/api/sync', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(libraryId ? { library_id: libraryId } : {})
    });
    document.getElementById('sync-log').textContent = JSON.stringify(res, null, 2);
    showToast('✅ ' + res.message, 4500);
    await refreshLibraries();
    if (libraryId) {
      setLibInlineStatus(libraryId, '✅ ' + escHtml(res.message));
    }
  } catch (e) {
    document.getElementById('sync-log').textContent = '同步失败：' + e.message;
    showToast('❌ 同步失败：' + e.message, 5000);
    if (libraryId) {
      setLibInlineStatus(libraryId, '❌ 同步失败：' + escHtml(e.message), true);
    }
  } finally {
    if (btnEl) {
      btnEl.disabled = false;
      btnEl.textContent = origText;
    }
  }
}

async function generateDemo() {
  const res = await api('/api/demo/generate', { method: 'POST' });
  document.getElementById('sync-log').textContent = JSON.stringify(res, null, 2);
  showToast('✅ 已生成单集标签演示剧集');
  await refreshLibraries();
}

document.getElementById('new-lib-subdir').addEventListener('input', updateNewLibPreview);
onProviderTypeChange();
loadAll();
</script>
</body>
</html>
"##;
