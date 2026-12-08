# 方案三设计文档：Jellyfin 前端皮肤本地化与交互优化（ElegantFin + KefinTweaks + Media Bar）

> 文档定位：记录本机 Jellyfin 12.4 的前端界面皮肤与交互定制方案——在**不修改 Jellyfin 服务端、数据库及 CloudBridge 任何代码**的前提下，将社区主流的 **ElegantFin 主题 + KefinTweaks 功能增强 + Media Bar v6 沉浸式大海报** 完整落地为**零外网依赖**的本地资产，并补齐全中文界面、Netflix 式沉浸首页与左右分栏剧集详情页，同时保证一键可回退。  
> 上游基准：[lscambo13/ElegantFin](https://github.com/lscambo13/ElegantFin)、[ranaldsgift/KefinTweaks](https://github.com/ranaldsgift/KefinTweaks)、[MakD/Jellyfin-Media-Bar](https://github.com/MakD/Jellyfin-Media-Bar)（另保留 [tedhinklater/finimalism](https://github.com/tedhinklater/finimalism) 作为备用预设 `-Preset finimalism`）。  
> 实测环境：`Jellyfin 12.4.0`（原生 Windows 进程，非 Docker），`--webdir` 指向 `runtime/jellyfin/jellyfin/jellyfin-web`。

---

## 一、核心演进与结论

### 1.1 为什么从 Finimalism 升级为 ElegantFin + KefinTweaks

初版复刻了 `Finimalism11 + Media Bar` 方案，但在实机使用中暴露出明显的**丝滑度与兼容瓶颈**：

| 维度 | 初版 Finimalism11（已保留为备用） | 现行默认 ElegantFin + KefinTweaks |
|---|---|---|
| 主题 CSS 体量 | ~200 KB（398 个 `!important`、80 处 `transition`、40 处 `animation`） | **~78 KB**（精简编译版，样式克制、掉帧显著减少） |
| 渲染开销 | 大面积 `backdrop-filter: blur(15~20px)` + 卡片流光 | 默认关闭卡片悬停流光（`--cardHoverEffect: none`），提供 `-LiteBlur` 开关 |
| 版本适配 | 面向 10.11 编写，在 12.4 上顶栏与部分详情页割裂 | 持续跟进 Jellyfin 12，官方提供完整变量体系与 `Desktop (Legacy)` 适配 |
| 功能增强 | 仅靠纯 CSS，无待看清单、无剧集页选集增强 | 内置待看清单（Watchlist）、追剧进度、无限滚动、剧集页直接选集、面包屑导航 |

### 1.2 核心设计原则

1. **单点注入 + 独立资产目录**：只改动 `jellyfin-web/index.html` 的一个标记块（`BEGIN/END DSH-LOCAL-SKIN`），全部新增资源隔离在 `jellyfin-web/custom-theme/`，与 Jellyfin 核心及 CloudBridge 完全解耦。
2. **运行期零第三方请求**：字体（Inter + Material Symbols Rounded）、主题 CSS、Media Bar、KefinTweaks 全量 110 个运行时脚本均本地化；显式关闭 `enableTrailers: false`（不加载 YouTube API）、`skinManager: false`（不拉取在线皮肤）、锁定 `kefinTweaksRootResolved` 为本地路径（不请求 GitHub API）。
3. **可逆与幂等**：`install-skin.ps1` 幂等可反复执行，`restore-skin.ps1` 按 SHA256 校验精确还原到原始 `index.html`。

---

## 二、目录与资产结构

```text
deploy/theme/                         # 运维侧（不受 Jellyfin 升级覆盖）
├── install-skin.ps1                  # 幂等安装/切换脚本（默认 elegantfin，支持 finimalism）
├── restore-skin.ps1                  # 三级降级一键还原脚本
├── mediabar-blend.css                # 本地定制样式：主页 D 沉浸融合 + 剧集左右分栏详情页
├── zh-cn-patch.js                    # 本地定制脚本：全中文补丁 + 每集注释 + 原地换季 + 统一详情入口
├── backup/<时间戳>/                  # 干净 index.html 基线与 manifest.json（SHA256）
└── README.md                         # 操作速查

runtime/jellyfin/jellyfin/jellyfin-web/
├── index.html                        # 唯一被改动的既有文件（注入标记块）
└── custom-theme/                     # 纯新增资产目录（还原时可整目录删除）
    ├── elegantfin.css                # ElegantFin 精简主题（外链字体已重写为本地）
    ├── mediabar-blend.css            # 同步自 deploy/theme/mediabar-blend.css
    ├── media-bar.css / media-bar.js  # Media Bar v6 本地化资产
    ├── zh-cn-patch.js                # 同步自 deploy/theme/zh-cn-patch.js
    ├── fonts/
    │   ├── fonts.css                 # Inter 本地 @font-face
    │   └── *.woff2                   # 14 个 Inter + Material Symbols Rounded 字体文件
    └── kefin-tweaks/                 # KefinTweaks 完整本地运行时（110 个文件，已剔除文档截图）
        ├── injector.js
        ├── scripts/
        ├── configuration/
        └── pages/
```

---

## 三、本地化实现要点

### 3.1 ElegantFin CSS 字体本地化

`ElegantFin-jellyfin-theme-build-latest-minified.css` 仅含两类外链（无外部 PNG 图标）：

1. Google Fonts `@import`（`Inter`）：URL 内包含分号（`wght@0,14..32,100..900;1,14..32,100..900`），脚本按括号闭合正则 `@import\s+url\([^)]*fonts\.googleapis[^)]*\)\s*;` 移除，并带 Chrome UA 拉取全部 `woff2` 生成本地 `fonts/fonts.css`。
2. 两处内联 `fonts.gstatic.com` 图标字体（`Material Symbols Rounded` 与 `Minimal` 子集）：自动下载到 `custom-theme/fonts/` 并替换为 `./fonts/*.woff2`。

### 3.2 KefinTweaks 全量本地化（无服务端插件依赖）

上游推荐通过 `JS Injector` 服务端插件在线拉取脚本；本方案改用 **GitHub Archive Zip 一次性打包同步**到 `custom-theme/kefin-tweaks/`（规避 GitHub API 匿名限流，剔除 `pages/images/` 节省体积），并在 `index.html` 注入配置：

```js
window.KefinTweaksConfig = {
  kefinTweaksRoot: "custom-theme/kefin-tweaks/",
  kefinTweaksRootResolved: "custom-theme/kefin-tweaks/",
  flattenSingleSeasonShows: { hideSingleSeasonContainer: true },
  seriesInfo: { use24HourTimeFormat: true },
  scripts: {
    skinManager: false,
    games: false,
    flattenSingleSeasonShows: true,
    seriesInfo: true,
    itemDetailsCollections: true,
    versionPreferences: true,
    infiniteScroll: true,
    removeContinue: true,
    subtitleSearch: true,
    watchlist: true,
    homeScreen: true,
    search: true,
    headerTabs: true,
    backdropLeakFix: true
  }
};
```

---

## 四、定制视觉与交互方案（实机打磨定稿）

### 4.1 首页：主页 D · Netflix 全幅沉浸直通「继续观看」风（`mediabar-blend.css`）

针对实机遇到的“高度过大、Media Bar v6 `.plate` 棕色实色块硬切线、上下割裂”等问题，最终定稿如下：

- **切换精简横幅布局**：`window.SlideshowConfig = { enableTrailers: false, layout: "classic" }`，去掉占高度的 4 行参数表。
- **彻底消除底部硬切线**：隐藏 Media Bar v6 的实色左侧色块 `.plate`，把超长羽化遮罩（`62% → 100%` 透明）直接施加到最外层 `#slides-container` 并覆盖 `--slideshow-bottom-fade`，任何子层都不会在底边产生横切线。
- **全透明顶栏 + 直通「继续观看」**：采用 ElegantFin 透明顶栏变量；大海报铺至 `84vh`、「继续观看」卡片在 `57vh` 处直接叠入渐隐氛围层；利用 `:has([data-type="CollectionFolder"])` 与 `:has(.homeLibraryButton)` 将「我的媒体」和「直播电视」自动顺移至页面底部（`order: 99`），首屏干净呈现「全幅大海报 → 继续观看 → 接下来」。

### 4.2 剧集详情页：桌面端左右分栏 + 免下滑直接选季选集（`mediabar-blend.css`）

针对默认详情页“背景占满首屏、必须下滑才能选集、剧集名底下带深灰方框”的痛点，在桌面宽屏（`≥1100px`）且存在剧集/分集容器时启用左右分栏（电影页与移动端保持原样）：

- **背景上提、消除顶部空白**：`.itemBackdrop` 改为 `position: fixed; height: 62vh` 羽化背景层，内容区从顶栏下方 `86px` 直接起排。
- **无灰底大标题 + 艺术字 Logo**：清除 `.detailRibbon` / `.nameContainer` 灰底框与边框，显式撑开 `.detailLogo` 高度，同时强化无 Logo 剧集的主标题字号与阴影。
- **真正的左信息 / 右选集（`display: contents` 网格摊平）**：
  - **左栏（37%）**：片名、评分（金色 IMDb 星标）、播放/待看/收藏按钮、简介、导演/工作室/类型；
  - **右栏（63%）**：
    - 第 1 行：**「季」单行横向滚动条**（卡片宽 `clamp(124px, 9.5vw, 148px)`，季数再多也不换行挤占下方；单季剧自动隐藏季栏，选集直接顶格第 1 行）；
    - 第 2 行（紧贴其下）：**选集卡片**（自动隐藏多余的「选择季」按钮，当前选中季海报高亮外框）；
  - **底部全宽（`.detailPageSecondaryContainer`）**：**紧凑圆形演职员头像** + 更多类似的，并锁死 `overflow-x: clip` 防止横向溢出。

### 4.3 本地交互与中文增强（`zh-cn-patch.js`）

- **全中文界面补丁**：通过轻量 `MutationObserver` 精准翻译 KefinTweaks 与 Media Bar 的顶栏、分区标题、直播电视按钮、详情页元信息（如 `Watchlist`、`My Media`、`Continue Watching`、`3 Seasons`、`46 Episodes`、`Ends at ...`），显式跳过 `.cardText` 防止误改影片原名。
- **每集卡片剧情注释**：对当前可见详情页的 `.series-episodes-mount` 分集卡片按季批量调用一次本地 Jellyfin 接口（`Users/{userId}/Items?Ids=...&Fields=Overview`）并做内存缓存，在每集标题下方展示 2 行柔和简介，悬停显示完整注释。
- **点「季」海报原地换季**：拦截「季」卡片点击（放行播放/已看/收藏/三点菜单按钮），静默桥接下方选集切换并同步高亮态，不再跳转新页面。
- **全站统一剧集详情入口**：从首页「继续观看 / 接下来」、搜索或待看清单点击单集卡片封面/标题时，自动跳转至所属剧集的左右分栏详情页（居中 `▶` 播放键依然直接播当前集）；所有详情页查询均限定在当前可见的 `.itemDetailPage:not(.hide)`，避免 Jellyfin 多页缓存串状态。

---

## 五、回退与隔离保障

- **与 CloudBridge 零耦合**：不修改 `cloud-cinema/` 任何代码与服务端插件；右下角 `#cb-dock`（`z-index: 99999`）与画质/夸克直连角标完全保留。
- **三级降级还原（`restore-skin.ps1`）**：
  1. 优先从 `backup/<时间戳>/index.html` 按 `manifest.json` 中的 `BaselineSha256` 校验后精确还原；
  2. 无备份时按 `BEGIN/END DSH-LOCAL-SKIN` 标记正则剥离注入块；
  3. 异常损坏时列出历史备份供 `-FromBackup` 指定恢复。
- **Jellyfin 升级无损**：脚本、本地补丁与备份均存放在 `deploy/theme/`，升级覆盖 `jellyfin-web` 后重跑 `.\install-skin.ps1` 即可完整恢复。

---

## 六、验证记录（实测）

| 验证项 | 结果 |
|---|---|
| 核心资产可达性 | `fonts.css`、`elegantfin.css`、`media-bar.css/.js`、`mediabar-blend.css`、`zh-cn-patch.js`、`kefin-tweaks/*` 全部 **HTTP 200** |
| 外链审计 | 激活 CSS 内 `googleapis` / `gstatic` / `i.ibb.co` / `jsdelivr` 命中数均为 **0** |
| 首页实测 | 主页 D 全幅大海报底部羽化自然，无 `.plate` 硬切线；「继续观看」直接承接，中文文案完整 |
| 剧集详情页实测 | 免下滑首屏呈现左信息 + 右选季/选集，每集下方显示 2 行中文注释，点季海报可原地换季，首页点单集统一跳转至该详情页 |
| CloudBridge 兼容 | 右下角 `#cb-dock` 与分集卡片上的 `1080P / 4K / 夸克直连` 角标正常显示且可用 |

---

## 七、运维速查

```powershell
cd deploy\theme

.\install-skin.ps1                  # 安装 / 重装默认组合（ElegantFin + KefinTweaks + 沉浸大海报 + 中文/分栏补丁）
.\install-skin.ps1 -NoMediaBar      # 关闭首页大海报，仅保留 ElegantFin + KefinTweaks
.\install-skin.ps1 -NoKefinTweaks   # 仅装纯 ElegantFin CSS（最轻量）
.\install-skin.ps1 -LiteBlur        # 关闭大面积毛玻璃 backdrop-filter 进一步提速
.\install-skin.ps1 -Force           # 强制重新下载全部上游资产
.\install-skin.ps1 -Preset finimalism # 切换回备用 Finimalism 预设（支持 -Variant 12 / -NoMediaBar）

.\restore-skin.ps1                  # 还原原生外观并删除 custom-theme
.\restore-skin.ps1 -KeepAssets      # 只撤销 index.html 注入，保留本地资源
```

操作后在浏览器按 **`Ctrl + F5`** 强制刷新即可生效，无需重启 Jellyfin。  
*(Jellyfin 12 提示：如个别页面样式不完整，请在右上角 **头像 → 显示 → 显示模式** 中选择 **`Desktop (Legacy)`**。)*
