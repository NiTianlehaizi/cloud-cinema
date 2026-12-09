# 方案四设计文档（计划稿·修订一）：Jellyfin 原生播放页 + PotPlayer 解码的混合播放模式

> 文档状态：**已按用户要求回退（实验终止）**。本文件保留为一次完整失败尝试的记录——脚本注入已从 `index.html` 剥离、`native-shell.js` 已删除，Jellyfin 回到“点播放由 CloudBridge 直接拉起播放器”的原有行为。皮肤与首页幻条未受影响。
> 回退原因：技术上三段链路（捕获 itemId → 解析播放地址 → 拉起 PotPlayer）最终都验证通过，PotPlayer 也确实播放了 38 秒；但**成品形态是“网页黑屏 + 一个外部 PotPlayer 窗口”**，观感等同于直接打开外部播放器，原生播放页的价值被黑屏抵消，未达到“链接为内核”的预期。根本限制在于 PotPlayer 的画面无法嵌入浏览器。
> 需求来源：用户要求"把 Jellyfin 原生视频播放内核链接为本机 PotPlayer"，同时保留原生播放页的换集、选集、时长历史、打开/关闭动画，字幕音轨交给 PotPlayer，并以此取代现有插件的播放器选择器。
> 核验基准：本地 `cloud-cinema/crates/cloud-bridge`（Rust 源码）+ `jellyfin-web` 12.4.0 前端资产（已逐文件静态核验）。

---

## 一、需求还原：要的到底是什么

| # | 需求原文 | 技术含义 | 当前状态 |
|---|---|---|---|
| 1 | 原生播放内核"链接"为本机 PotPlayer | 实际解码交给 PotPlayer | ✅ 已具备（可启动并回传进度） |
| 2 | **保留原生的换集 / 选集** | 必须真的进入 `#/video` 播放页 | ❌ **当前被拦截，进不去** |
| 3 | 时长历史记录 | Jellyfin 记录观看位置，下次续播 | ✅ 已具备（`/Sessions/Playing/*` + `UserData`） |
| 4 | 字幕 / 音轨右键菜单是 PotPlayer | 不在网页里选字幕音轨 | ✅ 天然成立 |
| 5 | 打开视频仍是原生播放页打开 | 点击后走 Jellyfin 原生播放页 | ❌ 当前直接弹外部窗口 |
| 6 | 打开 / 关闭动画保留 | 原生路由转场 + `htmlvideoplayer-zoomin` | ❌ 被 `stopImmediatePropagation` 打断 |
| 7 | 取代原有插件的播放器选择 | 移除右下角 dock 的播放器下拉 | ❌ 当前以下拉为中心 |

**核心判断**：用户要的每一条都是"别拦我，让我进播放页"，而不是"给我一个仿冒的播放页"。所以正确做法是**进入原生播放页、只把解码器换掉**。

---

## 二、现状核验

### 2.1 拦截器当前行为

`crates/cloud-bridge/src/enhancer.rs:386` `setupPlayInterceptor()`：

```js
if (state.player === "web_native") return;          // 唯一逃生口（第 390 行）
const btn = ev.target.closest('[data-action="play"], [data-action="resume"], .btnPlay, .btnResume');
...
ev.preventDefault();
ev.stopPropagation();
ev.stopImmediatePropagation();   // ← 第 421–423 行：彻底掐断原生播放页跳转
await launchExternalPlayerForItem(itemId);
```

### 2.2 已有可复用的能力

| 能力 | 位置 | 说明 |
|---|---|---|
| 启动播放器 + 跟踪 | `player_sync.rs:168` | 接受 `JellyfinPlayRequest`，含 `start_position_ticks` 续播 |
| PotPlayer 毫秒级进度 | `player_sync.rs:817` | `WM_USER` 0x5004/0x5002/0x5006 |
| 单实例复用 | `player_sync.rs:404,499` | 优先匹配自家 PID，回退 `/current` |
| 进度回传 Jellyfin | `player_sync.rs:751,782` | `/Sessions/Playing/*` 与 `POST /UserItems/{id}/UserData` |
| HTTP 接口 | `main.rs:832` | `.route("/api/jellyfin/play", post(...))` |
| 正在播放列表 | `main.rs:778` | 可轮询取得实时进度 |
| 前端鉴权获取 | `enhancer.rs:132` `getJellyfinAuth()` | `window.ApiClient` 或 localStorage `jellyfin_credentials` |

### 2.3 播放页 DOM：已精确确认（本轮新增）

从 `main.jellyfin.bundle.js` 读到路由定义：

```js
{path:"video", pageProps:{controller:"playback/video/index",
                          view:"playback/video/index.html",
                          type:"video-osd", isFullscreen:!0, ...}}
```

从 `htmlVideoPlayer-plugin.02b37b7cfd0e06696bd1.chunk.js` 读到**播放元素的实际创建代码**：

```js
var n = document.createElement("div");
n.classList.add("videoPlayerContainer");
e.fullscreen && n.classList.add("videoPlayerContainer-onTop");
var i = "htmlvideoplayer";
r = '<video class="' + i + '" preload="metadata" autoplay="autoplay"
     webkit-playsinline playsinline>'
```

由此得到四条**确定**结论：

| 事实 | 值 | 用途 |
|---|---|---|
| 播放元素选择器 | `video.htmlvideoplayer`（CSS 定义为 `height/width:100%`） | 抑制目标 |
| 容器选择器 | `.videoPlayerContainer`（`position:fixed` 全屏黑底） | 侦测挂载点 |
| 打开动画 | `animation: htmlvideoplayer-zoomin 240ms ease-in normal` | **用户要的"打开动画"，就在容器上** |
| 播放器实例 id | `htmlvideoplayer`，`type: MediaPlayer`，`priority: 1` | 说明它是 Jellyfin 的常规 player 插件 |

**推论**：只要不阻止路由跳转，播放页、转场动画、选集、下一集、OSD 全部由 Jellyfin 原生提供，**我们一行都不用重写**。

> 补充：旧版固定 ID（`#videoPlayer`、`#videoOsd`）在 12.4 中已不存在（实测计数为 0），不能沿用。

### 2.4 硬约束：本机没有 Rust 工具链（本轮新增）

```
cargo  : 未安装
rustc  : 未安装
dotnet : 8.0.422（仅可编译 Jellyfin 插件，与本次无关）
cloud-bridge.exe : 19.8 MB 预编译二进制（2026-12-08 18:39）
```

`enhancer.rs` 里的 JS 是**编译进 `cloud-bridge.exe`** 的 `const` 字符串。没有 Rust 工具链就无法重新编译，所以**"改 enhancer.rs"这条路走不通**（除非安装 Rust，约 1–2 GB，且需重跑构建）。

### 2.5 放行开关：一个无需改代码的入口（本轮新增·关键）

`enhancer.rs:109-110`：

```js
const state = {
  player: localStorage.getItem("cb_selected_player") || "pot_player",
  ...
};
```

配合第 390 行的 `if (state.player === "web_native") return;`，得到一个重要事实：

> **只要把 `localStorage["cb_selected_player"]` 设为 `"web_native"`，现有拦截器就会完全放行，原生播放页立刻正常工作。**

这意味着第一阶段（"能进播放页"）**不需要任何编译**，一行 localStorage 即可验证可行性。

---

## 三、方案对比（已按硬约束修订）

| | A. 改 `enhancer.rs` 重新编译 | **B. 纯前端注入层（推荐）** | C. 自定义 Jellyfin player 插件 |
|---|---|---|---|
| 需要 Rust 工具链 | **需要（本机没有）** | 不需要 | 不需要 |
| 需要改 `cloud-bridge.exe` | 是 | **否** | 否 |
| 需要改 Jellyfin `config.json` | 否 | 否 | 是 |
| 换集/选集/动画 | 原生可用 | **原生可用** | 原生可用 |
| 可回退性 | 需重新编译旧版 | **删一个 JS + 清一个键** | 需改配置 |
| 失效风险 | 低 | 中（依赖 DOM 稳定，但选择器已实证） | 高 |
| 结论 | ❌ 不可执行 | ✅ **采纳** | ❌ 维护成本过高 |

**方案 B 的落点**：复用第二轮已建立的 `jellyfin-web\custom-theme\` 注入机制（与皮肤方案同一个注入点），新增一个 `native-shell.js`，全部逻辑在浏览器端完成。

---

## 四、方案 B 详细设计

### 4.1 总流程

```
点击播放
  └─ 注入脚本已把 cb_selected_player 置为 web_native
       └─ 现有拦截器第 390 行直接 return（不拦截）
            └─ Jellyfin 原生导航到 #/video?id=X（转场动画、OSD、选集全部原生）
                 └─ native-shell.js 侦测到播放页 & itemId=X
                      ├─ 调 http://127.0.0.1:19800/api/jellyfin/play 拉起 PotPlayer（带续播点）
                      ├─ 抑制 video.htmlvideoplayer（防止网页二次播放）
                      └─ 覆盖层：「PotPlayer 正在播放 · 12:34 / 45:00」
                           └─ 轮询 /api/playbacks 刷新进度
```

### 4.2 五个模块

**M1 — 放行（零代码改动）**
- 脚本启动时写 `localStorage["cb_selected_player"] = "web_native"`。
- 需要一个协商键避免与用户手动选择冲突：`cb_native_shell`（`"1"`/`"0"`），`"0"` 时恢复原行为。

**M2 — 播放页侦测与 itemId 提取**
- `location.hash` 匹配 `#/video?id=([a-f0-9]{32})`。
- `hashchange` + 800ms 轮询双保险（换集不一定触发 `hashchange`）。
- 记录 `lastHandledId` 去重。

**M3 — 抑制网页 video（分级，实测后定级）**
- **P0（首选）**：`video.muted = true; video.pause();`，并在覆盖层出现后把容器背景盖住。
  - 风险最低；代价是 Jellyfin 可能仍按原码率拉流。
- **P1**：在播放页内覆盖 `HTMLMediaElement.prototype.play` 为 no-op。
- **P2**：拦截 `PlaybackInfo` 返回占位源（侵入大，最后手段）。
- 由于 `video.htmlvideoplayer` 带 `autoplay`，Jellyfin 会反复尝试播放，**需要周期性重复抑制**。

**M4 — 拉起 PotPlayer**
- 复用 `enhancer.rs:294` `launchExternalPlayerForItem` 的请求构造：取 item 详情 → 解析 `MediaSources[].Path` → `POST /api/jellyfin/play`。
- 鉴权复用 `getJellyfinAuth()` 的两级策略（`window.ApiClient` → `localStorage.jellyfin_credentials`）。
- 续播点取 `item.UserData.PlaybackPositionTicks`。

**M5 — 覆盖层与进度**
- 内容：标题、`已交给 PotPlayer`、实时进度、`停止/重开` 按钮。
- 进度：轮询 `GET /api/playbacks`（`main.rs:778` 已存在）。
- 覆盖层需可淡出，不能挡住原生"下一集"按钮。

### 4.3 保留能力对照

| 需求 | 保留方式 |
|---|---|
| 换集 / 下一集 | 原生按钮 → hash 变化 → M2 侦测 → 拉新集 |
| 选集（剧集列表） | 原生播放页组件 |
| 时长历史 | PotPlayer → CloudBridge → Jellyfin `UserData`（现有能力） |
| 打开/关闭动画 | 真实路由跳转 + `htmlvideoplayer-zoomin`（无需干预） |
| 字幕/音轨右键 | PotPlayer 原生菜单 |
| 取代 dock 选择器 | 新增/复用一个开关，隐藏 `#cb-player-select` |

### 4.4 Dock 处置（已按新决策实现）

- **隐藏** CloudBridge 原有的 `#cb-player-select`（`enhancer.rs:437-444` 的六项），避免两套选择器并存。
- **新建** `#cb-shell-player`（`native-shell.js` 自绘，位于右下角 `bottom:70px`），五项：
  `PotPlayer / mpv / VLC / KMPlayer / Jellyfin 原生网页`。
- 选择结果写入 `cb_shell_player`；`cb_selected_player` 由脚本恒定置为 `web_native`。
- 切到「Jellyfin 原生网页」时 `shellActive()` 为 false：不拉起播放器、不抑制 video，完全交给 Jellyfin。
- 其余「防剧透模糊」「网盘控制台」保持不变。

---

## 五、实施阶段（已按无 Rust 约束重排）

| 阶段 | 内容 | 状态 |
|---|---|---|
| **P0 侦察** | 静态部分**已完成**（video 选择器、容器、动画名、localStorage 机制）。剩余动态项：登录后确认播放页不因 video 被抑制而报错退出 | 🟡 静态完成，动态待登录 |
| **P1 放行** | 写 `localStorage` 放行 + 注入 `native-shell.js` 骨架 | ✅ **已完成并验证** |
| **P2 接管** | 侦测 + 拉 PotPlayer + P0 级抑制 + 覆盖层 | 🟡 代码已就位，待登录实测 |
| **P3 换集** | 监听 hash/轮询自动换集 | 🟡 代码已就位，待登录实测 |
| **P4 收敛** | 隐藏 dock 下拉、加开关、进度覆盖层 | ⬜ 未开始（依赖 P2/P3 结论） |

### P1 实测记录（已完成）

注入后打开 `http://127.0.0.1:8096/web/index.html`，观察到：

- CloudBridge 右下角 dock 的播放器下拉**自动变为「Jellyfin 原生网页」**——这是 `relax()` 已写入 `localStorage["cb_selected_player"] = "web_native"` 的直接证据，意味着现有拦截器的第 390 行会放行，**原生播放页可以正常进入**。
- 控制台无 JS 报错（仅有 KefinTweaks 自身的正常日志）。
- `custom-theme/native-shell.js` 返回 200，`index.html` 中 `DSH-NATIVE-SHELL` 块位于 `</head>` 之前，与皮肤块 `DSH-LOCAL-SKIN` 互不干扰。

**结论：P1 成立——"进得去原生播放页"这一前提已被打通，无需任何 Rust 编译。**

### P1 的一个设计修正（值得记录）

初版把 `relax()` 写在"确认处于播放页之后"执行，形成一个死循环：播放页进不去 → 无法 `relax()` → 更进不去。修正为**任何页面加载时先 `relax()`**，再判断是否处于播放页。这类"放行逻辑不能被放行条件本身阻塞"的顺序问题，是本方案最容易踩的坑。

---

## 六、验收标准

1. 点击播放后**先看到 Jellyfin 原生播放页**（含转场动画），不直接弹 PotPlayer。
2. 「下一集」「选集」可用，且每次换集 PotPlayer 跟随切换。
3. 退出再进同一集，显示上次观看位置。
4. PotPlayer 内右键可选字幕/音轨。
5. 网页无二次播放的音画（不能双声）。
6. dock 不再有六选一下拉。
7. 关掉开关后完全回到原生播放。

---

## 七、风险与回退

| 风险 | 影响 | 应对 |
|---|---|---|
| 播放页因 video 被抑制而报错/退出 | 方案失效 | P1 先只放行不抑制；P2 从最温和的抑制开始逐级加码 |
| Jellyfin 反复 `autoplay` 覆盖抑制 | 双声 | 周期性重复抑制（M3） |
| 换集不触发 `hashchange` | 不切集 | 800ms 轮询兜底 |
| 重复拉流/转码 | 带宽、NAS 负载 | 按 M3 分级升级 |
| 网页进度条点击无效 | 用户误以为能拖 | 覆盖层明示；后续可做 `/seek` 桥接 |
| PotPlayer 未安装 | 播不了 | 开关回退原生 |

**回退**：删 `custom-theme\native-shell.js` + 删 index.html 中的一行注入 + `localStorage.removeItem("cb_native_shell")`。不触碰 `cloud-bridge.exe`、不改数据库。

---

## 八、已确认的决策（用户已答复，覆盖原"待确认四点"）

| # | 问题 | 决定 |
|---|---|---|
| 1 | 网页进度条是否控制播放器 | **后置**，先不做 |
| 2 | 换集复用还是新开 | 未特别指定，沿用单实例 `/current` 复用 |
| 3 | 是否保留原生网页播放 | **保留**，作为独立选项（`web_native`） |
| 4 | mpv/VLC/KMPlayer 去留 | **保留并走同一条路线**（原生播放页 + 该播放器） |
| 5 | 内置 libmpv | **删除**，将来在独立应用中再加 |

据此，播放内核选择收敛为五项：

```
PotPlayer（默认） / mpv / VLC / KMPlayer / Jellyfin 原生网页
```

其中前四项走"原生播放页 + 外部播放器"，第五项完全不接管、走纯原生播放。

实现上把**两套选择器合并为一套**：隐藏 CloudBridge 原有的 `#cb-player-select`，由 `native-shell.js` 自绘 `#cb-shell-player`，选择结果存 `cb_shell_player`；而 CloudBridge 依赖的 `cb_selected_player` 由脚本**恒定置为 `web_native`**，以确保拦截器永远放行。这两个键的分离是本方案能同时满足"放行"与"记住用户选择"的关键。

---

## 九、P2 问题定位（第 3–4 轮）

用户实测截图显示：播放页正常打开、原生控制条在、但**视频是在网页里播的**，PotPlayer 没有接管，因而 madVR / LAV 未生效、右键菜单仍是网页的。

### 9.1 真正根因：播放页 URL 里没有 itemId（第 4 轮定位）

截图地址栏是 `http://127.0.0.1:8096/web/index.html#/video` —— **没有 `?id=`**。

这说明 Jellyfin 12.4 的播放页把 itemId 存在 React 内部状态里，**不写进 URL**。而脚本初版靠 `location.hash` 正则提取 itemId：

```js
var m = (location.hash || "").match(/#\/video\?[^#]*\bid=([a-f0-9]{32})/i);
if (!m) return null;      // ← 永远命中这条
```

于是 `tick()` 每次都拿到 `null` 直接 `reset()` 返回，**根本不进入接管流程**。用户看到的"网页继续播"不是降级，而是脚本压根没动手。

> 这是整个方案里最容易误判的一点：失败现象（网页在播）与"降级分支"表现完全一致，但真实原因在更前面的取参环节。

### 9.2 修复：搭 Jellyfin 自己的请求便车

既然拿不到 URL 参数，就改为**在脚本启动时 hook XHR 与 fetch**，捕获 Jellyfin 自己发出的两类请求：

| 捕获目标 | 得到什么 |
|---|---|
| `/Items/{id}/PlaybackInfo` 的响应 | `itemId`、`MediaSources[]`（含真实 Path） |
| `/Videos/{id}/stream?api_key=...` 的 URL | `itemId`、**`api_key`**、可直连的流地址 |

这两个来源**同时解决了 itemId 和鉴权**：`api_key` 直接从 Jellyfin 自己的请求 URL 里取，不再依赖 `window.ApiClient` 是否被暴露。

再补两路兜底：

- `video.htmlvideoplayer` 的 `currentSrc` / `src` 里正则反解 `/Videos/{id}/`；
- `localStorage["jellyfin_credentials"]`（该键在 `node_modules.jellyfin-apiclient.bundle.js` 中仍被引用，12.4 未完全废弃）。

itemId 的解析顺序最终为：**URL → 捕获的 PlaybackInfo → video.src → 放弃**。

### 9.3 次要问题：脚本自设了比服务端更严的鉴权门槛（已修）

初版：

```js
if (!a.apiKey || !a.userId) return Promise.resolve(false);
```

服务端 `player_sync.rs:214-217` 实际是：

```rust
.api_key(...).unwrap_or(cfg.jellyfin_api_key)   // 前端不传就用配置里的 key 兜底
```

**`api_key` 本不必由前端提供**，脚本却把它当硬门槛。现在改为：`api_key` 可空（服务端兜底），`userId` 尽力获取（拿不到时仍尝试拉起，只是进度回传会失效）。

### 9.4 一个曾经误导判断的现象：dock 显示

`enhancer.rs:451` 只在 `mountDock()` 时执行一次 `sel.value = state.player`，此后不同步。所以下拉框显示「PotPlayer (默认)」**只代表页面加载那一刻的值**，不能反映脚本随后改写 `cb_selected_player` 的结果。据此推断"放行失败"是错的——放行其实是成功的（否则根本进不去播放页）。

### 9.5 当前状态

- 已改为 hook 捕获方案，`node --check` 通过，HTTP 200。
- 新增 `diagnose()`，会打印：是否在播放页、`video.src` 前 80 字符、捕获到的 itemId / 源数 / apiKey 长度 / streamUrl、XHR 与 fetch 是否已 hook、以及据此推出的 `play_url`。

### 9.6 后端链路独立验证（第 5 轮，已通过）

为了把"前端取参"和"后端拉起"彻底分开，直接对 `/api/jellyfin/play` 发原始请求（完全不经过浏览器），用 `demo-media\Demo.S01E01.2160p.REMUX.DV.Atmos.mp4` 作为 play_url：

```json
{ "server_url": "http://127.0.0.1:8096", "api_key": null, "user_id": null,
  "item_id": "0123456789abcdef0123456789abcdef", "play_url": "<本地 mp4 绝对路径>",
  "title": "native-shell 后端链路测试", "framework_override": "pot_player" }
```

响应：

```json
{ "session_id": "56280b04d3b2", "framework": "pot_player",
  "program": "C:\\Program Files\\DAUM\\PotPlayer\\PotPlayerMini64.exe",
  "args": ["<mp4>", "/title=native-shell 后端链路测试", "/current"],
  "pid": 36588, "message": "Player launched successfully" }
```

PotPlayer 进程确实出现，窗口标题为 `native-shell 后端链路测试 - PotPlayer`。

**三条结论**：

1. 后端、播放器路径、`framework_override` 枚举、单实例 `/current` 全部正常。
2. **`api_key` 与 `user_id` 传 `null` 也能成功拉起** —— 印证 9.3 的放宽是正确且必要的。
3. 因此若仍未接管，问题必然在前端取参（itemId / play_url），不在后端。

### 9.7 播放器安装现状（第 5 轮实测）

`GET /api/player/detect` 的真实结果：

| 框架 | 已安装 | 路径 |
|---|---|---|
| `pot_player` | ✅ | `C:\Program Files\DAUM\PotPlayer\PotPlayerMini64.exe` |
| `mpv` | ❌ | — |
| `vlc` | ❌ | — |
| `km_player` | ❌ | — |
| `builtin_libmpv` | ❌ | — |

即：**只有 PotPlayer 可用**。选择器虽然保留了 mpv / VLC / KMPlayer 三项，但在装好对应软件前选了会拉起失败。需在 UI 上标注"未安装"，或在启动失败时给出明确提示。

### 9.8 前端抓包自检（第 6 轮，已通过，并抓出一个真 bug）

为了在不登录的前提下验证 hook 机制，临时写了一个 `test-probe.html`（已验证完毕，已删除）：页内构造 `video.htmlvideoplayer`，并向 `/Items/{32位id}/PlaybackInfo` 与 `/Videos/{32位id}/stream?api_key=...` 各发一个 XHR，观察脚本能否捕获。

结果（控制台原文）：

```
[native-shell] 最近相关请求 2 条（共记录 3 条）:
    /Items/0123456789abcdef0123456789abcdef/PlaybackInfo?UserId=probe
    /Videos/0123456789abcdef0123456789abcdef/stream?static=true&api_key=PROBEKEY123
[native-shell] 据此可用的 play_url: (空)
```

**捕获全部成功，但 play_url 却是空** —— 由此定位到一个真实缺陷：

`pickPlayUrl()` 原本要求候选地址匹配 `^https?://`：

```js
if (streamUrl && /^https?:\/\//i.test(streamUrl)) return streamUrl;
```

而 Jellyfin 返回的流地址常是**相对路径**（`/Videos/...`）。相对路径被这条检查直接丢弃，于是 `play_url` 为空、`launch()` 返回 `no-url`、最终降级回网页播放。

> 这与 9.1 的 URL 取参问题叠加：即使 hook 正确抓到了地址，也会因为"只认绝对 URL"而白抓。

修复：新增 `absolutize()`，把 `/xxx` 与 `//host/xxx` 补全为绝对 URL，`pickPlayUrl` 四个候选全部经过它。修复后同一自检输出：

```
[native-shell] 据此可用的 play_url: http://127.0.0.1:8096/Videos/0123456789abcdef0123456789abcdef/stream?static=true&api_key=PROBEKEY123
```

至此三段链路各自都验证过了：**hook 捕获 ✓ → play_url 解析 ✓ → 后端拉起 PotPlayer ✓**（9.6）。

### 9.9 仍可能失败的环节（若本次仍降级）

| 现象 | 结论 |
|---|---|
| `捕获itemId: (无)` 且 `捕获源数: 0` | hook 装得太晚或 Jellyfin 走了别的请求路径 |
| `捕获apiKey长度: 0` | 流请求未带 `api_key`（可能走 Header 鉴权），需改从请求头取 |
| 捕获齐全但 `play_url` 为空 | Path 不是 http（可能是本地 .strm 路径），需拼 `/Videos/{id}/stream` |
| 一切齐全但播放器没起 | 问题在 `POST /api/jellyfin/play` 的返回体 |

---

## 十、下一步

**需要你配合的一步**：在该播放页按 `F12` 打开 Console，执行：

```js
cbNativeShell.diagnose()
```

把 `console.table` 的表格连同后续日志发我（尤其注意有没有 `[native-shell] 降级原因: ...`）。据此可立即判定失败点：

| 现象 | 结论 |
|---|---|
| `ApiClient存在` 为 false 且 `apiKey长度` 为 0 | 12.4 未暴露 `window.ApiClient`，需换鉴权来源 |
| `userId` 为空 | 用户 ID 获取方式失效 |
| 取条目失败 / HTTP 401 | token 不可用 |
| `CloudBridge 不可达` | 侧车未运行或 CORS 被拒 |
| 条目 OK 但播放器仍没起来 | 问题在 `POST /api/jellyfin/play`，需看返回体 |

拿到结果即可进入 P4（收敛 UI、进度覆盖层、换集回归）。