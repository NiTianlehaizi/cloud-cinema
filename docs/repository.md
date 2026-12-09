# 仓库治理与版本控制约定

记录本项目的 Git 仓库信息、纳入范围、忽略策略与操作规范。**任何关于"什么该进库、什么不该"的争议，以本文件为准。**

---

## 一、仓库基本信息

| 项 | 值 |
|---|---|
| 远程地址 | `https://github.com/NiTianlehaizi/cloud-cinema.git` |
| 归属 | `NiTianlehaizi/cloud-cinema` |
| 可见性 | **public（公开）** |
| 默认分支 | `main` |
| 本地身份 | `NiTianlehaizi <NiTianlehaizi@users.noreply.github.com>` |
| 换行处理 | `core.autocrlf = false`（跨平台一致性优先，不自动转换） |

> 仓库创建于 2026-12-08，由本机通过 GitHub CLI / API 创建（使用系统凭据管理器中的 OAuth token，**token 仅驻留内存，未写入 `.git/config`、未落盘**），于 2026-12-09 完成历史提交安全与本机路径脱敏核验后切换为公开仓库。

### 提交历史

| 提交 | 说明 |
|---|---|
| `a29ab71` | 初始化：cloud-cinema 源码 + docs 文档（52 文件 / 0.58 MB） |
| `0e91309` | 补齐 design-04/05、P0 实证材料与验证工程（14 文件 / +1001） |
| `0e744c2` | 演进关系图补充双线结构 |
| 后续 | 新增仓库治理文档、deploy 脚本纳入 |

---

## 二、纳入范围：什么进库，什么不进

### 2.1 进库（源码与文档）

| 路径 | 内容 | 理由 |
|---|---|---|
| `README.md` | 仓库主页说明、双线架构总览、快速开始与全量文档导航 | 项目入口 |
| `cloud-cinema/` | Rust workspace（cloud-core / cloud-bridge / provider-plugin-sdk）、Jellyfin C# 插件、Tauri 外壳 | 产品源码 |
| `docs/` | 设计文档、使用手册、架构说明、`assets/` 下的实证截图与日志 | 文档即资产 |
| `tools/` | 可复跑的验证工程（仅源文件） | 复现能力 |
| `deploy/*.ps1`、`deploy/*.bat` | 启动/停止脚本 | 运维代码，不是运行数据 |
| `deploy/theme/*.ps1`、`*.css`、`*.js`、`*.md` | 皮肤安装/还原脚本、本地定制样式/脚本与操作速查 | 同上 |
| `feasibility-analysis.md` | 前期可行性分析 | 决策依据 |

### 2.2 不进库（运行数据与构建产物）

| 路径 | 内容 | 体积量级 | 理由 |
|---|---|---|---|
| `runtime/` | Jellyfin 发行包、ffmpeg、`jellyfin-web` | ~800 MB | 上游二进制，可重新下载 |
| `deploy/jellyfin-data/` | `jellyfin.db`（含媒体元数据、用户） | ~36 MB | 用户数据，且含隐私 |
| `deploy/cloud-bridge-data/` | 含 **1339 个 `.strm`** 与 SQLite | 大 | 生成物，可重建 |
| `deploy/jellyfin-cache/`、`jellyfin-log/`、`jellyfin-config/` | 缓存、日志、运行配置 | — | 易变 |
| `deploy/theme/backup/` | `index.html` 快照 | — | 一次性回退用 |
| `tools/**/bin/`、`obj/` | .NET 编译产物 | 224 文件 | 可重新 build |

---

## 三、忽略策略：`deploy/` 为什么用白名单

### 3.1 规则

```gitignore
/runtime/

/deploy/*
!/deploy/*.ps1
!/deploy/*.bat
!/deploy/theme/
/deploy/theme/*
!/deploy/theme/*.ps1
!/deploy/theme/*.css
!/deploy/theme/*.js
!/deploy/theme/*.md
```

### 3.2 为什么不是黑名单

早期用的是直接排除 `/deploy/`，简单但**会误伤脚本**——`install-skin.ps1` 是源码级资产，却因为放在部署目录里被一起排除。

改用**白名单**（默认拒绝，显式放行）的理由：

- 新增运行目录时**自动被排除**，不需要每次记得加规则；
- 只有确认无害的扩展名（`.ps1` / `.bat` / `.css` / `.js` / `.md`）才放行；
- 误放行的风险被限制在"多提交几个文本文件"，而不是"误传几百 MB 数据库"。

### 3.3 已验证

`git add -n deploy/` 干跑结果：**仅 12 个文件**（3 个 `.ps1` + 3 个 `.bat` + theme 的 6 个：`install-skin.ps1` / `restore-skin.ps1` / `native-shell.ps1` / `mediabar-blend.css` / `zh-cn-patch.js` / `README.md`），零运行数据。

> **规则改动后必须干跑验证**：`git add -n <路径>`，确认没有 `jellyfin-data`、`.db`、`.strm` 混入再真加。

### 3.4 .NET 产物单独排除

`tools/` 下的验证工程首次 `git add` 会带入 **224 个文件**（`bin/` 的 WebView2 DLL 与 `obj/`）。必须靠以下规则压住：

```gitignore
**/bin/
**/obj/
*.user
```

---

## 四、提交规范

### 4.1 格式

```
<type>: <一句话说明（中文）>

- 要点一
- 要点二
```

`type` 取值：`feat` / `fix` / `docs` / `refactor` / `chore` / `test`。

### 4.2 内容要求

- **说清"为什么"**，不只是"改了什么"。例如不写"更新 README"，写"皮肤描述对齐现状：Finimalism → ElegantFin"。
- **涉及取舍的提交要写代价**。例如"引入白名单规则以修复脚本被误排除"。
- 一次提交只做一件事；文档与代码混在一起时，优先拆成两次。

### 4.3 提交前检查清单

1. `git status` 通读一遍，确认没有意外文件；
2. 大目录先 `git add -n` 干跑；
3. 文档改动跑一次链接校验（见第六节）；
4. 确认没有把本机绝对路径、token、密码写进文件。

---

## 五、推送与凭证

推送走系统凭据管理器（Git Credential Manager）自动认证，**不需要也不应该把 token 写进 remote URL**。

```powershell
$env:GIT_TERMINAL_PROMPT = "0"   # 防止非交互环境挂起
$env:GCM_INTERACTIVE = "never"
git push origin main
```

**检查是否泄漏**：

```powershell
Select-String -Path .git/config -Pattern 'gho_|ghp_|@github\.com'
```

命中即说明 token 进了配置，必须立刻清理并轮换。

---

## 六、文档链接校验

文档改动后跑一次，避免断链：

```powershell
$root = (Resolve-Path "cloud-cinema-test").Path
$mds = Get-ChildItem $root -Recurse -Filter "*.md" -File |
       Where-Object { $_.FullName -notmatch "\\node_modules\\|\\obj\\|\\bin\\|\\target\\" }
$broken = @(); $total = 0
foreach ($f in $mds) {
  foreach ($m in [regex]::Matches([IO.File]::ReadAllText($f.FullName), '\]\(([^)]+)\)')) {
    $l = $m.Groups[1].Value.Trim()
    if ($l -match '^(https?:|mailto:|#)') { continue }
    $l = ($l -split '#')[0]; if (-not $l) { continue }
    $total++
    if (-not (Test-Path -LiteralPath (Join-Path $f.DirectoryName $l))) { $broken += "$($f.Name) -> $l" }
  }
}
"链接 $total 条，断链 $($broken.Count)"
```

当前基线：**58 条链接，0 断链**。

---

## 七、二进制资产的处置

`docs/assets/` 下的实证截图（PNG，共约 365 KB）**入库**，理由：

- 设计文档的关键结论依赖这些图（"嵌入成功"必须有画面为证）；
- 体积可控，远小于图片托管外链的长期失效风险；
- 避免文档依赖外部图床。

约束：新增二进制资产单张控制在 500 KB 内；超出的应压图或改用链接引用。

---

## 八、常见操作速查

```powershell
cd cloud-cinema-test

# 看状态与最近提交
git status --short
git log --oneline -5

# 干跑（强烈建议）
git add -n deploy/

# 提交
git add -A
git commit -m "docs: ..."

# 推送
$env:GIT_TERMINAL_PROMPT = "0"; $env:GCM_INTERACTIVE = "never"
git push origin main

# 本地与远程是否一致
git rev-parse HEAD; git rev-parse origin/main

# 某个文件为什么没被跟踪
git check-ignore -v <path>
```

---

## 九、已知约束与待决事项

1. **仓库已切换为公开**（已检查历史提交与追踪文件，确认无真实 token / Cookie 泄漏，并将 `deploy/start-all.ps1` 与 `tools/p0-embed/Form1.cs` 的本机路径改为动态探测）。
2. **`deploy/theme/backup/` 不入库**，因此换机器后无法直接还原皮肤；还原依赖重新运行 `install-skin.ps1`（上游资产会重新下载）。
3. **Jellyfin 升级会覆盖 `jellyfin-web`**，皮肤与注入会丢失——这是运行期现象，与仓库无关，重跑安装脚本即可恢复。
4. **大文件策略未启用 LFS**。当前最大入库文件是 `design-01`（30 KB）与两张 PNG（合计 365 KB），尚无必要；若将来引入视频/模型等资产，再评估 Git LFS。