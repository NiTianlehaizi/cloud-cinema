# CloudCinema 项目文档

Jellyfin 多网盘直连影院方案的文档总入口。代码主体见 [`../cloud-cinema/`](../cloud-cinema/README.md)，本地部署产物见 [`../deploy/`](../deploy/)。

---

## 一、文档地图

| 文档 | 面向 | 内容 |
|---|---|---|
| [user-guide.md](user-guide.md) | 使用者 | 一键启动、首次配置、媒体库导入、播放器切换、皮肤与回退 |
| [architecture-and-api.md](architecture-and-api.md) | 开发者 | `cloud-core` 内核模块拆解、`cloud-bridge` HTTP API 规范 |
| [external-plugin-protocol.md](external-plugin-protocol.md) | 扩展开发者 | 独立进程网盘插件的 4 端点 HTTP JSON 协议（MIT/AGPL 隔离） |
| [design-01-tauri-rust-desktop.md](design-01-tauri-rust-desktop.md) | 架构评审 | 方案一：Tauri v2 独立桌面端设计 |
| [design-02-jellyfin-cloud-bridge.md](design-02-jellyfin-cloud-bridge.md) | 架构评审 | 方案二：Jellyfin 零魔改适配（Sidecar + 插件 + Web Enhancer） |
| [design-03-skin-localization.md](design-03-skin-localization.md) | 架构评审 / 运维 | 方案三：前端皮肤本地化（Finimalism 主题 + Media Bar 幻条 + 回退设计） |
| [../feasibility-analysis.md](../feasibility-analysis.md) | 决策依据 | 技术选型与可行性论证的原始分析 |

---

## 二、推荐阅读路径

- **只想用起来**：`user-guide.md` → 跑 `deploy\start-all.ps1` → 打开 `http://127.0.0.1:8096/`。
- **想改前端外观**：`design-03-skin-localization.md` → 执行 `deploy\theme\install-skin.ps1`。
- **想二次开发内核**：`architecture-and-api.md` → `design-02` 第三章 → 源码 `cloud-cinema/crates/`。
- **想接入新网盘**：`external-plugin-protocol.md` → 实现独立进程 → 在 CloudBridge 控制台选择外部插件。
- **想评估技术路线**：`feasibility-analysis.md` → `design-01` 与 `design-02` 的方案对比章节。

---

## 三、文档约定

- 结论先行：每份文档开头给出"能否做 / 怎么做 / 代价是什么"，再展开细节。
- 关键论断附**可复现的核验证据**（源码文件:行号、命令输出、实测数字），而非转述上游 README。
- 涉及上游项目时标注其许可，避免与本仓库的 MIT 协议混淆。
- 时间敏感的事实（版本号、类名、接口行为）注明实测环境，便于日后判断是否过期。