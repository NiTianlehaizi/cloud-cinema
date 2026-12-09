# CloudCinema

> **多网盘直连（夸克 + 115 融合优化 / 独立进程扩展支持 UC·123·139·迅雷·光鸭）+ OpenList / WebDAV + 本地 / STRM 一体化开源影院核心与双形态发布版**

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-1.85%2B-orange.svg)](https://www.rust-lang.org/)
[![Jellyfin](https://img.shields.io/badge/Jellyfin-12.4%20Compatible-00A4DC.svg)](jellyfin-plugin/)

---

## 一、项目亮点

- **夸克 + 115 融合优化直连内核**：
  - **夸克网盘**：纯 HTTP 扫码登录（无需内嵌 200MB Chromium）、PC Client UA 绕过 `23018` 大文件限制拿原画直链、提前 90 分钟主动刷新 `__puus`（防 412 断流）、`pageSize=50` + `fid` 去重防截断、严格不改写 CDN Host。
  - **115 网盘**：纯 HTTP 扫码登录、启动动态拉取 `appversion.115.com` 最新客户端版本号（防 `50029`）、`M115Crypto`（1024-bit RSA + XOR）原画直链 + Android/HLS 三级兜底、持久化登录 Cookie 与 900s 临时 CDN Cookie 严格分离、300ms 令牌桶限速保护。
- **多源统一接入（直连 + OpenList/WebDAV + 本地/STRM + 外部插件）**：
  - 统一 `StorageProvider` Trait，入库期仅执行纯目录遍历（**零 `ffprobe`、零视频流探测**），不触发网盘风控。
  - 通过进程隔离的 `provider-plugin-sdk`（4 端点本地 HTTP JSON 协议），MIT 主程序可按需对接独立的 AGPL-3.0 多网盘扩展进程（如移植自 `YunX-Desktop` 的 UC / 123 / 139 / 迅雷 / 光鸭驱动），**零协议冲突**。
- **升级版多线程 `LocalStreamProxy`（`axum` + `tokio`）**：
  - 支持多路并发活跃流（不互相打断），有界 2MB Range 分片预取（默认 8 并发 + 16MB 预读），256KB 首包快启 + 文件尾 2MB Cues/moov 加速，遇到上游 `403 / 410 / 412` 单飞锁自动换链重试。
- **防和谐清洗 + 双层单集标签体系**：
  - 移植中文网盘防和谐清洗规则（自动处理 `黑丨镜`、`大BB朝1566`、`4K修复版`、`全弹幕版` 等命名并支持父目录回退，绝不改动网盘原文件名）。
  - **方案二（`CloudBridge`）**生成纯净 `.strm` 与仅含技术规格/网盘来源 `<tag>` 的 `.nfo`（不写占位 `<title>`，将 TMDB / Bangumi 等剧集单集刮削直接交给 Jellyfin 原生插件）；**方案一独立桌面端（`crates/cloud-core/src/scraper/tmdb.rs`）**保留完整 TMDB 批量刮削与本地封面/剧照缓存能力。
- **自定义多分类媒体库与可视化目录树绑定（`CloudBridge`）**：
  - 自由创建电影 / 电视节目 / 动漫 / 音乐 / MV演唱会 / 电子书与有声书 / 家庭视频 / 混合影音 8 类媒体库，可视化浏览网盘与 OpenList（支持账号密码自动换 JWT Token）目录树并一键绑定、一键导入 Jellyfin 12.4，自动同步 `.ass`/`.srt`/`.lrc` 伴随文件。
- **设置内自由切换五大播放器框架（不论是否为蓝光原盘）**：
  - 支持 **PotPlayer**（默认，桌面模式 Win32 `WM_USER` 毫秒级进度同步 + `/seek=HH:MM:SS` 自动续播；后台服务模式自动 `potplayer://` 协议唤醒 + 流代理遥测进度兜底）、**mpv**（Named Pipe IPC）、**VLC**（环回 HTTP 轮询）、**KMPlayer**、以及**按需安装内置 `libmpv`** 与自定义模板。
  - 点击剧集/季封面自动解析为下一集（NextUp）单集直链播放；音乐/有声书自动放行 Jellyfin 原生网页播放条；双向同步观看历史与分秒进度至 Jellyfin 12.4（`POST /UserItems/{id}/UserData` + `/Sessions/Playing/*`，达 90% 自动标记已看）。
- **蓝光原盘兼容**：内置纯 Rust `.mpls` 二进制播放列表/章节解析与多段 `.m2ts` 无缝分支虚拟字节映射，兼顾零驱动主片直出与 WinFsp 虚拟盘完整菜单模式。

---

## 二、双形态架构（共享核心 `crates/cloud-core`）

| 形态 | 目录 | 说明 |
|---|---|---|
| **方案一：独立桌面端（Tauri v2）** | `apps/desktop/` | Rust 核心 + React/Tailwind 现代窗口化桌面端，随开随关免常驻服务（设计见 `docs/design-01-tauri-rust-desktop.md`） |
| **方案二：Jellyfin 零魔改适配（主推落地）** | `crates/cloud-bridge/` + `jellyfin-plugin/` | 独立的 Rust Sidecar（监听 `19800`）+ 轻量 MIT 插件 + 前端增强脚本，原版 Jellyfin 零改动获得多网盘直连、单集标签徽章、防剧透模糊与五大播放器（设计见 `docs/design-02-jellyfin-cloud-bridge.md`） |

> 此外还有一层**可选的纯前端皮肤层**（`deploy/theme/`）：默认 ElegantFin 主题 + KefinTweaks 交互增强 + Media Bar 沉浸大海报（支持 `-Preset finimalism` 切回旧预设），资源全部本地化，仅改动 `jellyfin-web/index.html` 一处并可一键回退，不改动任何服务端与数据库（设计见 `docs/design-03-skin-localization.md`）。

---

## 三、仓库目录结构

```text
cloud-cinema/
├── Cargo.toml                      # Rust Workspace（MIT）
├── crates/
│   ├── provider-plugin-sdk/        # 外部多网盘插件 4 端点 HTTP JSON 协议类型（MIT）
│   ├── cloud-core/                 # 共享核心引擎（providers / proxy / bluray / scraper / player / db）
│   └── cloud-bridge/               # 方案二 Jellyfin Sidecar（Web 控制台 / STRM+TMDB 同步 / 播放器桥接）
├── apps/
│   └── desktop/                    # 方案一 Tauri v2 桌面端外壳
└── jellyfin-plugin/                # 方案二 轻量 MIT Jellyfin C# 插件
```

---

## 四、快速构建与测试

### 1. 运行全套 Rust 内核测试
```powershell
# Windows MinGW (x86_64-pc-windows-gnu) 下若仓库位于含非 ASCII 路径，需指定纯英文 target 目录：
$env:CARGO_TARGET_DIR = "$env:LOCALAPPDATA\cloud-cinema-target"

cargo test --workspace
```

### 2. 编译 `cloud-bridge` 与 Jellyfin 插件
```powershell
cargo build -p cloud-bridge --release

cd jellyfin-plugin
dotnet build -c Release
```

---

## 五、文档导航

完整项目总览见 [../README.md](../README.md)，文档总入口见 [../docs/README.md](../docs/README.md)：

- **用户部署与使用手册**：[../docs/user-guide.md](../docs/user-guide.md)
- **系统架构与 API 参考**：[../docs/architecture-and-api.md](../docs/architecture-and-api.md)
- **外部多网盘插件协议规范**：[../docs/external-plugin-protocol.md](../docs/external-plugin-protocol.md)
- **仓库治理与版本控制约定**：[../docs/repository.md](../docs/repository.md)
- **方案一详细设计（独立桌面端）**：[../docs/design-01-tauri-rust-desktop.md](../docs/design-01-tauri-rust-desktop.md)
- **方案二详细设计（Jellyfin 零魔改适配）**：[../docs/design-02-jellyfin-cloud-bridge.md](../docs/design-02-jellyfin-cloud-bridge.md)
- **方案三详细设计（前端皮肤本地化）**：[../docs/design-03-skin-localization.md](../docs/design-03-skin-localization.md)
- **方案四设计（浏览器内接管，实验终止）**：[../docs/design-04-potplayer-native-shell.md](../docs/design-04-potplayer-native-shell.md)
- **方案五设计（播放内核接入层，P0 已验证）**：[../docs/design-05-player-kernel-adapter.md](../docs/design-05-player-kernel-adapter.md)
- **前期可行性分析**：[../feasibility-analysis.md](../feasibility-analysis.md)

---

## 六、开源协议与致谢

- 本仓库（`cloud-cinema`）采用 **MIT License**（详见 [LICENSE](LICENSE)）。
- 致谢与协议参考：
  - `hongyanmo/QuarkBox`（MIT）：夸克/115 纯 HTTP 扫码与防和谐文件名清洗思路参考；
  - `CYQawa/YunX` & `tidain/YunX-Desktop`（AGPL-3.0）：夸克 `__puus` 刷新、防 412 实践与 115 动态版本思路参考（额外网盘驱动建议通过独立 AGPL-3.0 插件进程对接，不混入本 MIT 主仓）；
  - `GhostenEditor/Ghosten-Player`（AGPL-3.0）：剧集/单集分层视觉交互参考；
  - `jellyfin/jellyfin`（GPL-2.0）：官方服务端及插件/NFO 生态。
