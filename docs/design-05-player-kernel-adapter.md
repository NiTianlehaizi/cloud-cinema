# 方案五设计文档：播放内核接入层（用户自带播放器 + 原生播放体验）

> 文档状态：**P0 已完成，技术地基已实证成立**。P1（Tauri 壳）待开工。
> 目标：用户可接入自己原有的播放器内核（PotPlayer / mpv / VLC / 任意 exe），同时保留原生播放体验（播放页、换集、选集、进度、动画）。
> 与方案一的关系：本文是 [design-01-tauri-rust-desktop.md](design-01-tauri-rust-desktop.md) 3.4 节「播放器调度」的增补，把"调用外部播放器"升级为"可嵌入的内核适配层"。

---

## 一、P0 结论：两个致命风险点都已证伪为可行

在写任何业务代码之前，先做了最小 Win32 验证（代码在 [`tools/p0-embed/`](../tools/README.md)，可复跑）。**两个原本可能推翻整个方案的问题，都得到了肯定答案。**

### 1.1 P0-B：PotPlayer 能否被 SetParent 成子窗口

实测（WinForms 宿主 + `SetParent`）：

| 项 | 结果 |
|---|---|
| 窗口类名 | `PotPlayer64` |
| SetParent 返回旧父 | `0x1000C`（桌面窗口），`GetLastError=0` |
| 新父窗口 | `0x1D1014` = 视频区 Panel 句柄 ✓ |
| `WS_CHILD` | `true` ✓ |
| 去边框 | `WS_POPUP`/`WS_CAPTION`/`WS_THICKFRAME` 均清除 ✓ |

截图见 [p0b-setparent.png](assets/p0/p0b-setparent.png)：视频画面（彩条 + 时间码 `00:00:02.125`）**精确填满视频区，无标题栏、无边框、无 PotPlayer 自身控制条**。

### 1.2 P0-B 的副产物：一个会致命的坑

首次实测发现 PotPlayer 窗口尺寸**坚持 2560×1440**（等于屏幕分辨率），`SetWindowPos` 与 `MoveWindow` 全部无效，视频区被它整个覆盖。

原因：**PotPlayer 以全屏状态启动**（样式 `0x960B0000`，含 `WS_POPUP`，尺寸 = 屏幕）。全屏窗口会守护自己的尺寸，塞不进任何子区域。

解法：`SetParent` **之前**先发 `WM_KEYDOWN/WM_KEYUP VK_ESCAPE` 使其退出全屏。实测：

```
初始尺寸     = 2560x1440   （全屏）
ESC 之后     = 1379x653    （窗口模式）
嵌入后       = 1000x600    ✓ 与视频区精确一致
```

> **这是本方案必须固化的启动协议**：任何嵌入动作前，先确保播放器处于窗口模式。否则会出现"看起来嵌进去了、其实盖住一切"的假成功。

### 1.3 P0-A：WebView2 能否透明覆盖在原生视频之上

播放页的控制条必须浮在画面上，这要求网页层盖在原生窗口之上且中间透明。

实测（WebView2 `DefaultBackgroundColor = Transparent` + `BringToFront`）：

截图见 [p0a-webview2-overlay.png](assets/p0/p0a-webview2-overlay.png)，同屏可见三层：

1. **底层**：PotPlayer 播放的彩条视频，完整可见
2. **左上角**：网页绘制的青蓝色标签「WebView2 覆盖层」
3. **底部**：网页绘制的半透明控制条，视频透过它微微变暗

宿主 Form 背景设为洋红作为哨兵色——**画面中未出现洋红**，证明透明确实透到了下层兄弟窗口，而不是透到宿主背景。

> 结论：**「网页 UI 浮层 + 原生视频底层」的组合在独立版里成立**，这正是浏览器里做不到、而独立版能做的关键差异。

### 1.4 环境就绪情况

| 依赖 | 状态 |
|---|---|
| Rust | `cargo 1.100.1` / `rustc 1.100.1`，toolchain `stable-x86_64-pc-windows-gnu` |
| C++ 链接器 | 无 MSVC，使用已有 MinGW-w64（gcc 16.1.0）——与 README 的 gnu 构建方式一致 |
| Node / pnpm | node v26.1.0 / pnpm 11.21.0 |
| WebView2 Runtime | 158.0.4370.61 |
| Tauri CLI | 待装（P1） |

> 注意：`%USERPROFILE%\.cargo\bin` 已在**用户 PATH** 中，但新开的进程需要刷新环境变量才能直接调用 `cargo`。

---

## 二、为什么独立版能做成、浏览器做不到

| | 浏览器方案（已失败） | 独立版方案 |
|---|---|---|
| 宿主窗口归属 | 浏览器进程，网页在沙箱内 | **自己的进程**，WebView 只是子窗口 |
| 能否放原生窗口 | ❌ 无 API（NPAPI 已死） | ✅ `SetParent` 成 `WS_CHILD` |
| 透明叠加 | 无 | ✅ WebView2 `Transparent` 背景 |
| 结论 | 只能弹独立播放器 | **可做视觉一体** |

---

## 三、目标架构

```
Tauri 主窗口 (HWND_P)
├── WebView2               ← Jellyfin 播放页（选集/换集/进度/动画，原生优点直接复用）
│      透明背景，播放页内隐藏 <video>，露出下方视频区
└── VideoHost (WS_CHILD)   ← 按网页上报的矩形定位
        └── 用户播放器窗口（嵌入方式随内核能力而定）
```

三条链路：

- **UI 链路**：WebView2 → Jellyfin `#/video`，零重写
- **画面链路**：`cloud-core` 起流 → 用户播放器解码 → 嵌入 VideoHost
- **同步链路**：播放器进度 → `cloud-core` → Jellyfin `UserData`（已有）

## 四、内核接入层（核心抽象）

### 4.1 能力分级

| 等级 | 嵌入方式 | 适用内核 | 观感 |
|---|---|---|---|
| **L3 进程内渲染** | 自己窗口内渲染纹理 | libVLC（`set_hwnd`）、libmpv（`--wid`） | 完美 |
| **L2 句柄绑定** | 播放器接受外部 HWND | mpv（`--wid=`） | 完美 |
| **L1 窗口收养** | `SetParent` + 去边框（P0 已验证） | PotPlayer、MPC、任意 exe | 良 |
| **L0 独立窗口** | 不嵌入，并排 | 兜底 | 中 |

**按探测结果自动选级，失败逐级降级到 L0，保证永远能看片。**

### 4.2 统一契约

```
probe()      -> Capabilities    // 安装路径、是否支持 wid、窗口类名
attach(host) -> Result          // 嵌入（含"先退全屏"协议）
detach()
play(req)                       // url / seek / title / 字幕
progress()   -> Position
control(cmd)                    // pause / resume / seek / volume
```

新增播放器 = 新增一个 impl。

### 4.3 首发内核矩阵

| 内核 | 等级 | 依据 |
|---|---|---|
| PotPlayer | L1 | 无 wid 接口，P0 已实证可行 |
| mpv | L2 | `--wid=` |
| libmpv（内置） | L3 | design-01 3.4 已规划 |
| VLC | L3 | libVLC `set_hwnd` |
| 自定义 exe | L1 / L0 | 参数模板 |

---

## 五、P0 结论对实施的直接影响

| 结论 | 对 P1 的约束 |
|---|---|
| 全屏会守护尺寸 | 启动协议固定为「先 ESC 退出全屏 → 再 SetParent → 再 SetWindowPos」 |
| WebView2 透明覆盖可用 | 播放页可以采用「全屏浮层 UI」，不必退回分区布局 |
| 跨进程 SetParent 成功但依赖消息循环 | 需加超时与重试，失败降级 L0 |
| PotPlayer 自绘 UI 在子窗口内仍会响应（P0-A 里右键菜单弹出） | 需考虑拦截其右键/快捷键，交由网页 UI 接管 |

---

## 六、P1 计划（下一步）

1. 用 `pnpm create tauri-app` 建最小壳（React + TS）
2. 主窗口内创建 `VideoHost` 子窗口（`raw-window-handle` + `windows` crate）
3. WebView2 加载 `http://127.0.0.1:8096/web/index.html`，注入「隐藏 video + 上报视频区矩形」
4. Rust 侧收矩形 → `SetWindowPos` 同步
5. 打通最小闭环：点播放 → 进播放页 → PotPlayer 嵌入 → 进度回传

## 七、风险与兜底

| 风险 | 缓解 |
|---|---|
| 播放器更新后窗口类名变化 | 类名走配置，探测失败降级 L0 |
| 跨 DPI 模糊 | 全进程 `PER_MONITOR_AWARE_V2` + `WM_DPICHANGED` |
| 焦点争抢 | 显式焦点路由（点击视频区→播放器，Esc→壳） |
| 全屏语义冲突 | 禁用播放器自身全屏，改宿主全屏 |
| 适配层过度设计 | 首发只做 PotPlayer + mpv 两个实现 |

## 八、不做的事

- 不逆向 PotPlayer 二进制、不修改其安装目录
- 不重写 Jellyfin 播放页（原生优点直接复用）
- 不改 `cloud-bridge` 现有流与进度能力，只在其上加适配层