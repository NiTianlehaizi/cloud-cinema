# CloudBridge + Jellyfin 使用与部署手册

本手册针对已部署在本地 `deploy/` 目录下的 **Jellyfin 子方案 2A（原版 Jellyfin 12.4 + CloudBridge Sidecar + MIT 插件 + Web Enhancer）**。

---

## 一、一键启动与访问入口（打开 Jellyfin 自动全套开启）

`Jellyfin.Plugin.CloudBridge.dll`（v0.2.0）已内置 `CloudBridgeLifecycleService` 托管服务：**只要启动 Jellyfin，就会自动静默拉起 `cloud-bridge.exe`（无需额外黑框），关闭 Jellyfin 时也会自动联动清理退出**。

在 `deploy/` 目录提供一键入口：
- **一键启动并打开网页（推荐）**：双击 `一键启动-Jellyfin网盘影院.bat`（或执行 `.\start-all.ps1`）
  - 仅需启动 `jellyfin.exe`，其内置插件会自动拉起 `cloud-bridge.exe`（继承您当前 Windows 交互桌面，PotPlayer 免弹窗直起 + Win32 毫秒级进度回传开箱即用），待 `8096` 与 `19800` 就绪后自动打开浏览器。
- **本机版：启动后直接进入 Firefox 应用窗口**：双击 `一键启动-Jellyfin网盘影院-本机版.bat`
  - 与上面的流程完全相同，只是服务就绪后不再调用默认浏览器，而是唤起 Firefox 的「Web 应用」窗口（`-taskbar-tab` 任务栏标签页），得到无地址栏的独立应用形态。
  - 实现方式：`start-local.ps1` 先复用 `start-all.ps1` 完成启动与就绪等待，再自动定位 `%APPDATA%\Microsoft\Windows\Start Menu\Programs\Firefox Web 应用\Jellyfin.lnk` 并启动它；**不硬编码应用 UUID**，Firefox 重建快捷方式后仍然有效。找不到快捷方式时自动回退到默认浏览器。
  - 原版脚本未做任何修改；两版入口可并存，按需双击。改动前的原始启动链路快照存于 `deploy\launcher-backup\<时间戳>\`。
- **停止服务**：`.\stop-all.ps1`（或直接关闭 Jellyfin 即可联动停止 `cloud-bridge`）

启动后默认访问地址：
- **CloudBridge 控制台**：`http://127.0.0.1:19800/`
- **Jellyfin 媒体中心**：`http://127.0.0.1:8096/`

> **桌面窗口化建议**：在 Edge 或 Chrome 中打开 `http://127.0.0.1:8096/`，点击地址栏右侧的「安装此站点为应用（PWA）」，即可得到无地址栏、可自由缩放窗口的现代桌面体验。

---

## 二、首次配置流程（5 分钟完成）

### 第 1 步：初始化 Jellyfin 并获取 API Key
1. 打开 `http://127.0.0.1:8096/`，按向导创建管理员账号（媒体库可先留空，稍后在 CloudBridge 一键自动导入）。
2. 进入 Jellyfin 右上角 **控制台 → API 密钥 → 点击 `+`**，创建一条名为 `CloudBridge` 的密钥并复制。
3. 打开 `http://127.0.0.1:19800/`，在 **「4. 同步日志与 Jellyfin 服务器设置」** 中填入：
   - **Jellyfin 地址**：`http://127.0.0.1:8096`
   - **Jellyfin API Key**：粘贴刚才复制的密钥
   - **Jellyfin API Key**：粘贴刚才复制的密钥，点击**保存服务器配置**。（影视元数据由 Jellyfin 内置 TMDB 等刮削器自动完成；`CloudBridge` 仅写入 `.strm` 与技术/网盘来源 `<tag>` 标签）。

### 第 2 步：接入网盘 / OpenList / 本地数据源
在控制台 **「3. 网盘 / OpenList / 本地接入」** 卡片中选择对应方式：
- **夸克网盘 / 115 网盘**：点击生成扫码链接用手机 App 扫码，或直接粘贴浏览器 Cookie（夸克需含 `__pus` 和 `__puus`；115 需含 `UID`、`CID`、`SEID`）。
- **OpenList / WebDAV**：填写服务地址（如 `http://127.0.0.1:5244`）；OpenList 支持直接填 Admin Token，也支持只填用户名+密码由 `CloudBridge` 自动调用 `/api/auth/login` 换取并缓存 JWT Token。
- **本地目录 / SMB / 已有 STRM**：填写本机或映射目录路径（如 `D:\Media`）。
- **外部多网盘插件（可选）**：当启动了独立的 `providers-extra`（AGPL-3.0）进程后，选择外部插件并填入插件服务地址与网盘 ID（如 `uc`、`123`、`139`、`xunlei`）。

### 第 3 步：自定义媒体库、绑定文件夹并一键导入 Jellyfin
1. 在 **「1. 自定义媒体库与 Jellyfin 导入地址」** 自由新建媒体库分类（支持 `电影`、`电视节目/剧集`、`动漫/番剧`、`音乐/无损音频`、`音乐视频/演唱会`、`电子书/有声书`、`家庭视频`、`混合影音`）。
2. 在已添加的数据源上点击 **「📂 浏览目录并绑定分类」**，在可视化目录树中逐层点进目标文件夹，选择归属媒体库并勾选是否递归子目录与自动同步伴随字幕（`.ass`/`.srt`/`.vtt`）/ 歌词（`.lrc`）/ 封面。
3. 在对应媒体库卡片直接点击 **「🚀 一键同步并导入 Jellyfin」**：
   - 自动先扫描该库绑定的网盘/OpenList 文件夹，清洗防和谐文件名（**绝不修改网盘原文件**），生成 `.strm` + `.nfo` + 伴随字幕/歌词；
   - 随后自动调用 Jellyfin 12.4 API 创建或挂载对应媒体库（自动启用实时监听与刮削），并触发扫描刷新；也可以点击 **「📋 复制地址」** 手动粘贴到 Jellyfin。

---

## 三、五大播放器框架切换与单集标签使用

在 Jellyfin 网页右下角会自动悬浮 **CloudBridge 工具条**：
- **播放器框架切换与剧集自动解析**：随时切换 **PotPlayer（默认）** / **mpv** / **VLC** / **KMPlayer** / **内置 libmpv** / **Jellyfin 原生网页**。
  - **电影与单集直连播放**：点击电影、单集，或直接点击**整部剧集（Series）/ 某一季（Season）封面**的播放按钮时，前端会自动解析为「下一集（NextUp）/ 首集未看单集」的直连加速流（`http://127.0.0.1:19800/stream/...`），绝不会把整部剧的容器地址发给播放器。
  - **音乐 / 有声书自动放行**：点击音乐、专辑、有声书或电子书时，默认放行给 Jellyfin 原生网页播放条，不会误弹视频播放器。
  - **第三方播放器进度回传（记住看到的分秒）**：
    - **桌面模式（推荐，通过 `启动-CloudBridge桌面模式.bat` 启动）**：`CloudBridge` 直接唤起本机 PotPlayer（免浏览器弹窗）并每 2 秒通过 Win32 `WM_USER` 读取毫秒级实时播放进度（兼容单实例 `/current` 复用），同步写入 Jellyfin 12.4 `/Sessions/Playing/*` 与 `POST /UserItems/{itemId}/UserData`；下次在 Jellyfin 点继续观看时自动携带 `/seek=HH:MM:SS` 精准跳回上次分秒，播放达 90% 自动标记已看。
    - **后台协议模式（非交互桌面兜底）**：若 `CloudBridge` 运行在后台服务或非交互桌面，自动通过浏览器 `potplayer://` 协议唤醒本机 PotPlayer，并基于 `LocalStreamProxy` 流代理遥测记录观看历史与估算进度。
- **单集标签徽章**：在剧集季列表与单集详情页，自动将 `.nfo` 中的 `<tag>` 渲染为彩色芯片徽章（金色=网盘来源、蓝色=4K/REMUX/杜比视界/Atmos 等技术参数、粉红=高分神回/季终集/特别篇）。
- **防剧透模糊**：点击工具条的 **「防剧透模糊」** 按钮，所有未观看单集的剧照会自动高斯模糊，鼠标悬停时临时清晰预览。

---

## 四、界面主题与本地化皮肤（可选）

`deploy\theme\` 提供一键本地化皮肤与交互增强方案（独立于 CloudBridge，零服务端改动）：默认安装 **ElegantFin 主题 + KefinTweaks 功能增强 + Media Bar v6 沉浸大海报**，并附带本地定制的**全中文补丁、主页全幅羽化直通「继续观看」、剧集详情页左右分栏（免下滑选季选集 + 每集注释 + 原地换季）**，全部资源落地到 `jellyfin-web\custom-theme\`，运行期零第三方外网请求。设计与实测细节见 [design-03-skin-localization.md](design-03-skin-localization.md)。

```powershell
cd deploy\theme

.\install-skin.ps1                   # 安装 / 重装默认组合（幂等，可反复执行）
.\install-skin.ps1 -NoMediaBar       # 关闭首页大海报，仅保留 ElegantFin + KefinTweaks
.\install-skin.ps1 -NoKefinTweaks    # 仅装纯 ElegantFin 主题（最轻量）
.\install-skin.ps1 -LiteBlur         # 关闭大面积毛玻璃，进一步提速
.\install-skin.ps1 -Preset finimalism # 如需切回旧版 Finimalism 预设
.\restore-skin.ps1                   # 一键还原原生外观
```

- 只修改 `jellyfin-web\index.html` 一个文件，注入内容被 `BEGIN/END DSH-LOCAL-SKIN` 标记包裹，可按备份 SHA256 精确还原；Jellyfin 升级覆盖 `jellyfin-web` 后重跑脚本即可恢复。
- **不需要重启 Jellyfin**，操作后在浏览器按 `Ctrl + F5` 强制刷新即可生效。
- 在 Jellyfin 12 上如遇个别页面样式不完整，请在右上角 **头像 → 显示 → 显示模式** 中切换为 **`Desktop (Legacy)`**。
- 首页「继续观看 / 接下来」点击卡片居中 `▶` 可直接续播当前集，点击封面或标题则统一进入左右分栏剧集详情页。

---

## 五、环境变量配置（可选）

`cloud-bridge.exe` 支持通过以下环境变量覆盖默认配置（`deploy/start-all.ps1` 已自动设置）：
- `CLOUD_BRIDGE_BIND`：监听地址（默认 `127.0.0.1:19800`）
- `CLOUD_BRIDGE_DATA`：配置 JSON、SQLite 与临时演示媒体存放目录（默认 `./cloud-bridge-data`）
- `CLOUD_STRM_DIR`：本地 STRM 与 NFO 总根目录
- `JELLYFIN_URL`：Jellyfin 服务端地址（默认 `http://127.0.0.1:8096`）
- `CLOUD_BRIDGE_SECRET`：用于派生本地凭据 AES-256-GCM 加密密钥的口令
