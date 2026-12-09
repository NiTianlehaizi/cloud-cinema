# CloudCinema 项目文档

Jellyfin 多网盘直连影院方案的文档总入口。代码主体见 [`../cloud-cinema/`](../cloud-cinema/README.md)，本地部署产物见 [`../deploy/`](../deploy/)，验证工程见 [`../tools/`](../tools/)。

---

## 一、文档地图

| 文档 | 面向 | 内容 |
|---|---|---|
| [user-guide.md](user-guide.md) | 使用者 | 一键启动、首次配置、媒体库导入、播放器切换、皮肤与回退 |
| [architecture-and-api.md](architecture-and-api.md) | 开发者 | `cloud-core` 内核模块拆解、`cloud-bridge` HTTP API 规范 |
| [external-plugin-protocol.md](external-plugin-protocol.md) | 扩展开发者 | 独立进程网盘插件的 4 端点 HTTP JSON 协议（MIT/AGPL 隔离） |
| [repository.md](repository.md) | 维护者 | 仓库地址、纳入范围、`deploy/` 白名单忽略策略、提交规范、推送凭证与链接校验 |
| [design-01-tauri-rust-desktop.md](design-01-tauri-rust-desktop.md) | 架构评审 | 方案一：Tauri v2 独立桌面端设计 |
| [design-02-jellyfin-cloud-bridge.md](design-02-jellyfin-cloud-bridge.md) | 架构评审 | 方案二：Jellyfin 零魔改适配（Sidecar + 插件 + Web Enhancer） |
| [design-03-skin-localization.md](design-03-skin-localization.md) | 架构评审 / 运维 | 方案三：前端皮肤本地化与交互优化（默认 ElegantFin + KefinTweaks + Media Bar 沉浸大海报，可切回 Finimalism 预设） |
| [design-04-potplayer-native-shell.md](design-04-potplayer-native-shell.md) | 架构评审 | 方案四（**实验终止**）：浏览器内“原生播放页 + 外部播放器”的失败尝试与根因分析 |
| [design-05-player-kernel-adapter.md](design-05-player-kernel-adapter.md) | 架构评审 | 方案五（**P0 已验证**）：播放内核接入层——用户自带播放器 + 原生体验 |
| [assets/p0/](assets/p0/) | 证据 | 方案五 P0 的实测截图与原始日志 |
| [../feasibility-analysis.md](../feasibility-analysis.md) | 决策依据 | 技术选型与可行性论证的原始分析 |

---

## 二、推荐阅读路径

- **只想用起来**：`user-guide.md` → 跑 `deploy\start-all.ps1` → 打开 `http://127.0.0.1:8096/`。
- **想改前端外观**：`design-03-skin-localization.md` → 执行 `deploy\theme\install-skin.ps1`。
- **想接自己的播放器内核**：`design-05` → 看 P0 实证（`assets/p0/`）→ 验证代码在 `tools/p0-embed/`。
- **想二次开发内核**：`architecture-and-api.md` → `design-02` 第三章 → 源码 `cloud-cinema/crates/`。
- **想接入新网盘**：`external-plugin-protocol.md` → 实现独立进程 → 在 CloudBridge 控制台选择外部插件。
- **想评估技术路线**：`feasibility-analysis.md` → `design-01` 与 `design-02` 的方案对比章节。
- **想维护仓库 / 提交代码**：`repository.md` → 改忽略规则前先 `git add -n` 干跑 → 改文档后跑链接校验。
- **想避坑**：先读 `design-04`（浏览器方案的三个坑）与 `design-05` 第一章（全屏守护尺寸的陷阱）。

---

## 三、方案之间的演进关系

```
【播放内核线】
design-01  Tauri 独立桌面端（原始构想）
   └─ 3.4 播放器调度：调用外部播放器
        └─ design-04  尝试在浏览器里“嵌入”外部播放器 → 失败（浏览器沙箱无解）
              └─ 回到独立版
                   └─ design-05  播放内核接入层：P0 实证 SetParent + WebView2 透明叠加可行

【Jellyfin 落地线（已在用）】
design-02  CloudBridge 零魔改适配（Sidecar + 插件 + Web Enhancer）
   └─ design-03  前端皮肤层：Finimalism → 现行 ElegantFin + KefinTweaks
```

两条线互不阻塞：**落地线**负责「现在就能用」，**播放内核线**负责「独立版的下一步」。

- **design-04 的价值**在于它用三次实测把「浏览器方案不可能」这件事彻底钉死，避免以后再走回头路。
- **design-05** 是 current 主线：在独立版里用「网页 UI 浮层 + 原生视频底层」实现一体体验。

---

## 四、文档约定

- 结论先行：每份文档开头给出"能否做 / 怎么做 / 代价是什么"，再展开细节。
- 关键论断附**可复现的核验证据**（源码文件:行号、命令输出、实测数字），而非转述上游 README。
- 涉及上游项目时标注其许可，避免与本仓库的 MIT 协议混淆。
- 时间敏感的事实（版本号、类名、接口行为）注明实测环境，便于日后判断是否过期。
- **失败的实验同样入库**：`design-04` 保留完整失败过程与根因，这类记录比成功经验更值钱。
- 有实物的结论必须留证：截图与日志放 `assets/`，验证代码放 `tools/`，便于复跑。