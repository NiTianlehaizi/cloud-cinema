# 方案一设计文档：Tauri v2（Rust + React）多网盘直连 / OpenList / 本地一体桌面影院发布版

> 文档定位：面向 GitHub 开源发布版的完整工程架构设计（方案一）  
> 核心目标：纯本地免常驻后端、现代窗口化桌面 UI、夸克/115 融合优化直连 + 多网盘扩展 + OpenList/WebDAV/STRM/本地统一接入、蓝光原盘（Remux / BDMV / ISO）支持、设置内自由切换五大播放器框架（PotPlayer / VLC / mpv / KMPlayer / 按需安装内置播放器）、剧集与单集双层标签精致刮削。  
> 配套方案二（Jellyfin 零魔改网盘直连适配）见：`docs/design-02-jellyfin-cloud-bridge.md`。两套方案可共享同一个 Rust 核心库 `crates/cloud-core`。

---

## 一、夸克 + 115 协议深度比对与融合优化（QuarkBox vs YunX-Desktop 源码级结论）

经对本地克隆并已 Fork 的 `hongyanmo/QuarkBox`（MIT）与 `tidain/YunX-Desktop`（AGPL-3.0）逐行源码核验，二者在夸克和 115 协议上**各有致命短板与核心优势**，直接照搬任何一家都会踩坑，**最优解是融合优化版内核**。

### 1.1 夸克网盘源码级比对与优化方案

| 对比维度 | `QuarkBox/native/QuarkClient.cs`（MIT） | `YunX-Desktop/.../QuarkApi.kt`（AGPL-3.0） | 本方案融合优化决策 |
|---|---|---|---|
| **登录方式** | **纯 HTTP 扫码登录**（`getTokenForQrcodeLogin` → 轮询 `getServiceTicketByQrcodeToken` → 跟踪重定向换取 `__puus`/`__pus`）+ Cookie，零浏览器依赖 | 依赖 200 MB JCEF 内嵌 Chromium 网页登录 + 浏览器 Cookie 导入 | **主用 QuarkBox 纯 HTTP 扫码登录** + 手动/浏览器 Cookie 导入（无需打包 Chromium） |
| **大文件 `23018` 绕过 UA** | 较新：`quark-cloud-drive/3.12.1 ... Electron/24.1.3.8 ... Channel/pckk_other_ch` | 较旧：`quark-cloud-drive/2.5.20 ... Electron/18.3.5.12`；但下载接口带 `sys=win32&ve=3.23.2` 参数 | **采用 QuarkBox 3.12.1+ 可配置 PC Client UA** + YunX 下载查询参数（`pr=ucpro&fr=pc&sys=win32&ve=3.23.2`） |
| **`__puus` 会话保活（防 412）** | 仅被动捕获响应 `Set-Cookie`，**无主动续期**，长时间播 2.5 小时原盘易半途 412 | **提前 90 分钟主动刷新**：剥离 `__puus` 调用 `GET /1/clouddrive/config?pr=ucpro&fr=pc` 触发重发（对齐 AList） | **必须合入 YunX 的 90 分钟主动续期机制** + 403/412 触发时立刻强制刷新并重试 |
| **大目录分页遍历** | 传 `_size=100`，无按 `fid` 去重防死循环保护 | **明确实测单页上限为 50**（传更大可能被截断），采用 `pageSize=50` + `LinkedHashMap<fid>` 去重 + 零新增立即终止 | **必须采用 `pageSize=50` + `fid` 去重 + 零新增早停**，杜绝大剧集库漏集或死循环 |
| **CDN 节点处理** | 直接请求服务端下发直链 | `QuarkCdn.kt` 明确踩坑总结：**严禁改写 CDN Host 或提前 GET 探测**，否则耗额度且触发节点绑定签名 412 | **严格保持原样直链 Host，不改写、不预探测** |
| **多账号回写隔离** | 单账号配置覆盖写入 | `cookieSink(merged, requestCookie)` 按请求 Cookie 精确匹配账号回写 | **采用多账号 `account_id` 隔离表**，支持多夸克账号并存不串 Cookie |
| **流式播放 & 兜底** | 有 `/file/v2/play` 云端转码多清晰度兜底 + `LocalStreamProxy` 8×2MB 实时加速 | 仅离线分片下载器 `ChunkDownloader`（面向落盘），无实时 Range 拖拽流代理；有**免转存分享直链**（`getShareDownloadLinkWithoutSave`） | **保留 `LocalStreamProxy` 升级版 + 云端转码兜底 + 可选分享链接免转存直播** |

### 1.2 115 网盘源码级比对与优化方案

| 对比维度 | `QuarkBox/native/Netdisk115Client.cs`（MIT） | `YunX-Desktop/.../Pan115Api.kt + Pan115Constants.kt`（AGPL-3.0） | 本方案融合优化决策 |
|---|---|---|---|
| **客户端 UA 版本（关键防 `50029`）** | **硬编码旧版 `115Browser/27.0.5.7`**（随时可能被 115 报 `50029 版本过低` 拒发直链） | **启动时免登录动态请求 `https://appversion.115.com/1/web/1.0/api/chrome`** 读取 `data.win.version_code`（已至 `36.0.1+`）动态拼装 UA | **必须采用动态版本拉取 + 本地缓存兜底**，永不因 115 升级版本而需重发客户端 |
| **CDN 900 秒临时 Cookie 隔离** | 把 `proapi` 响应的 `Set-Cookie` **直接覆盖并持久化写入登录 `config.json`**，长期污染登录态 | **严格区分 `loginCookie` 与 `cdnCookie`（900s 有效）**，拉流时动态拼接 `mergeCookies(loginCookie, cdnCookie)`，缺它必报 `403 no cookie value` | **必须分离持久化登录 Cookie 与单次直链绑定的临时 CDN Cookie** |
| **登录方式** | **纯 HTTP 扫码登录**（`qrcodeapi.115.com` → `passportapi.115.com/app/1.0/web/1.0/login/qrcode`）+ Cookie | 依赖 JCEF Chromium 网页登录 | **主用 QuarkBox 纯 HTTP 扫码登录** + Cookie 导入 |
| **接口限速保护** | **内置 260 ms 请求节流门控（`WaitThrottleAsync`）**，保护扫描期不触发 115 风控 | 仅面向单次浏览/下载，无递归扫库节流 | **保留并升级为可配置令牌桶节流（默认 300 ms/req + 遇错指数退避）** |
| **直链通道与兜底** | `M115Crypto`（1024-bit RSA + XOR）调用 `proapi.115.com/app/chrome/downurl` → 失败回退 `android/2.0/ufile/download` → 云端 HLS `webapi.115.com/files/video` | `proapi.115.com/app/chrome/downurl` → 失败回退 `webapi.115.com/files/download`（小文件兜底）+ 分享直链 `share/downurl` | **三段式优先级**：`app/chrome/downurl`（动态 UA）→ `android/2.0/ufile/download` → 小文件 `files/download` / 云端 HLS 兜底 |
| **请求头规范** | 统一用 `UA_115_BROWSER` | 业务 API 用桌面 Chrome `WEB_UA` + `X-Requested-With: XMLHttpRequest`；仅取直链和拉流用动态 `CLIENT_UA` | **业务 API 与直链拉流分离 UA**，显著降低 115 账号风控概率 |

### 1.3 开源发布版的协议合规策略：MIT 主程序 + AGPL-3.0 独立进程扩展包（兼得双生态）

为了**同时满足「主程序保持 MIT 自由度」与「合规复用 `YunX-Desktop`（AGPL-3.0）的 UC / 123 / 139 / 迅雷 / 光鸭 / 蓝奏等多网盘直连」**，本发布版采用 **独立进程外部驱动插件架构（External Provider Plugin Protocol）**：

1. **主仓库 `cloud-cinema`（MIT 协议）**：
   - 原生内置：**夸克 + 115（融合优化版）+ OpenList/WebDAV + 本地/STRM**、`LocalStreamProxy`、蓝光原盘引擎、五大播放器框架与剧集/单集双层标签系统。
   - 定义极简、MIT 开源的外部驱动协议（`crates/provider-plugin-sdk`），采用本机回环 HTTP + JSON（每次启动随机 Bearer Token 鉴权），仅 4 个标准端点：
     - `GET  /provider/health` → 返回插件支持的网盘清单（`providers: ["uc","123","139","xunlei","guangya"]`）、版本与运行状态；
     - `POST /provider/auth` → 发起扫码/账号登录、轮询状态或校验凭证；
     - `POST /provider/list` → 传入 `{ provider, account_id, node_id }` 返回标准 `Vec<RemoteEntry>`；
     - `POST /provider/resolve` → 传入 `{ provider, account_id, entry, force_refresh }` 返回标准 `ResolvedStream`（含直链 URL、必需请求头与过期时间）。
2. **独立扩展包仓库 `cloud-cinema-providers-extra`（AGPL-3.0 协议）**：
   - 合规移植 `YunX-Desktop` 的 UC / 123 / 139 / 迅雷 / 光鸭 / 蓝奏等驱动，编译为独立轻量二进制 `providers-extra.exe`。
   - **用户体验与“按需安装内置 `libmpv`”完全一致**：用户在设置页点击**「一键安装多网盘直连扩展包」**，下载至应用私有目录后由主程序按需拉起并通过本机 HTTP JSON 通信，界面上与原生夸克/115 无任何割裂感。
3. **合规边界清晰**：
   - 主程序脱离扩展包即可独立完整运行（MIT 协议），不与 AGPL-3.0 代码静态/动态链接，也不共享内存数据结构；
   - 扩展包以独立进程运行，完整以 AGPL-3.0 开源并显式致谢 `CYQawa/YunX` 与 `tidain/YunX-Desktop`；
   - 社区开发者亦可用 Rust / Go / Python 按同一套 4 端点协议编写任何第三方网盘插件。

---

## 二、总体系统架构（Tauri v2 + 共享 Rust 核心 `cloud-core`）

```mermaid
flowchart TB
    subgraph UI["Tauri v2 前端层 (React + TypeScript + Tailwind + shadcn/ui)"]
        Wall["现代窗口化海报墙<br/>(虚拟滚动 / 跨源合并徽标 / Win11 Mica)"]
        Series["剧集与单集双层详情页<br/>(剧集标签 + 单集剧照/简介/客串/技术与自定义标签 + 防剧透模糊)"]
        Settings["设置中心<br/>(多账号网盘 / OpenList-WebDAV / 本地-STRM / 五大播放器框架切换 / 内置引擎一键安装)"]
    end

    subgraph Core["共享 Rust 核心 crate: cloud-core (Tokio 异步引擎)"]
        Providers["统一存储抽象层 trait StorageProvider<br/>Quark | 115 | OpenList/WebDAV | Local/STRM | 可选 Extra Clouds"]
        Scraper["刮削与防和谐清洗引擎<br/>QuarkBox规则清洗 + TMDB整季批量 + 豆瓣/Bangumi + NFO读写"]
        DB["本地 SQLite (sqlx)<br/>片库 / 剧集与单集双层标签表 / 播放进度 / AES-GCM 加密凭证"]
        Proxy["升级版 LocalStreamProxy (axum)<br/>多流并发池 | 8×2MB Range 预取 | 256KB快启 | EOF加速 | 403/412自动换链"]
        Bluray["蓝光原盘引擎<br/>模式A: 零驱动 .mpls/UDF Range解析 | 模式B: 本地环回WebDAV / 可选WinFsp虚拟只读盘"]
        PlayerMgr["统一播放器调度器 trait PlayerAdapter<br/>PotPlayer | VLC | mpv | KMPlayer | 按需安装内置 libmpv"]
    end

    UI <-->|Tauri IPC Commands & Events| Core
    Providers --> Scraper --> DB
    Providers --> Proxy
    Proxy --> Bluray
    Proxy --> PlayerMgr
    Bluray --> PlayerMgr
    PlayerMgr -->|实时进度回写 & 自动连播| DB
```

---

## 三、核心模块详细设计

### 3.1 统一数据源抽象层（`trait StorageProvider`）

所有来源（网盘直连、OpenList/WebDAV、本地磁盘、`.strm`）在 Rust 中统一实现以下 Trait，彻底解耦刮削、代理与播放器：

```rust
#[async_trait]
pub trait StorageProvider: Send + Sync {
    fn provider_id(&self) -> &'static str; // "quark" | "115" | "openlist" | "webdav" | "local" | "strm"
    async fn list_dir(&self, node_id: &str) -> Result<Vec<RemoteEntry>>;
    async fn resolve_stream(&self, entry: &RemoteEntry, force_refresh: bool) -> Result<ResolvedStream>;
    async fn fetch_small_bytes(&self, entry: &RemoteEntry, range: Option<(u64, u64)>) -> Result<Vec<u8>>;
    async fn health_check(&self) -> Result<AccountStatus>;
}

pub struct ResolvedStream {
    pub url: String,
    pub headers: HeaderMap,         // UA / Referer / Origin / Cookie (含115临时900s CDN Cookie)
    pub content_length: Option<u64>,
    pub expires_at_ms: i64,
    pub is_hls: bool,
    pub fallback_variants: Vec<StreamVariant>,
}
```

#### 四类接入模式的关键约束
1. **网盘直连（Quark / 115 / 可选扩展）**：
   - 入库扫描仅调目录列举 API + 节流门控，**绝不触发下载直链或 `ffprobe`**。
   - 跨源同片自动合并（借鉴 QuarkBox）：同一部电影/剧集同时存在于夸克、115、OpenList、本地时，合并为一张海报卡片并显示多源徽标（如 `夸克 · 115 · 本地`），单集播放时可一键切换路线。
2. **OpenList / WebDAV 直连（免 STRM 也能高速不风控）**：
   - 支持 **OpenList HTTP API**（`/api/fs/list`、`/api/fs/get`）与标准 **WebDAV**（`PROPFIND Depth: 1`）。
   - **纯目录文件名刮削**：扫描期零视频流字节读取、零 `ffprobe`，缓存目录树到 SQLite，速率等同网盘直连；播放时优先识别 302 重定向目标并交由 `LocalStreamProxy` 多线程拉流。
3. **本地目录 / SMB / `.strm`**：
   - 扫描本地目录或 NAS SMB 路径时，遇到 `.strm` 文件仅读取首行 URL 作为流地址，文件名照常参与季集解析与刮削；同时自动读取同目录 `.nfo`、`poster.jpg`、`-thumb.jpg` 与外挂字幕，完美兼容 SmartStrm / AutoSymlink / MoviePilot 老资产。
4. **凭证安全存储**：
   - 借鉴 `YunX-Desktop` 的 `AuthCrypto`：所有网盘 Cookie / JWT / WebDAV 密码使用 Windows DPAPI 或用户主密钥派生的 **AES-256-GCM** 加密存入 SQLite，支持一键导出/导入加密认证备份换机。

---

### 3.2 升级版 Rust `LocalStreamProxy`（`axum` + `tokio` + `reqwest`）

针对 `QuarkBox/native/LocalStreamProxy.cs` 的单活跃流与缺换链短板，Rust 版做如下生产级重构：

1. **多流并发池（Multi-Stream Session Pool）**：
   - 使用 `DashMap<StreamToken, Arc<StreamSession>>` 支持多路并发活跃流（按空闲 TTL 15 分钟 + 全局内存上限 LRU 回收），**不再在注册新流时暴力取消旧流**——确保蓝光 BDMV 多文件同时读取、外挂字幕同步加载、以及播放器双连接预读互不中断。
2. **有界多线程分片预取（兼顾 4K 100Mbps 原盘与低内存）**：
   - 块大小：`2 MB`（可在设置中调至 `4 MB` 适配 80+ Mbps 4K Remux）。
   - 单流并发：`6–8` 并发 Range 请求（对 115 / 夸克按供应商可独立配置上限，默认 8 线程）。
   - 预取窗口：向前预取 `8` 块（`16–32 MB`），单流缓存上限 `16` 块（`32–64 MB`），严格内存封顶。
   - **冷启动与拖拽双快路径**：
     - 文件头 `0..256 KB` 旁路直出并同时异步预热 Chunk 0..N，冷启动首帧 `< 1s`。
     - 文件尾 `total - 2 MB .. total` 快速路径直出，保障 MKV `Cues` / MP4 `moov` 秒开与拖拽不转圈。
3. **透明 403 / 412 无感续链（突破长时间观影断流）**：
   - 每个 `StreamSession` 绑定 `Arc<dyn StorageProvider>` 与 `RemoteEntry`；当上游分片返回 `403`、`412` 或 `410` 时，通过 `tokio::sync::Mutex` 单飞锁（Singleflight）调用 `provider.resolve_stream(&entry, true)` 刷新直链与临时 CDN Cookie（夸克同步检查 `__puus` 刷新），随后静默重发当前分片请求，播放器侧完全无感。
4. **实时码率与读取进度遥测**：
   - 记录滑动窗口吞吐速率（供 UI/HUD 展示）以及 `last_served_byte_offset / total_size`（作为 KMPlayer 等无 IPC 播放器的备用进度估算依据）。

---

### 3.3 蓝光原盘（Remux / BDMV / ISO）全兼容方案

无论用户后续选择哪一个播放器框架，蓝光原盘在底层被统一识别为三类资产，并提供**两档访问能力**：

| 原盘形态 | 扫描识别规则 | 模式 A：零驱动直出模式（默认，免装驱动） | 模式 B：真原盘虚拟盘模式（完整菜单/章节） |
|---|---|---|---|
| **Remux 单文件**（`.mkv` / `.m2ts`） | 扩展名 + 文件名标签（`REMUX` / `BluRay`） | 直接走 `LocalStreamProxy` HTTP Range 加速流 | 同左（无需虚拟盘） |
| **BDMV 文件夹**（含 `BDMV/index.bdmv`、`PLAYLIST/*.mpls`、`STREAM/*.m2ts`） | 扫描器检测到子目录含 `BDMV/index.bdmv` 时将父目录归并为一个影视条目（含剧集蓝光盘多集映射） | Rust 仅拉取几 KB 的 `*.mpls` 二进制文件解析播放列表（过滤花絮，按总时长排序列出主片或每集对应 `.mpls`）；单段 `.m2ts` 直接 HTTP 输出，多段无缝分支（Seamless Branching）由 `LocalStreamProxy` 按字节偏移表虚拟拼接为单一连续 `.m2ts` HTTP 流 | Rust 内置 **本地环回 WebDAV 服务**（`http://127.0.0.1:<port>/dav/...`）或可选一键安装的 **WinFsp 虚拟只读盘**（如 `M:\<DiscName>\BDMV\index.bdmv`），所有底层文件读写穿透到 `LocalStreamProxy` 2MB 多线程分片缓存，直接把虚拟本地路径交给所选播放器！ |
| **蓝光 `.iso` 镜像** | 扩展名 `.iso` 且体量 > 1 GB | Rust 仅通过数次 KB 级 HTTP Range 请求解析 ISO 内 **UDF 文件系统目录树**，定位内部 `BDMV/PLAYLIST/*.mpls` 与 `STREAM/*.m2ts` 的准确字节偏移，由 `LocalStreamProxy` 直接将目标区间暴露为标准 HTTP `.m2ts` 流（零驱动、秒开、可切换正片/剧集） | 通过内置 **WinFsp 虚拟只读盘** 将远端 `.iso` 暴露为本地只读文件 `M:\<Movie>.iso`（支持随机读 + 多线程预取），交由 PotPlayer / VLC / mpv / 内置 `libmpv` 原生加载 |

> **关键体验设计**：在设置 → 蓝光原盘策略中提供开关：**「零驱动主片直出（推荐，开箱即用）」** 与 **「虚拟盘完整原盘模式（需安装轻量 WinFsp 运行时，支持完整蓝光菜单与切换）」**，两模式均可搭配任意播放器框架。

---

### 3.4 设置页自由切换：五大播放器框架统一调度（`trait PlayerAdapter`）

**核心原则**：无论影片是普通 1080P、4K HDR Remux 还是蓝光原盘（BDMV / ISO），用户均可在「设置 → 播放器框架」中选择默认播放器（并支持在详情页右键临时切换“用其他播放器打开”）。

#### 五大播放器框架详细技术规格矩阵

| 播放器框架 | 唤起与参数规范 | 字幕加载机制 | 蓝光原盘兼容（Remux / BDMV / ISO） | 播放进度同步机制（回写 SQLite + 自动连播） |
|---|---|---|---|---|
| **1. PotPlayer（默认）** | 自动探测注册表/默认安装路径 `PotPlayerMini64.exe`：`"<target>" /title="<title>" /seek=HH:MM:SS /sub="<utf8_sub>" /current` | 云端字幕预下载并转 UTF-8 缓存本地，经 `/sub` 传入 | Remux 走 HTTP 代理流；BDMV/ISO 零驱动走虚拟 `.m2ts` 流，虚拟盘模式直传 `M:\...\index.bdmv` 或 `.iso`；完美保留 madVR 与源码直通 | **精确同步**：Rust `windows` crate 按子进程 PID 定位 `PotPlayer64`/`PotPlayer` 窗口句柄，每秒 `SendMessageW(hwnd, WM_USER(0x0400), wParam, 0)` 查询 `0x5004`（当前 ms）、`0x5002`（总时长 ms）、`0x5006`（状态 2=播/1=停/0=止） |
| **2. mpv（外部独立版）** | `mpv.exe "<target>" --force-media-title="<title>" --start=<sec> --sub-file="<utf8_sub>" --input-ipc-server=\\.\pipe\cloudmedia-mpv-<id>`（支持加载用户自定义 `mpv.conf`） | `--sub-file` 传入，支持同时传多条外挂字幕 | Remux 走 HTTP 代理流；虚拟盘模式支持 `bd://<title>/<path>` 与原生 `gpu-next` 杜比视界色调映射 | **精确事件驱动同步**：Rust 连接 Windows Named Pipe JSON IPC，订阅 `observe_property`（`time-pos`、`duration`、`pause`、`eof-reached`） |
| **3. VLC** | `vlc.exe "<target>" --meta-title="<title>" --start-time=<sec> --sub-file="<utf8_sub>" --extraintf=http --http-host=127.0.0.1 --http-port=<port> --http-password=<rand>` | `--sub-file` 传入 | Remux 走 HTTP 代理流；虚拟盘模式支持 `bluray:///<path>`（可选 `--no-bluray-menu` 跳过 Java 菜单直进主片） | **精确同步**：Rust 定时 GET `http://127.0.0.1:<port>/requests/status.json` 读取 `time`、`length`、`state` |
| **4. KMPlayer** | 自动探测 `KMPlayer64.exe` / `KMPlayer.exe`：`"<target>"`（旧版 32 位额外传 `/sub "<utf8_sub>"`；64X 模式下优先把同名同目录字幕暴露在虚拟路径旁或提示一键拖入） | 旧版 `/sub`；虚拟盘模式下利用同目录同名自动加载 | Remux 走 HTTP 代理流；BDMV/ISO 零驱动走虚拟 `.m2ts` 流或虚拟盘路径 | **组合估算兜底**：KMPlayer 64X 无标准外部进度 IPC，采用「`LocalStreamProxy` 实际读取字节比例 + 进程存活有效观影时长」双指标推算进度，达阈值自动标记已看（支持手动微调） |
| **5. 按需安装内置播放器框架（`libmpv`）** | **基础安装包不内置 DLL**（保持 ~12 MB）；用户在设置页点击**「一键安装内置播放器」**，自动测速优选 GitHub 镜像下载 `libmpv-2.dll` 至 `%LOCALAPPDATA%\<App>\engines\libmpv\`（支持随时更新/卸载，不污染系统 PATH） | 调用 `mpv_command("sub-add", ...)` 动态加载、支持实时切换内封/外挂与样式调节 | **全原生无痛支持**：D3D11 硬解 + `vo=gpu-next`/`libplacebo`（杜比视界 P5/P7/P8 不偏色）+ 原生实时码率/色域 HUD + 虚拟盘模式支持 `bd://` | **零延迟内存级同步**：直接通过 `libmpv` C FFI 事件循环实时回调 `time-pos`/`duration`，支持无缝自动连播下一集、跳过片头片尾 |
| **6. 自定义外部播放器（扩展位）** | 支持用户填写任意 `.exe` 路径与参数模板（`{url}`、`{title}`、`{seek_hms}`、`{seek_sec}`、`{sub}`），如 MPC-HC / MPC-BE | 模板占位符注入 | 同上 | 进程退出监听 + `LocalStreamProxy` 字节进度估算 |

#### 内置播放器渲染集成方式
- 借鉴 `QuarkBox` 与 `YunX-Desktop` 的桌面原生嵌入实践：当用户启用已安装的内置 `libmpv` 时，在 Tauri 主窗口内创建独立原生无边框播放视图（或独立播放窗口 HWND），由 `libmpv` 通过 `wid` 绑定 D3D11 表面直接渲染，叠加轻量悬浮透明控制栏（播放/暂停、进度条、音轨/字幕、清晰度/线路切换、实时码率 HUD `I` 键开关），彻底避免 WebView 视频解码开销。

#### 增补：从「内置 libmpv」扩展到「用户自带播放器」

本节原方案只覆盖内置 `libmpv` 的真嵌入（`wid` 纹理绑定）。若要支持**用户自己的外部播放器**（PotPlayer、MPC 等，它们没有 `wid` 这类接口），必须改用 Win32 **窗口收养**（`SetParent` 成 `WS_CHILD`），即方案五定义的 **L1 级**。

该路径的两个致命风险已通过 P0 最小工程实测证伪：

1. `SetParent` 对 PotPlayer 有效（`WS_CHILD` 成立、去边框成功、画面精确填满区域）；
2. 但 PotPlayer 默认**全屏启动**时会守护自身尺寸（`2560×1440` 无法被 `SetWindowPos` 改变），必须在嵌入前先发 `ESC` 退出全屏，否则是"看起来嵌了、实际盖住一切"的假成功；
3. WebView2 以 `Transparent` 背景叠加在原生视频之上可行，网页控制条能浮在画面之上。

完整实证数据、内核能力分级（L0–L3）与统一适配契约见 [design-05-player-kernel-adapter.md](design-05-player-kernel-adapter.md)。

---

### 3.5 剧集与“单集标签”双层刮削显示体系（超越 Ghosten-Player）

#### 1. 刮削管线（快 + 准 + 抗网盘防和谐命名）
1. **文件名与目录清洗（移植 QuarkBox MIT `MediaParser`）**：
   - 自动清洗网盘防和谐混淆字符（如 `大BB朝1566`、`黑丨镜`、`奥G赛`、`4K修复版`、`全弹幕版`、`内嵌双语字幕`），自动跳过无意义修饰目录并回退父目录提取真实剧名与年份。
   - 正则提取 `SxxExx` / `第x季` / `EPxx` / 绝对集数 + 单集文件技术参数标签（分辨率、HDR/DV、封装、音轨、原盘标识）。
2. **多源融合刮削**：
   - **优先读取本地 `.nfo` & `-thumb.jpg`**（零网络消耗，兼容 TMM / Kodi / Jellyfin）。
   - **主在线源 TMDB**：剧集识别后，按季调用 `/tv/{id}/season/{season}`（**1 次请求拿回整季所有集**的 `still_path` 横向剧照、`name` 单集标题、`overview` 分集简介、`air_date` 首播日期、`runtime` 时长、`vote_average` 单集评分、`crew` 单集导演/编剧、`guest_stars` 客串演员）。
   - **中文/番剧补全源**：当 TMDB 缺失中文单集简介或剧名识别度低时，自动回退 **豆瓣 / 猫眼（QuarkBox 策略）+ Bangumi（日漫单集标题/简介/标签极全）** 补全。
   - **本地持久化与防覆盖**：所有海报与单集剧照异步下载缓存在本地磁盘（通过 Tauri 自定义资产协议 `asset://` 毫秒级渲染）；支持单部剧或单集手动重新匹配（输入 TMDB ID / 豆瓣 ID）并打上 `ManualLocked`，重新扫库永不覆盖。

#### 2. SQLite 核心表结构（重点展示双层标签模型）

```sql
-- 剧集 / 电影主表
CREATE TABLE media_items (
    id              TEXT PRIMARY KEY,
    kind            TEXT NOT NULL,          -- 'movie' | 'tv'
    tmdb_id         INTEGER,
    douban_id       TEXT,
    bgm_id          INTEGER,
    title           TEXT NOT NULL,
    original_title  TEXT,
    year            INTEGER,
    overview        TEXT,
    poster_local    TEXT,
    backdrop_local  TEXT,
    logo_local      TEXT,
    rating          REAL,
    status          TEXT,                   -- Returning / Ended / etc.
    manual_locked   INTEGER DEFAULT 0,
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL
);

-- 单集表（电影对应单条默认记录，剧集每集独立记录）
CREATE TABLE episodes (
    id                  TEXT PRIMARY KEY,
    media_id            TEXT NOT NULL REFERENCES media_items(id) ON DELETE CASCADE,
    season_number       INTEGER NOT NULL DEFAULT 1,
    episode_number      INTEGER NOT NULL DEFAULT 1,
    title               TEXT,               -- 单集标题
    overview            TEXT,               -- 单集剧情简介
    still_local         TEXT,               -- 单集横向剧照本地缓存路径
    air_date            TEXT,               -- 首播日期
    runtime_sec         INTEGER,
    rating              REAL,               -- 单集评分
    director            TEXT,               -- 单集导演
    guest_stars_json    TEXT,               -- 单集客串演员列表（JSON）
    skip_intro_sec      INTEGER DEFAULT 0,
    skip_ending_sec     INTEGER DEFAULT 0,
    watched             INTEGER DEFAULT 0,
    position_sec        INTEGER DEFAULT 0,
    duration_sec        INTEGER DEFAULT 0,
    favorite            INTEGER DEFAULT 0,
    last_played_at      INTEGER,
    manual_locked       INTEGER DEFAULT 0
);

-- 跨源物理文件映射表（支持同一集绑定夸克/115/OpenList/本地多个清晰度或原盘源）
CREATE TABLE media_files (
    id              TEXT PRIMARY KEY,
    episode_id      TEXT NOT NULL REFERENCES episodes(id) ON DELETE CASCADE,
    source_id       TEXT NOT NULL,          -- 对应账号/WebDAV/本地库配置 ID
    provider        TEXT NOT NULL,          -- 'quark' | '115' | 'openlist' | 'webdav' | 'local' | 'strm'
    remote_id       TEXT NOT NULL,          -- fid / pickcode / 相对路径 / strm路径
    file_name       TEXT NOT NULL,
    file_size       INTEGER DEFAULT 0,
    disc_type       TEXT,                   -- NULL | 'remux' | 'bdmv' | 'iso'
    mpls_playlist   TEXT,                   -- 若为蓝光原盘剧集，记录对应的 *.mpls 编号
    tech_badges_json TEXT                   -- ["4K","REMUX","DV","Atmos","中字"]
);

-- 统一双层标签表（同时支持剧集标签与单集标签，支持按标签筛选与点击跳转）
CREATE TABLE tags (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    name        TEXT NOT NULL,
    category    TEXT NOT NULL,              -- 'genre' | 'studio' | 'keyword' | 'episode_type' | 'tech' | 'source' | 'person' | 'custom'
    UNIQUE(name, category)
);

CREATE TABLE media_tags (
    media_id    TEXT NOT NULL REFERENCES media_items(id) ON DELETE CASCADE,
    tag_id      INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    PRIMARY KEY (media_id, tag_id)
);

CREATE TABLE episode_tags (
    episode_id  TEXT NOT NULL REFERENCES episodes(id) ON DELETE CASCADE,
    tag_id      INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    origin      TEXT NOT NULL DEFAULT 'scraped', -- 'scraped' | 'parsed' | 'user'
    PRIMARY KEY (episode_id, tag_id)
);
```

#### 3. 单集 UI 展示细节
- **剧集页顶部**：沉浸式宽屏剧照背景 + 透明片名 Logo + 剧集级标签条（类型、制片厂、关键词、多网盘可用源徽标）。
- **分集列表区（核心精致点）**：
  - 左侧 16:9 高清横向单集剧照（带未看剧集**防剧透高斯模糊开关** + 底部播放进度条 + 右上角时长/已看勾选）。
  - 右侧展示：`E01 · 单集标题` + **单集评分/首播日期** + **单集标签 Chip 栏**（自动展示如 `4K`、`BDMV`、`DV`、`Atmos`、`夸克直连`、`高能回/SP`、单集导演/客串嘉宾 Chip，以及用户自定义单集标签 + `+ 添加标签` 按钮）+ 可折叠分集简介。
  - 点击任意标签即可全局筛选同标签剧集或单集；支持一键导出标准 Kodi/Jellyfin `.nfo`（将单集标签写入 `<tag>` 节点）。

---

## 四、Monorepo 工程结构与 GitHub 发布规划

```text
cloud-cinema/                       # GitHub 主开源仓库根目录（MIT 协议）
├── crates/
│   ├── provider-plugin-sdk/        # 外部云盘插件 4 端点本地 HTTP JSON 协议类型（MIT）
│   ├── cloud-core/                 # 共享核心库（同时供给方案一 Tauri 与方案二 Jellyfin Sidecar，MIT）
│   │   ├── src/crypto.rs           # 115 M115 RSA+XOR 加解密 + AES-256-GCM 凭证保险箱
│   │   ├── src/providers/          # quark.rs / pan115.rs / openlist_webdav.rs / local_strm.rs / external_plugin.rs
│   │   ├── src/proxy/              # LocalStreamProxy 多流加速池 + 403/412自动换链 + 吞吐/字节进度遥测
│   │   ├── src/bluray/             # .mpls 二进制解析 / 虚拟连续流映射 / 环回WebDAV & WinFsp 接口
│   │   ├── src/scraper/            # QuarkBox清洗器 / TMDB整季批量 / NFO 双层标签读写
│   │   ├── src/player/             # PotPlayer / VLC / mpv / KMPlayer / libmpv 调度 + 字幕转码
│   │   └── src/db/                 # SQLite 迁移、双层标签查询、跨源合并与进度表
│   └── cloud-bridge/               # 方案二独立 CLI/Daemon 二进制（供 Jellyfin Sidecar 使用，MIT）
├── apps/
│   └── desktop/                    # 方案一 Tauri v2 桌面端（src-tauri + React/Vite/Tailwind，MIT）
├── jellyfin-plugin/                # 方案二 轻量 MIT Jellyfin C# 插件（可选安装）
└── .github/workflows/release.yml   # GitHub Actions 自动构建 Win x64 MSI/NSIS 安装包 + 便携 zip

# 独立扩展包仓库（AGPL-3.0 协议，用户按需一键安装，与主程序进程隔离）
cloud-cinema-providers-extra/       # 移植 YunX-Desktop 的 UC/123/139/迅雷/光鸭 等驱动，实现 provider-plugin-sdk 4 端点协议
```

### 分阶段实施里程碑
- **M1（核心可播 MVP）**：搭建 Monorepo + `cloud-core`（夸克/115 融合优化内核 + OpenList/WebDAV + Local/STRM + Rust 多流 `LocalStreamProxy`）+ Tauri v2 窗口化海报墙 + PotPlayer 默认唤起。
- **M2（单集标签与五大播放器闭环）**：TMDB 整季单集刮削 + 双层标签数据库与前端展示 + 防剧透模糊 + PotPlayer (`WM_USER`) / mpv (Named Pipe) / VLC (HTTP) / KMPlayer / 一键在线安装内置 `libmpv` 全套切换与进度同步。
- **M3（蓝光原盘与开源首发）**：BDMV `.mpls` + ISO UDF 零驱动解析 + 内置环回 WebDAV / 可选 WinFsp 虚拟盘真原盘模式 + 加密账号备份 + GitHub Actions 自动打包发布 `v1.0.0`。
