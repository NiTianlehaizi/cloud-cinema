# CloudCinema 系统架构与开发者参考文档

本文档面向参与二次开发或构建独立客户端的开发者，系统梳理 `crates/cloud-core` 共享内核与 `crates/cloud-bridge` Sidecar 的模块设计、协议细节与 HTTP 接口规范。

---

## 一、`crates/cloud-core` 共享内核模块解析

### 1. 存储抽象层（`src/providers/`）
所有接入源统一实现异步 `StorageProvider` Trait（定义于 `src/providers/mod.rs`），并由并发安全的 `ProviderRegistry`（`DashMap<String, Arc<dyn StorageProvider>>`）按 `{provider_id}:{account_id}` 索引：
- **`quark.rs`（`QuarkProvider`）**：
  - 纯 HTTP 扫码：`start_qr_login` → `poll_qr_login` → `exchange_ticket` 自动跟随重定向收集 `__puus`/`__pus`。
  - 防 412 与防截断：`refresh_puus_if_needed` 每 90 分钟剥离 `__puus` 请求 `/1/clouddrive/config` 触发刷新；`list_dir` 固定 `pageSize=50` 并按 `fid` 去重；下载请求携带 `PC_CLIENT_UA` + `sys=win32&ve=3.23.2` 绕过 `23018`；绝不改写 CDN Host。
- **`pan115.rs`（`Pan115Provider`）**：
  - 动态 UA：`refresh_client_version` 免登录请求 `appversion.115.com/1/web/1.0/api/chrome` 刷新 `115Browser/<version>` 防 `50029`。
  - 凭据隔离：`login_cookie` 与每次取链返回的 900s `cdn_cookie` 仅在输出 `ResolvedStream.headers` 时临时拼接（`combine_stream_cookie`），绝不写回覆盖持久化登录态。
  - 节流与三段取链：内置 300ms 令牌桶门控，按 `proapi/app/chrome/downurl`（`M115Crypto`）→ `webapi/files/download` → `files/video`（HLS）依次兜底。
- **`openlist_webdav.rs`（`OpenListWebDavProvider`）**：支持 OpenList HTTP API（`/api/auth/login` 账号密码自动换取缓存 JWT Token、`/api/fs/list`、`/api/fs/get`）与标准 WebDAV（`PROPFIND Depth: 1` XML 解析）。
- **`local_strm.rs`（`LocalStrmProvider`）**：支持本地/SMB 目录遍历、`.strm` 目标读取、旁挂字幕查找与 `BDMV`/`.iso` 识别。
- **`external_plugin.rs`（`ExternalPluginProvider`）**：通过 `provider-plugin-sdk` 对接独立进程外部云盘扩展。

### 2. 加解密层（`src/crypto.rs`）
- **`M115Crypto`**：纯 Rust 实现 115 1024-bit RSA PKCS#1 v1.5 + 双层 XOR 密钥派生加解密。
- **`CredentialCipher`**：基于 SHA-256 密钥派生 + 随机 12 字节 Nonce 的 AES-256-GCM 认证加密（密文格式 `v1:<base64>`），用于保护本地存储的网盘 Cookie 与密码。

### 3. 多流加速代理（`src/proxy/mod.rs`）
`LocalStreamProxy` 运行在内置 `axum` 服务之上：
- **多流并发池**：`DashMap<String, Arc<StreamSession>>` 支持多路活跃流同时工作（适合多文件原盘与字幕并行拉取）。
- **有界预取**：默认 2MB 分片、单代理信号量 8 并发、向前预取 8 块、每流 LRU 缓存上限 16 块（约 32MB 内存封顶）。
- **双快路径**：冷启动 `0..256KB` 首包旁路直出；文件尾 2MB 窗口快速响应（消除 MKV `Cues` / MP4 `moov` 拖拽转圈）。
- **多媒资 MIME 支持**：除视频外，完整覆盖无损音频（`audio/flac`、`audio/mpeg`、`audio/mp4`、`audio/wav`、`audio/ogg`、`audio/x-dsf`）、字幕/歌词（`.ass`/`.srt`/`.vtt`/`.lrc`）与电子书（`application/epub+zip`、`application/pdf`）。

### 4. 蓝光原盘解析（`src/bluray/mod.rs`）
- **`parse_mpls`**：纯 Rust 解析 `BDMV/PLAYLIST/*.mpls` 二进制头、`PlayList`（45kHz 时钟计算每个 `.m2ts` 片段时长）及 `PlayListMark`（章节时间戳）。
- **`VirtualSegmentMap`**：将多段无缝分支（Seamless Branching）`.m2ts` 列表映射为单一虚拟连续字节空间，并通过 `map_range(start, end)` 将任意 Range 请求拆分为底层多个片段的有序切片。

### 5. 刮削、清洗与 NFO（`src/scraper/`）
- **`parser.rs`**：`demask_chinese_title` 清洗分隔符与夹杂大写字母掩码，`extract_tech_badges` 提取 `4K`、`REMUX`、`杜比视界`、`Atmos`、`中字` 等徽章，`parse_media_filename` 综合解析剧名、季集、年份并支持父目录回退。
- **`tmdb.rs`**：`TmdbClient` 支持 HTTP 代理及自定义 API/图片镜像，提供 `search_tv`、`fetch_tv_detail`、`search_and_fetch_movie`、`fetch_season_episodes` 与 `download_image`。
- **`nfo.rs`**：双向 XML 读写 `tvshow.nfo`、`<movie>.nfo` 与 `<episode>.nfo`（完整保留 `<tag>` 与 guest stars）。

### 6. 五大播放器框架与 SQLite 双层标签（`src/player/` & `src/db/`）
- **`player/mod.rs`**：`build_launch_command` 为 `PotPlayer`、`Mpv`、`Vlc`、`KmPlayer`、`BuiltinLibmpv` 与 `Custom` 生成精确命令行参数及 IPC 端点；`normalize_subtitle_to_utf8` 自动将 UTF-16LE/BE 与 GB18030/GBK 字幕无损转为 UTF-8。
- **`db/mod.rs`**：SQLite（WAL 模式）实现跨源 `media_files` 挂载、`media_tags` + `episode_tags` 双层标签检索、`ManualLocked` 防覆盖保护，以及按阈值（默认 90%）自动标记已看。

---

## 二、`crates/cloud-bridge` HTTP API 参考

默认监听 `http://127.0.0.1:19800`（允许跨域访问）：

| 分类 | 方法与路径 | 功能说明 |
|---|---|---|
| **面板与状态** | `GET /` | 返回内置 CloudBridge 管理控制台 HTML 页面 |
| | `GET /health` | 返回服务版本、内部代理端口、活跃流数量与已注册源清单 |
| | `GET / POST /api/config` | 读取（自动脱敏凭据）或更新 Jellyfin URL/API Key、STRM 目录、TMDB Key/镜像、HTTP 代理 |
| **数据源与浏览** | `POST /api/sources` | 新增或更新数据源（凭据自动 AES-256-GCM 加密落盘） |
| | `PATCH / DELETE /api/sources/{id}` | 修改或删除数据源 |
| | `GET /api/sources/{id}/browse?node_id=...` | 浏览指定网盘/OpenList/本地目录树 |
| **网盘扫码登录** | `POST /api/auth/quark/qr/start` & `GET /api/auth/quark/qr/poll/{sid}` | 夸克纯 HTTP 扫码登录发起与轮询（成功自动保存数据源） |
| | `POST /api/auth/115/qr/start` & `GET /api/auth/115/qr/poll/{sid}` | 115 纯 HTTP 扫码登录发起与轮询 |
| **自定义媒体库** | `GET / POST /api/libraries` & `PATCH / DELETE /api/libraries/{id}` | 创建、管理自定义分类媒体库（电影/剧集/动漫/音乐/MV/书籍/家庭/混合） |
| | `GET / POST /api/bindings` & `PATCH / DELETE /api/bindings/{id}` | 管理网盘文件夹与自定义媒体库的绑定关系 |
| | `GET /api/jellyfin/libraries` | 查询 Jellyfin 现有媒体库清单 |
| | `POST /api/jellyfin/import-library` | 一键将本地分类目录创建/追加到 Jellyfin 12.4 媒体库（带 `Authorization: MediaBrowser Token="..."` 鉴权并开启实时监听与刮削） |
| **同步与流代理** | `POST /api/sync` & `GET /api/sync/status` | 触发全量或指定 `library_id` 媒体库的 STRM + NFO + 伴随字幕/歌词/封面同步及查询进度 |
| | `POST /api/demo/generate` | 生成本地 FFmpeg 演示剧集（含 `.strm` + `tvshow.nfo` + 单集 `<tag>` `.nfo`） |
| | `GET / HEAD /stream/{provider}/{account}/{node}` | 对外提供带 Range 206 加速、音视频 MIME 识别与自动换链的媒体直链流 |
| **播放器与增强** | `GET /api/player/detect` | 自动探测本机已安装的 PotPlayer / mpv / VLC / KMPlayer / 内置 `libmpv` |
| | `POST /api/player/settings` | 保存默认播放器框架及自定义路径设置 |
| | `POST /api/player/build-command` | 预览/生成指定播放器的启动命令与 IPC 地址 |
| | `POST /api/jellyfin/play` & `GET /api/player/sessions` | 桌面模式直接拉起所选播放器并按 Win32 `WM_USER` / VLC HTTP 实时写入 Jellyfin `/Sessions/Playing/*` 与 `POST /UserItems/{itemId}/UserData`；非交互桌面自动返回 `potplayer://` 协议唤醒并启用流代理遥测进度回传 |
| | `GET /assets/cloud-jellyfin-enhancer.js \| .css \| .user.js` | 提供注入 Jellyfin Web 的单集标签渲染、防剧透模糊、Series/Season→NextUp 单集解析、音频放行与五大播放器切换前端资产 |
