# 多网盘直连 / OpenList+STRM+WebDAV / 本地一体 Windows 桌面影院可行性分析报告

> 分析日期：2026-12-08  
> 源码核验范围：已克隆至本地 `repos/` 目录的 6 个开源仓库（`Ghosten-Player`、`Ghosten-Player-flutter-packages`、`QuarkBox`、`YunX`、`YunX-Desktop`、`jellyfin`）及前期需求记录（Gemini 分享链接）。

---

## 一、核心结论速览

| 决策问题 | 源码核验后的明确结论 |
|---|---|
| **夸克直连内核选 QuarkBox 还是 Ghosten-Player？** | **必须选 `QuarkBox`（MIT 协议）**。`Ghosten-Player` 的夸克直连、刮削与数据库内核**并未开源**，而是封装在 Android 专用的闭源预编译库 `lib-api-release.aar` 中，且前端为 AGPL-3.0 + 纯 Android 工程，完全不可复用。 |
| **做 Rust PC 版移植还是 Jellyfin 修改版？** | **强烈建议采用 Tauri v2（Rust 核心 + React/Tailwind 桌面前端）自研架构**，借鉴 Ghosten-Player 的单集展示模型与 QuarkBox 的夸克/代理内核；**不建议**二次开发 `jellyfin/jellyfin` 源码（架构重、强绑定本地路径、弃用 ISO、与 AGPL 协议冲突、调用 PotPlayer 只能靠外部脚本 hack）。 |
| **`YunX` / `YunX-Desktop` 对多网盘适配有无帮助？** | **极有帮助（技术上），但存在 AGPL-3.0 协议红线（合规上）**。二者源码包含夸克、115、123、139、迅雷、UC、百度、光鸭、蓝奏等 10 家网盘完整的个人文件列举与签名直链实现（含防 412 经验）；若你的发布版选择 **AGPL-3.0 开源**，可直接合规移植；若计划 **MIT/Apache 或闭源发布**，则不可直接搬运代码，应仅采用 MIT 的 QuarkBox（夸克+115）+ OpenList 覆盖其余 40+ 网盘。 |
| **OpenList 方案：直接 WebDAV 行不行，还需要 STRM 吗？** | **自研客户端下“直接 WebDAV / OpenList API”完全可行，且不慢也不易风控**——前提是刮削器**只列目录+文件名匹配，绝不在入库期执行 ffprobe 或抽帧**。同时顺手支持 `.strm`（仅需 ~50 行代码）可无缝兼容老用户的 SmartStrm / MoviePilot / 本地 NFO 资产，**建议三者并存（网盘直连 + OpenList/WebDAV + 本地/STRM）**。 |
| **原盘播放（Remux / BDMV / ISO）+ 默认 PotPlayer 可行吗？** | **完全可行，但需分两层设计**：单文件 Remux（`.mkv`/`.m2ts`）走多线程 `LocalStreamProxy` HTTP 直出 PotPlayer；**完整 BDMV 文件夹与 `.iso` 原盘**不能直接靠普通 HTTP URL 喂给 PotPlayer，需由 Rust 侧提供 **内嵌本地环回 WebDAV / 可选 WinFsp 虚拟只读挂载**（底层仍走 2MB 多线程 Range 缓存），或 Rust 解析 `.mpls`/UDF 主片直出，实现真原盘菜单/章节/多音轨 + PotPlayer/madVR 渲染。 |
| **单集标签与分集精致刮削如何实现？** | 融合 **TMDB 整季批量接口**（单集剧照、单集标题、简介、播出日期、评分、导演/编剧、客串演员）+ **豆瓣/猫眼/Bangumi 补充** + **QuarkBox MIT 中文防和谐文件名解析** + **单集技术/来源/自定义标签体系**，超越 Ghosten-Player 原版体验。 |

---

## 二、6 个目标仓库源码级体检结果

### 1. `GhostenEditor/Ghosten-Player` 与 `Ghosten-Player-flutter-packages`
- **开源协议**：AGPL-3.0（强传染性）。
- **核心发现（最关键）**：
  - 仓库根目录仅有 `android/`，无 `windows/`、`macos/`、`linux/` 目录。
  - `Ghosten-Player` 本体仅是 Flutter UI 层；所有核心业务（`Api.driverInsert`、`Api.fileList`、`Api.playbackInfo`、`Api.tvSeriesScraperById`、`Api.tvEpisodeQueryById`、`Api.downloadTaskCreate`）全部经 `MethodChannel("com.ghosten.player/api")` 转发给 `ApiPlugin.kt`。
  - 检查 `repos/Ghosten-Player-flutter-packages/api/android/build.gradle`（第 83–86 行）证实：底层 `ApiService` 并非开源源码，而是构建时从 Release 下载的 **Android 闭源预编译产物 `lib-api-release.aar`（内含 JNI `.so` 动态库）**。
- **可借鉴资产（仅限设计参考，不拷贝代码）**：
  - `Ghosten-Player-flutter-packages/api/lib/src/models.dart` 中清晰定义了剧集与单集分层数据模型：
    - `TVSeries`：海报/背景/Logo、`genres`（类型）、`studios`（制片方）、`keywords`（关键词标签）、`seasons`、`nextToPlay`、`skipIntro/skipEnding`。
    - `TVEpisode`：单集独立横向剧照（`poster/still`）、单集标题、分集简介（`overview`）、首播日期（`airDate`）、时长（`duration`）、`guestStars`（客串演员）、`mediaCast` / `mediaCrew`（单集主创）、`fileInfo`（单集文件与媒体信息）、独立片头片尾跳过与观看进度。
  - `lib/pages/detail/series.dart` 与 `episode.dart` 的视觉层级与分集详情交互。

### 2. `hongyanmo/QuarkBox`（v2.0.0）
- **开源协议**：**MIT License**（最宽松，可安全用于 MIT / AGPL / 商业或开源发布版）。
- **代码架构**：Windows 端在 `native/` 目录，为纯 C# WPF（基于系统 `.NET Framework 4.x csc.exe` 编译，无 Visual Studio 依赖），另含 macOS（SwiftUI）、Android（Kotlin Compose）、iOS（SwiftUI）完整源码。
- **实测极高价值的 MIT 核心模块**：
  1. **`native/QuarkClient.cs`**（683 行）：
     - 完整夸克 APP 扫码登录流（`uop.quark.cn/cas/ajax/getTokenForQrcodeLogin` → 轮询 `getServiceTicketByQrcodeToken` → `pan.quark.cn/account/info?st=...` 换取 Cookie 并自动捕获 `Set-Cookie` 更新 `__puus` / `__pus`）。
     - 个人目录分页遍历：`/1/clouddrive/file/sort`。
     - **攻克大文件 `23018` 限制**：调用 `/1/clouddrive/file/download` 时使用 PC 客户端 UA（`quark-cloud-drive/3.12.1 ... Channel/pckk_other_ch`），绕过网页端大文件拦截，稳定拿回原画下载直链。
     - 字幕直链下载与 GBK/GB18030/UTF-16 自动转 UTF-8。
  2. **`native/LocalStreamProxy.cs`**（629 行）：
     - 零权限本机 `127.0.0.1` HTTP Range 多线程分片加速代理：8 并发 × 2 MB 块、向前预取 16 MB、单流严格封顶 28 MB 内存（LRU 淘汰）。
     - **256 KB 冷启动快路径**（秒开视频头）+ **文件尾 2 MB 快速路径**（解决 MKV `Cues` / MP4 `moov` 拖拽转圈）。
     - 禁用系统代理直连国内网盘 CDN（`UseProxy = false`）。
  3. **`native/Netdisk115Client.cs`**：已实现 115 网盘直连与跨云同片合并（`夸克 · 115` 双源徽标，同集择优切换）。
  4. **`native/MediaParser.cs`**（1078 行）：极贴合国内网盘痛点的防和谐/脏文件名清洗引擎（支持 `大BB朝1566`、`黑丨镜`、`奥G赛`、`4K修复版`、`全弹幕版` 等自动去噪与父目录回退识别，以及 `ManualLocked` 本地改名永不修改网盘原文件名）。
- **QuarkBox 源码暴露出的 5 处短板（需在我们的 Rust 架构中补齐）**：
  1. **元数据仅为剧集级豆瓣/猫眼/WMDB**（`MetadataService.cs`），**无 TMDB，无单集封面、单集简介、单集客串/标签**。
  2. **`LocalStreamProxy.cs` 每次 `RegisterStream` 会清空所有旧流**（仅允许单路活跃流），且未实现上游 403/412 过期自动刷新直链（仅原 URL 重试 1 次）。
  3. **`MediaParser.cs` 不识别 `.iso` 与 `BDMV` 原盘目录**（仅含 `.m2ts`/`.vob` 等单文件后缀）。
  4. **Windows 端仅集成内置 `libmpv`**，尚未支持调用外部 PotPlayer 及 Win32 进度回传（外部播放器仅在 Android/iOS 实现）。
  5. **UI 为老旧 .NET Framework 4.x 手写 WPF**（`MainViews.cs` 单文件 1500+ 行命令式布局），缺乏现代前端迭代效率，且不支持 OpenList / WebDAV / STRM / 本地盘。

### 3. `CYQawa/YunX` 与 `tidain/YunX-Desktop`
- **开源协议**：**AGPL-3.0**（仓库 README 明确强调：使用代码必须同样以 AGPL-3.0 开源）。
- **技术栈**：Android 为 Kotlin + Jetpack Compose；桌面端为 Kotlin + Compose Multiplatform + OkHttp + JCEF Chromium + SQLite。
- **对多网盘适配的真实帮助（源码核验）**：
  - 并非仅仅只能解析分享链接！检查 `repos/YunX-Desktop/desktop/src/main/kotlin/com/yunx/app/data/network/` 证实，其实现了 **10 家国内网盘的个人文件列表（`listCloudFiles`）+ 鉴权/加密 + 下载直链获取**：
    - `QuarkApi.kt` + `QuarkConstants.kt` + `QuarkCdn.kt`（含关键工程细节：`__puus` 提前 90 分钟通过 `/1/clouddrive/config` 主动续期；下载参数 `sys=win32&ve=3.23.2`；**`QuarkCdn.kt` 明确记录了踩坑结论：绝不可改写夸克 CDN host 或预先 GET 探测，否则触发 412 且消耗直链额度**）。
    - `UCApi.kt`（UC 网盘，与夸克同系协议）。
    - `Pan115Api.kt` + `Pan115Crypto.kt`（115 网盘加解密）。
    - `Pan123Api.kt` + `Pan123DeviceId.kt`（123 云盘 JWT + CRC32 签名）。
    - `C139Api.kt`（移动 139 云盘 AES 报文加密与签名头）。
    - `XunleiApi.kt` + `XunleiDeviceFingerprint.kt`（迅雷云盘设备指纹 + JWT）。
    - `GuangYaApi.kt`（光鸭云盘）、`BaiduApi.kt`（百度网盘，官方警告易风控）、`LanzouApi.kt` / `ILanzouApi.kt`。
  - 另外还提供浏览器 Cookie 一键导入、AES-GCM 加密多账号凭证备份等实用思路。
- **使用建议**：
  - **若你的发布版采用 AGPL-3.0 开源**：可将 `YunX-Desktop` 作为多网盘协议蓝本，逐个移植为 Rust `StorageProvider` 模块，合法合规且省去大量抓包逆向时间。
  - **若你的发布版希望采用 MIT / Apache-2.0（或商业闭源）**：严禁照搬或转译 `YunX` 代码；应仅复用 MIT 的 `QuarkBox`（夸克 + 115），其余网盘通过内置的 **OpenList / WebDAV 接入层**统一覆盖（OpenList 本身已稳定维护 40+ 网盘驱动）。

### 4. `jellyfin/jellyfin`
- **开源协议**：**GPL-2.0**（注意：**GPL-2.0 与 AGPL-3.0 不兼容**，不可把 `YunX` 或 `Ghosten-Player` 的 AGPL-3.0 代码直接并入 Jellyfin）。
- **源码核验结论**：
  - 工程体量庞大（2700+ 文件，ASP.NET Core + EF Core + FFmpeg 转码管线），且前端在独立的 `jellyfin-web` 仓库，改版需同时维护前后端两个重型上游分支。
  - **直连网盘侵入成本极高**：`LibraryManager`、`BaseVideoResolver`、`BdInfoExaminer` 强依赖本地 `IFileSystem` 文件路径，想把夸克直连 + `LocalStreamProxy` 原生揉进 Jellyfin 内核属于逆架构手术。
  - **原盘短板**：`BdInfoExaminer.cs` 仅支持本地文件系统路径下的 `BDMV` 目录；官方已弱化/弃用 `.iso` 流式播放；`.strm` 文件在 `BaseVideoResolver.cs` 中被视为单 URL 快捷方式，无法表达 BDMV 文件夹结构。
  - **PotPlayer 并非原生能力**：仍需常驻后台服务 + 浏览器 PWA + `embyToLocalPlayer` 外部脚本桥接。

---

## 三、关键技术难点可行性论证

### 1. OpenList 接入：直接 WebDAV 还是 OpenList + STRM？
用户疑问：**“OpenList+strm（直接 WebDAV 应该就行？）”**

- **为什么传统软件（Kodi / Jellyfin / Emby）直接挂载 WebDAV 会慢且容易触发风控？**  
  因为传统媒体中心把 WebDAV 当本地硬盘对待，扫描入库时会自动逐集打开视频流执行 `ffprobe` 探测编码、读取文件尾、甚至随机 seek 抽帧做缩略图，叠加同目录 `.nfo` / 字幕 / 海报高频 `PROPFIND`，瞬间击穿网盘 QPS 限制。
- **在自研桌面端中，直接 WebDAV / OpenList API 完全可行且极快：**
  - 刮削期**严格执行“纯元数据遍历模式”**：仅调用 WebDAV `PROPFIND`（深度 1 分页缓存）或 OpenList HTTP API（`/api/fs/list`）获取目录树与文件名，**入库阶段零视频字节请求、零 `ffprobe`**；所有海报、单集剧照、单集简介全部走 TMDB/豆瓣并缓存到本地 SQLite + 本地图片缓存目录。
  - 播放时再调用 OpenList `/api/fs/get` 或 WebDAV URL，由本机 `LocalStreamProxy` 接管 302 重定向、请求头透传与多线程 Range 加速。
- **为什么仍建议保留 `.strm` 与本地目录支持？**
  - 代码增量极小（~50 行：识别 `.strm` 扩展名 → 读取首行 URL 作为播放源，文件名照常参与刮削，并优先读取同目录已有 `.nfo` / `-thumb.jpg`）。
  - 可让已有 SmartStrm / AutoSymlink / MoviePilot 媒体库的用户**零迁移成本直接导入**，同时天然覆盖本地硬盘与 NAS SMB 共享。

### 2. 原盘播放（Remux / BDMV 文件夹 / ISO 镜像）+ 默认调用 PotPlayer
这是整个方案中**最容易被低估、但决定发布版上限**的技术点，必须按原盘形态分层解决：

| 原盘形态 | 传输与播放瓶颈 | 推荐落地方案（100% 适配 PotPlayer） |
|---|---|---|
| **单文件蓝光 Remux（`.mkv` / `.m2ts`）** | 高码率（50–100 Mbps）单连接卡顿、403/412 鉴权过期、拖拽 Cues 慢 | 走升级版 Rust `LocalStreamProxy`（8–12 线程 × 2–4 MB 分片 + 256 KB 首包快启 + 文件尾预取 + 403/412 静默换链），PotPlayer 直接打开 `http://127.0.0.1:<port>/s/<id>.mkv` |
| **BDMV 蓝光原盘文件夹**（含 `BDMV/index.bdmv`、`PLAYLIST/*.mpls`、`STREAM/*.m2ts`） | PotPlayer 无法通过单个普通 HTTP URL 加载完整 BDMV 导航结构；且需同时并发读取多个小文件与大 `.m2ts` | **双模式**：<br>① **零驱动快速模式（默认）**：Rust 扫描器识别 `BDMV` 文件夹后，仅拉取几 KB 的 `*.mpls` 解析主片/剧集分集播放列表；单 `.m2ts` 直接 HTTP 喂 PotPlayer，多段无缝分支（Seamless Branching）由 `LocalStreamProxy` 虚拟拼接为连续 `.m2ts` 流或生成临时播放列表。<br>② **真原盘完整模式（菜单/完整章节）**：Rust 侧通过**本机虚拟只读文件系统**（内置本地 WebDAV 盘符映射或可选 **WinFsp** 轻量虚拟盘，底层共享 `LocalStreamProxy` 多线程缓存）暴露该原盘目录，直接命令 `PotPlayerMini64.exe "X:\Movie\BDMV\index.bdmv"`！ |
| **蓝光 `.iso` 镜像文件** | PotPlayer 对 HTTP URL 形态的 `.iso` 无法稳定触发原生 UDF/BDMV 解复用 | **双模式**：<br>① **零驱动模式**：Rust 利用 Range 请求仅读取 `.iso` 内几 KB 的 UDF 目录表定位内部 `PLAYLIST/*.mpls` 与 `STREAM/*.m2ts` 字节偏移，通过 `LocalStreamProxy` 将指定 `.m2ts` 区间虚拟映射为标准 HTTP 视频流喂给 PotPlayer（支持选片/选集、无损 HDR/杜比视界/全景声）。<br>② **真原盘完整模式**：经由内置虚拟盘（WinFsp / loopback WebDAV）将 `.iso` 暴露为本地虚拟路径，PotPlayer 原生打开 `.iso` 文件。 |

> **关键设计**：在自研 Rust `LocalStreamProxy` 中，必须把 QuarkBox 的“单活跃流”升级为**多文件并发流池（支持同时服务多个 `.bdmv`/`.mpls`/`.clpi`/`.m2ts` 与字幕请求）**，并加入**上游 403/412 自动回调 `StorageProvider::refresh_url()` 无感续链**。

### 3. 默认调用 PotPlayer 与完整观影闭环
- **启动唤起**：Rust `std::process::Command` 调用 `PotPlayerMini64.exe`：
  - 传入本机代理流地址（或虚拟盘原盘路径）+ `/title="剧名 S01E01 · 单集名"` + `/seek=HH:MM:SS` + `/sub="本地UTF-8字幕路径"`（所有网盘 Cookie/UA/Referer 全部封装在 `LocalStreamProxy` 内部，彻底避免 PotPlayer 命令行长度或特殊字符转义坑）。
  - 保留用户本机 PotPlayer 的 **madVR / LAV Filters / 音频源码直通（TrueHD Atmos / DTS:X）** 全部配置。
- **Win32 进度同步与自动连播**：
  - 使用微软官方 `windows` crate 向 PotPlayer 主窗口发送标准 `WM_USER` 消息（`0x5004` 获取当前播放毫秒、`0x5002` 获取总时长、`0x5006` 获取播放状态），每秒低开销轮询。
  - 退出或进度 ≥ 90% 自动写回 SQLite 观看记录、标记已看，并支持自动续播下一集。
  - 同时预留外挂播放器抽象接口（默认 PotPlayer，设置页可切换 mpv / MPC-HC / 系统默认）。

### 4. 剧集与“单集标签”精致刮削显示
针对你在需求和分享对话中高度强调的 **Ghosten-Player 级分集体验 + 单集标签**：
- **数据来源融合**：
  1. **主源 TMDB**：扫描入库识别剧集后，按季调用 `/tv/{id}/season/{season_number}`（**1 次 HTTP 请求即可拿回整季所有集**的 `still_path` 横向剧照、`name` 单集标题、`overview` 分集简介、`air_date` 播出日期、`runtime` 时长、`vote_average` 单集评分、`crew` 单集导演/编剧、`guest_stars` 单集客串演员）。
  2. **中文与番剧补全**：借鉴 QuarkBox MIT 清洗规则应对中文防和谐目录名；对国产剧/老剧/番剧缺失单集中文简介时，补充豆瓣 / Bangumi / 本地 `.nfo` 优先解析。
- **双层级标签体系（剧集标签 + 单集标签）**：
  - **剧集级标签**：类型（Genres）、制片厂/平台（Studios/Networks）、关键词（Keywords）、完结/连载状态、跨源徽标（如 `夸克 · 115 · 本地`）。
  - **单集级标签（核心亮点）**：
    - **自动刮削元数据标签**：单集评分徽章、首播日期、单集导演/客串嘉宾 Chip（可点击按人物反查）、特别篇类型（`SP` / `OVA` / `OAD` / `高能回` / `季终集`）。
    - **单集技术与来源标签**：解析文件名与可选按需首播探测得到的 `4K` / `REMUX` / `BDMV` / `ISO` / `HDR10` / `DV` / `Atmos` / `TrueHD` / `中字` / 来源通道（`夸克直连` / `OpenList` / `STRM` / `本地`）。
    - **单集状态与用户自定义标签**：观看进度条、已看/收藏标记、未看单集剧照防剧透高斯模糊开关、支持用户手动打单集标签与 `ManualLocked` 锁定不覆盖。

---

## 四、三条技术路线最终对比

| 维度 | 路线 A：Tauri v2（Rust + React/Tailwind）自研发布版（推荐） | 路线 B：Fork `QuarkBox/native`（C# WPF）二开 | 路线 C：修改 `jellyfin/jellyfin` 源码 |
|---|---|---|---|
| **多源统一（直连+OpenList/WebDAV+STRM+本地）** | **极佳**：原生抽象 `StorageProvider` Trait，一套代码通吃 | 中：需大改 `LibraryScanner` 与 JSON 存储层 | 差：强耦合本地文件系统，直连网盘侵入极大 |
| **夸克直连与多线程代理** | **极佳**：直接移植 QuarkBox MIT 协议模型并升级 Rust `axum` 多流代理 + 自动换链 | 已有现成代码，但仍需补 403 换链与多流支持 | 极差：需重写流媒体代理与认证体系 |
| **原盘播放（Remux / BDMV / ISO）** | **极佳**：Rust 支持 `.mpls`/UDF 解析 + 本地 WebDAV/WinFsp 虚拟盘喂 PotPlayer | 中：可加 WinFsp/WebDAV，但 .NET 4.x 生态陈旧 | 差：官方弃用 ISO，云端 BDMV 需外挂盘 |
| **默认调用 PotPlayer + 进度回传** | **极佳**：Rust `windows` crate 原生调用与 `WM_USER` 轮询 | 佳：C# P/Invoke 同样方便 | 差：需常驻外部桥接脚本 + 浏览器插件 |
| **现代窗口化 UI + 单集封面/标签** | **顶级**：React + Tailwind + shadcn/ui + Win11 Mica，Vibe Coding 效率最高 | 差：.NET 4.x 纯 C# 手写 WPF，美化与迭代痛苦 | 中：需单独 fork 并改造 `jellyfin-web` + CSS |
| **开源协议合规（面向发布版）** | **最干净**：默认 MIT（复用 QuarkBox）；若需移植 YunX 10 网盘则声明 AGPL-3.0 | MIT（若引 YunX 则转 AGPL-3.0） | **协议冲突**：GPL-2.0 不可合并 AGPL-3.0 |
| **发布形态与体量** | 单机免后端，安装包 ~10–15 MB + 便携版 zip，随开随关 | 单机便携版（依赖 .NET 4.x） | 重型后台常驻服务 + 浏览器 PWA |

---

## 五、推荐的发布版架构蓝图（Tauri v2 + Rust）

```text
app/
├── src-tauri/                      # Rust 核心引擎（零后端常驻，随开随关）
│   ├── src/
│   │   ├── providers/              # 统一存储抽象 trait StorageProvider
│   │   │   ├── mod.rs              # list_dir / resolve_url / refresh_url / open_range
│   │   │   ├── quark.rs            # 夸克直连（移植 QuarkBox MIT + 防 412 + __puus 自动续期）
│   │   │   ├── pan115.rs           # 115 直连（移植 QuarkBox MIT）
│   │   │   ├── openlist.rs         # OpenList API + WebDAV（纯目录扫描，零入库 ffprobe）
│   │   │   ├── local_strm.rs       # 本地磁盘 / SMB / .strm / 本地 NFO 读取
│   │   │   └── extra_clouds/       # 可选扩展：123 / UC / 139 / 迅雷（视 MIT vs AGPL 选型）
│   │   ├── proxy/                  # 升级版 Rust LocalStreamProxy（axum + tokio + reqwest）
│   │   │   ├── stream_pool.rs      # 多并发活跃流、8×2MB 分片缓存、256KB 首包、EOF 加速、403 自动换链
│   │   │   ├── bluray.rs           # BDMV (.mpls) 与 ISO (UDF) 轻量 Range 解析 + 虚拟拼接
│   │   │   └── virtual_mount.rs    # 内置本地 WebDAV 挂载 / 可选 WinFsp 驱动接口（真原盘直通 PotPlayer）
│   │   ├── scraper/                # 刮削与清洗引擎
│   │   │   ├── parser.rs           # 移植 QuarkBox MIT 中文防和谐文件名解析 + SxxExx + 原盘识别
│   │   │   ├── tmdb.rs             # 剧集 + 整季单集批量刮削（剧照/标题/简介/客串/评分/导演）
│   │   │   ├── douban_bgm.rs       # 豆瓣/猫眼/Bangumi 中文补全
│   │   │   └── nfo.rs              # 兼容 Kodi/Jellyfin 标准 tvshow.nfo & 单集 .nfo 读写
│   │   ├── player/                 # 外部播放器调度层
│   │   │   ├── potplayer.rs        # PotPlayerMini64 命令行唤起 + 自动拉取转码 UTF-8 字幕
│   │   │   └── win32_sync.rs       # windows crate WM_USER 进度轮询 + 断点续播 + 自动标记已看
│   │   └── db/                     # SQLite (sqlx) 本地片库、双层标签表、跨源合并与进度表
└── src/                            # React + TypeScript + Tailwind CSS + shadcn/ui
    ├── pages/                      # 现代窗口化海报墙、剧集详情（含单集卡片与单集标签过滤）、源管理、设置
    └── components/                 # 虚拟滚动海报墙、单集横图卡片（防剧透模糊）、手动匹配/锁定弹窗
```

### 分阶段落地建议（适合 Vibe Coding 稳步推进）
1. **Phase 1（核心闭环 MVP）**：Tauri v2 骨架 + SQLite + `QuarkProvider`（扫码/Cookie 登录 + `23018` 原画直链）+ `LocalStrmProvider` + `OpenListWebDavProvider` + Rust `LocalStreamProxy`（多线程 2 MB 加速 + 403 换链）+ 默认唤起 PotPlayer。
2. **Phase 2（单集精致体验 + 进度同步）**：TMDB 整季单集批量刮削 + QuarkBox 防和谐文件名解析 + 剧集/单集双层标签 UI（单集剧照、简介、评分、客串、编码/来源徽章、防剧透模糊）+ Win32 `WM_USER` PotPlayer 断点续播回传。
3. **Phase 3（原盘增强与多网盘扩展）**：BDMV `.mpls` & `.iso` UDF 解析 + 本地环回 WebDAV / WinFsp 虚拟盘真原盘模式 + 115 直连（跨云同片合并）及可选多网盘扩展 + 安装包（NSIS/MSI）与便携版发布流水线。

---

## 六、立项前需你拍板的 2 个关键选项

1. **发布版的开源协议选择（直接决定是否移植 `YunX-Desktop` 的 10 家网盘适配器）**：
   - **选项 1（MIT 协议）**：零传染性，只复用 `QuarkBox`（夸克 + 115 直连）+ 内置 **OpenList / WebDAV / STRM / 本地**（通过 OpenList 间接覆盖 40+ 网盘，维护成本最低）。
   - **选项 2（AGPL-3.0 协议）**：发布版以 AGPL-3.0 开源，可合规参考移植 `YunX-Desktop` 中的 UC / 123 / 139 / 迅雷 / 光鸭等原生直连驱动。
2. **蓝光原盘（ISO / BDMV）的首期优先级**：
   - **选项 A（零驱动优先）**：首期先实现 Remux（`.mkv`/`.m2ts`）+ Rust 解析 BDMV `.mpls` / ISO UDF 主片直出 PotPlayer（无需用户安装任何系统驱动，开箱即用）。
   - **选项 B（同步支持完整蓝光菜单）**：同时接入内置本地环回 WebDAV 映射 / 可选 WinFsp 虚拟只读盘，让 PotPlayer 以本地路径完整加载原盘菜单与章节。
