# 验证工程（tools/）

存放**不进入产品构建**、但用于证伪关键技术假设的最小工程。每个子目录对应一份设计文档里的"未验证项"。

---

## p0-embed —— 播放内核嵌入验证（对应 [design-05](../docs/design-05-player-kernel-adapter.md) 第一章）

一个 .NET 8 WinForms 小工程，用来回答两个问题：

1. **能不能把 PotPlayer 的窗口 `SetParent` 成子窗口？**
2. **WebView2 能不能透明叠在这个原生视频窗口之上？**

两个问题的答案都是"能"，且过程中挖出一个会致命的坑（全屏守护尺寸）。

### 怎么跑

```powershell
cd tools\p0-embed
dotnet build -c Release
.\bin\Release\net8.0-windows\P0Embed.exe
```

程序会自动：启动 PotPlayer → 等窗口 → `ESC` 退出全屏 → `SetParent` 到视频区 → 去边框 → 摆位 → 截图 → 退出。

约 25 秒跑完，**全程无需人工操作**。

### 产出在哪

结果写在 exe 同目录（`AppDomain.BaseDirectory`，不是项目根）：

```
bin\Release\net8.0-windows\p0-result.txt     # P0-B：SetParent 各步返回值与尺寸
bin\Release\net8.0-windows\p0-shot.png       # P0-B：嵌入后的截图
bin\Release\net8.0-windows\p0a-result.txt    # P0-A：覆盖层验证日志
bin\Release\net8.0-windows\p0a-shot.png      # P0-A：透明覆盖截图
```

已归档的证据副本在 [`../docs/assets/p0/`](../docs/assets/p0/)。

### 判读要点

**P0-B（`p0-shot.png`）**：彩条视频应精确填满黑色视频区，且**没有** PotPlayer 的标题栏、边框、控制条。

**P0-A（`p0a-shot.png`）**：同一张图里应能同时看到
- 底层彩条视频
- 左上角青蓝色网页标签「WebView2 覆盖层」
- 底部半透明网页控制条（视频透过它变暗）

宿主背景被刻意设成**洋红**作为哨兵色：**画面里一旦出现洋红，就说明透明没透到下层视频**，方案必须退回分区布局。

### 已知坑（写在这里避免重踩）

- **必须先把播放器退出全屏**。PotPlayer 全屏启动时窗口尺寸锁定为屏幕分辨率，`SetWindowPos` / `MoveWindow` 全部无效，表现为"嵌进去了但盖住整个窗口"。
- 结果文件在 exe 同目录，不在项目根。
- 运行会真的启动 PotPlayer 并播放 `deploy\cloud-bridge-data\demo-media` 里的 3.36 MB 测试片，跑完程序会 `Application.Exit()`，PotPlayer 随之退出。

### 依赖

- .NET 8 SDK
- `Microsoft.Web.WebView2`（已在 csproj 中声明）
- WebView2 Runtime（Windows 11 自带）

> P0 只验证"**能不能**"，不包含任何产品逻辑。产品实现走 Tauri（方案五 P1 起），本目录不参与产品构建。