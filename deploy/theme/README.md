# Jellyfin 本地化皮肤（ElegantFin + KefinTweaks + 沉浸式大海报）

默认采用实机打磨定稿的组合：**ElegantFin 主题** + **KefinTweaks 功能增强** + **Media Bar v6 沉浸大海报** + **本地定制层（主页 D 全幅直通继续观看、剧集详情页左右分栏与原地换季、每集简介注释、全中文补丁、统一剧集详情入口）**。全部资源本地化，运行期不请求 jsdelivr / Google Fonts / GitHub API / YouTube，且完全不改动 CloudBridge 项目。

> 本文件是**操作速查**。方案演进、DOM 适配细节、实测验证与回退设计见 [docs/design-03-skin-localization.md](../../docs/design-03-skin-localization.md)。

---

## 一、默认装了什么（`-Preset elegantfin`）

| 项目 | 来源 / 职责 | 本地位置 |
|---|---|---|
| 主题 CSS | [lscambo13/ElegantFin](https://github.com/lscambo13/ElegantFin) `latest-minified.css`（~78 KB） | `jellyfin-web\custom-theme\elegantfin.css` |
| 功能增强 JS/CSS | [ranaldsgift/KefinTweaks](https://github.com/ranaldsgift/KefinTweaks) 完整运行时（110 文件） | `jellyfin-web\custom-theme\kefin-tweaks\` |
| 首页大海报 | [MakD/Jellyfin-Media-Bar](https://github.com/MakD/Jellyfin-Media-Bar) v6（`layout: "classic"`，关预告片） | `custom-theme\media-bar.css` / `.js` |
| 字体 | Inter + Material Symbols Rounded（14 个 woff2） | `custom-theme\fonts\` |
| 本地布局定制 CSS | 主页 D 全幅羽化融合 + 剧集页左右分栏 + 圆形演职员头像 | `deploy\theme\mediabar-blend.css` → `custom-theme\` |
| 本地交互/汉化 JS | 全中文补丁 + 每集注释 + 点季海报原地换季 + 首页单集统一进剧集页 | `deploy\theme\zh-cn-patch.js` → `custom-theme\` |

唯一被修改的既有文件是 `jellyfin-web\index.html`，注入块被 `BEGIN/END DSH-LOCAL-SKIN` 标记包裹，可精确剥离或按备份 SHA256 还原。

---

## 二、核心体验亮点

- **首页（主页 D 沉浸风）**：全透明顶栏 + 全幅大海报底部超长平滑羽化（无 `.plate` 硬切线），正下方直接承接「继续观看」，「我的媒体」与「直播电视」自动顺移至页面底部。
- **剧集详情页（桌面端 ≥1100px 左右分栏）**：免下滑直接首屏呈现——左栏无灰底大标题/艺术字 Logo + 按钮 + 简介，右栏上方为单行横向滚动「季」海报栏（多季不挤占），紧贴下方为带 2 行中文剧情注释的选集卡片；点季海报直接原地换季，底部全宽展示紧凑圆形演职员头像。
- **统一入口**：从首页「继续观看 / 接下来」点击卡片封面或标题时统一进入该剧集左右分栏详情页；点击卡片居中 `▶` 播放键依然直接播放当前集。

---

## 三、日常操作

```powershell
cd deploy\theme

# 安装 / 重装默认组合（幂等，可反复执行）
.\install-skin.ps1

# 关闭首页顶部大海报，仅保留 ElegantFin + KefinTweaks
.\install-skin.ps1 -NoMediaBar

# 仅装纯 ElegantFin CSS，不注入 KefinTweaks JS（最轻量）
.\install-skin.ps1 -NoKefinTweaks

# 关闭大面积毛玻璃 backdrop-filter，进一步提升滚动帧率
.\install-skin.ps1 -LiteBlur

# 强制重新下载全部上游资源
.\install-skin.ps1 -Force

# 切换回备用 Finimalism 预设（支持 -Variant 12 / -NoMediaBar）
.\install-skin.ps1 -Preset finimalism

# 还原原生外观（删除 custom-theme）
.\restore-skin.ps1

# 只撤销 index.html 改动、保留本地资源
.\restore-skin.ps1 -KeepAssets
```

改完在浏览器按 **Ctrl + F5** 强制刷新即可生效，**不需要重启 Jellyfin**。

---

## 四、Jellyfin 12 提示与回退

- **显示模式**：若个别页面样式不完整，请在右上角 **头像 → 显示（Display）→ 显示模式（Display Mode）** 中切换为 **`Desktop (Legacy)`**（桌面旧版）。
- **三级回退**：`restore-skin.ps1` 按「SHA256 校验备份还原 → 标记块精确剥离 → 历史备份指引」逐级兜底；Jellyfin 升级覆盖 `jellyfin-web` 后，重跑 `.\install-skin.ps1` 即可恢复全部皮肤与定制补丁。
