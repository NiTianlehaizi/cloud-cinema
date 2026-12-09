# CloudCinema

> **多网盘直连（夸克 + 115 融合优化 / 进程隔离扩展 UC·123·139·迅雷）+ OpenList / WebDAV + 本地 / STRM 一体化开源影院核心、Jellyfin 零魔改适配方案与原生内嵌播放器架构**

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](cloud-cinema/LICENSE)
[![Rust](https://img.shields.io/badge/Rust-1.85%2B-orange.svg)](https://www.rust-lang.org/)
[![Jellyfin](https://img.shields.io/badge/Jellyfin-12.4%20Compatible-00A4DC.svg)](cloud-cinema/jellyfin-plugin/)

---

## 一、双线演进路线

本项目围绕共享 Rust 核心 [`cloud-cinema/crates/cloud-core`](cloud-cinema/README.md) 沿两条并行且互不阻塞的路线推进：

```text
【Jellyfin 零魔改落地线 · 现行可用】
cloud-core ──▶ 方案二（CloudBridge Sidecar + Jellyfin 轻量插件 + Web Enhancer）
                    └── 方案三（deploy/theme：ElegantFin + KefinTweaks + Media Bar 全本地化）

【独立桌面端播放内核线 · P0 已实证】
cloud-core ──▶ 方案一（Tauri v2 独立桌面端）
                    └── 方案四（浏览器内接管尝试 → 已终止并归档根因）
                    └── 方案五（Win32 SetParent + WebView2 透明浮层 → P0 实测通过）
```

| 路线 | 当前状态 | 说明 |
|---|---|---|
| **方案二：`CloudBridge` + Jellyfin 插件** | **已在用** | 不改写原版 Jellyfin 服务端与数据库，直接赋予多网盘直连、防和谐清洗、单集 `<tag>` 标签徽章、防剧透模糊及五大播放器进度同步 |
| **方案三：`deploy/theme` 皮肤本地化** | **已在用** | 仅向 `jellyfin-web/index.html` 单点注入标记块，零外网 CDN 请求，提供 Netflix 式全幅首页与桌面端左右分栏剧集详情页，可一键回退 |
| **方案五：播放内核接入层** | **P0 已实证** | 实测验证 PotPlayer `ESC` 退全屏 → `SetParent` 为 `WS_CHILD` → WebView2 透明浮层覆盖可行，可复跑验证工程见 [`tools/p0-embed/`](tools/README.md) |
| **方案一：Tauri v2 独立桌面端** | **P1 待开工** | 结合 `cloud-core`（含内置 TMDB 批量刮削）与方案五内核适配层打造免常驻服务桌面端 |

---

## 二、核心能力

- **夸克 + 115 融合直连内核**：纯 HTTP 扫码登录（无需内嵌 Chromium）；夸克支持 PC Client UA 绕过 `23018` 大文件限制、提前 90 分钟主动刷新 `__puus` 防 412 断流；115 支持启动动态拉取客户端版本号防 `50029`、`M115Crypto` 三级原画兜底、`login_cookie` 与 900s 临时 `cdn_cookie` 严格分离及 300ms 令牌桶限速。
- **多源统一接入 + 协议隔离扩展**：统一 `StorageProvider` Trait（入库仅做纯目录遍历，零 `ffprobe`），除夸克/115/OpenList HTTP API/WebDAV/本地/STRM 外，可通过 [`provider-plugin-sdk`](docs/external-plugin-protocol.md) 对接独立 AGPL-3.0 外部插件进程扩展 UC / 123 / 139 / 迅雷等网盘。
- **多线程 `LocalStreamProxy`（`axum` + `tokio`）**：支持多路并发流、8 线程 × 2MB 有界 Range 预取、256KB 首包快启与尾部 2MB Cues/moov 快通，上游 `403 / 410 / 412` 单飞锁自动换链续播。
- **防和谐文件名清洗与单集标签**：移植中文防和谐文件名清洗（`黑丨镜`、`4K修复版` 等，不改动网盘原文件）；方案二将 TMDB/Bangumi 刮削交给 Jellyfin 原生插件，只写 `.strm` 与技术规格/网盘来源 `<tag>` NFO；`cloud-core/src/scraper/tmdb.rs` 保留完整 TMDB 批量刮削供方案一使用。
- **五大播放器框架与进度同步**：支持 **PotPlayer**（默认，桌面模式 Win32 `WM_USER` 毫秒级进度同步 + `/seek` 自动续播）、**mpv**、**VLC**、**KMPlayer** 与内置 `libmpv`，支持点击剧/季自动解析 NextUp 与双向同步 Jellyfin 观看进度。
- **蓝光原盘支持**：纯 Rust `.mpls` 播放列表/章节解析与多段 `.m2ts` 虚拟字节范围映射。

---

## 三、仓库目录结构

```text
.
├── cloud-cinema/                 # Rust Workspace + Jellyfin 插件 + Tauri 外壳
│   ├── crates/
│   │   ├── provider-plugin-sdk/  # 外置网盘插件 4 端点 HTTP JSON 协议（MIT）
│   │   ├── cloud-core/           # 共享引擎（providers / proxy / bluray / scraper / player / db）
│   │   └── cloud-bridge/         # 方案二 Sidecar（19800 控制台 / STRM 同步 / 播放器联动）
│   ├── apps/desktop/             # 方案一 Tauri v2 桌面端外壳
│   └── jellyfin-plugin/          # 方案二 轻量 MIT Jellyfin C# 插件
├── deploy/                       # 一键启停与 Jellyfin 本地皮肤脚本（运行数据与 runtime 已在 .gitignore 排除）
│   └── theme/                    # ElegantFin + KefinTweaks + Media Bar 本地化安装/还原脚本
├── docs/                         # 完整设计文档、手册、API 规范与 P0 实证截图/日志
├── tools/p0-embed/               # 方案五 P0 可复跑 WinForms + SetParent + WebView2 验证工程
└── feasibility-analysis.md       # 前期可行性与参考项目源码级对比分析
```

---

## 四、快速开始与构建验证

### 1. 编译与测试 Rust 核心（`cloud-cinema/`）
```powershell
cd cloud-cinema
# Windows MinGW (x86_64-pc-windows-gnu) 下若仓库路径含中文，需指定纯英文 target 目录：
$env:CARGO_TARGET_DIR = "$env:LOCALAPPDATA\cloud-cinema-target"

cargo test --workspace
cargo build -p cloud-bridge --release
```

### 2. 编译 Jellyfin 插件（`cloud-cinema/jellyfin-plugin/`）
```powershell
cd cloud-cinema\jellyfin-plugin
dotnet build -c Release
```

### 3. 本地部署运行（`deploy/`）
1. 将原版 Jellyfin 12.4 运行时放入 `runtime/jellyfin/jellyfin/`，并将编译好的 `cloud-bridge.exe` 放入 `runtime/cloud-bridge/`、`Jellyfin.Plugin.CloudBridge.dll` 放入 Jellyfin 插件目录（详见 [docs/user-guide.md](docs/user-guide.md)）。
2. 运行 `deploy\start-all.ps1`（或双击 `.bat` 入口）拉起 Jellyfin（`8096`）与 CloudBridge（`19800`）。
3. 可选：进入 `deploy\theme\` 执行 `.\install-skin.ps1` 安装全本地化 ElegantFin + KefinTweaks + Media Bar 皮肤。

### 4. 复跑方案五 P0 嵌入验证（`tools/p0-embed/`）
```powershell
cd tools\p0-embed
dotnet build -c Release
.\bin\Release\net8.0-windows\P0Embed.exe
```
详细操作与判读方法见 [tools/README.md](tools/README.md)。

---

## 五、文档导航

总入口见 [docs/README.md](docs/README.md)：

| 文档 | 内容 |
|---|---|
| [docs/user-guide.md](docs/user-guide.md) | 部署、首次配置、多源挂载、媒体库导入与播放器使用指南 |
| [docs/architecture-and-api.md](docs/architecture-and-api.md) | `cloud-core` 模块架构与 `cloud-bridge` HTTP API 参考 |
| [docs/external-plugin-protocol.md](docs/external-plugin-protocol.md) | `provider-plugin-sdk` v1.0 外置进程插件协议规范 |
| [docs/design-01-tauri-rust-desktop.md](docs/design-01-tauri-rust-desktop.md) | 方案一：Tauri v2 独立桌面端设计 |
| [docs/design-02-jellyfin-cloud-bridge.md](docs/design-02-jellyfin-cloud-bridge.md) | 方案二：Jellyfin 零魔改适配架构 |
| [docs/design-03-skin-localization.md](docs/design-03-skin-localization.md) | 方案三：Jellyfin 前端皮肤本地化与交互优化 |
| [docs/design-04-potplayer-native-shell.md](docs/design-04-potplayer-native-shell.md) | 方案四：浏览器内接管实验（已终止，保留根因归档） |
| [docs/design-05-player-kernel-adapter.md](docs/design-05-player-kernel-adapter.md) | 方案五：播放内核接入层（P0 已实证） |
| [docs/repository.md](docs/repository.md) | 仓库治理、忽略策略、提交规范与链接校验基线 |
| [feasibility-analysis.md](feasibility-analysis.md) | 前期可行性分析与参考项目源码级比对 |

---

## 六、开源协议与致谢

- 本仓库源码采用 **MIT License**（详见 [cloud-cinema/LICENSE](cloud-cinema/LICENSE)）。
- 致谢与协议参考：
  - [hongyanmo/QuarkBox](https://github.com/hongyanmo/QuarkBox)（MIT）：夸克/115 纯 HTTP 扫码与防和谐文件名清洗思路参考；
  - [CYQawa/YunX](https://github.com/CYQawa/YunX) & [tidain/YunX-Desktop](https://github.com/tidain/YunX-Desktop)（AGPL-3.0）：夸克 `__puus` 刷新、防 412 实践与 115 动态版本思路参考（额外网盘驱动通过独立进程隔离接入，不混入本 MIT 主仓）；
  - [GhostenEditor/Ghosten-Player](https://github.com/GhostenEditor/Ghosten-Player)（AGPL-3.0）：剧集/单集分层标签交互参考；
  - [jellyfin/jellyfin](https://github.com/jellyfin/jellyfin)（GPL-2.0）：官方服务端与插件/NFO 生态；
  - [lscambo13/ElegantFin](https://github.com/lscambo13/ElegantFin)、[ranaldsgift/KefinTweaks](https://github.com/ranaldsgift/KefinTweaks)、[MakD/Jellyfin-Media-Bar](https://github.com/MakD/Jellyfin-Media-Bar)、[tedhinklater/finimalism](https://github.com/tedhinklater/finimalism)：前端皮肤与界面增强上游项目。
