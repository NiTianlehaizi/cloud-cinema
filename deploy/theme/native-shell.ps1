<#
.SYNOPSIS
    注入 / 撤销 "原生播放页 + PotPlayer 混合播放层"（native-shell.js）。

.DESCRIPTION
    在 jellyfin-web\index.html 的 </head> 前插入一个带标记的 <script>，
    加载 custom-theme\native-shell.js。撤销时按标记精确剥离。

    与 install-skin.ps1 的皮肤注入块互不干扰：本脚本只匹配自己的 DSH-NATIVE-SHELL 标记。

.PARAMETER Uninstall
    撤销注入（剥离脚本引用），并可选择保留 / 删除 native-shell.js。

.PARAMETER KeepScript
    与 -Uninstall 配合：只从 index.html 剥离，不删除 native-shell.js 文件。

.EXAMPLE
    .\native-shell.ps1
    .\native-shell.ps1 -Uninstall
#>
param(
    [switch]$Uninstall,
    [switch]$KeepScript
)

$ErrorActionPreference = "Stop"

$ThemeDir = $PSScriptRoot
$Deploy   = Split-Path -Parent $ThemeDir
$Root     = Split-Path -Parent $Deploy
$Web      = Join-Path $Root "runtime\jellyfin\jellyfin\jellyfin-web"
$Index    = Join-Path $Web "index.html"
$Script   = Join-Path $Web "custom-theme\native-shell.js"
$BackupRoot = Join-Path $ThemeDir "backup"

$BeginMark = "<!-- BEGIN DSH-NATIVE-SHELL"
$EndMark   = "<!-- END DSH-NATIVE-SHELL -->"
$Pattern   = "(?s)\r?\n?[ \t]*$([regex]::Escape($BeginMark)).*?$([regex]::Escape($EndMark))[ \t]*\r?\n?"

# 用脚本内容哈希做缓存击穿：脚本一改，URL 就变，浏览器必然重新拉取
$ver = ""
if (Test-Path -LiteralPath $Script) {
    $ver = (Get-FileHash -LiteralPath $Script -Algorithm SHA256).Hash.Substring(0, 10).ToLower()
}

$Block = @"
$BeginMark | managed by deploy\theme\native-shell.ps1 -->
<script defer src="custom-theme/native-shell.js?v=$ver"></script>
$EndMark
"@

if (-not (Test-Path -LiteralPath $Index)) { throw "找不到 index.html: $Index" }

$html = [System.IO.File]::ReadAllText($Index, [System.Text.Encoding]::UTF8)
$had  = $html -match $Pattern

if ($Uninstall) {
    Write-Host ""
    Write-Host "=== 撤销 native-shell 注入 ===" -ForegroundColor Cyan
    if ($had) {
        $html = [regex]::Replace($html, $Pattern, "")
        [System.IO.File]::WriteAllText($Index, $html, (New-Object System.Text.UTF8Encoding($false)))
        Write-Host "  已从 index.html 剥离脚本引用" -ForegroundColor Green
    } else {
        Write-Host "  index.html 中没有 DSH-NATIVE-SHELL 标记，无需剥离" -ForegroundColor Yellow
    }
    if (-not $KeepScript -and (Test-Path -LiteralPath $Script)) {
        Remove-Item -LiteralPath $Script -Force
        Write-Host "  已删除 custom-theme\native-shell.js" -ForegroundColor Green
    }
    Write-Host ""
    Write-Host "  浏览器请按 Ctrl + F5；若仍被接管，控制台执行：" -ForegroundColor Gray
    Write-Host "    localStorage.removeItem('cb_native_shell'); localStorage.removeItem('cb_selected_player')" -ForegroundColor DarkGray
    exit 0
}

Write-Host ""
Write-Host "=== 注入 native-shell ===" -ForegroundColor Cyan
if (-not (Test-Path -LiteralPath $Script)) {
    throw "找不到 native-shell.js: $Script"
}

# 备份（仅在首次注入时留档）
$stamp = Get-Date -Format "yyyyMMdd-HHmmss"
$bakDir = Join-Path $BackupRoot "$stamp-native-shell"
New-Item -ItemType Directory -Path $bakDir -Force | Out-Null
[System.IO.File]::WriteAllText((Join-Path $bakDir "index.html"), $html, (New-Object System.Text.UTF8Encoding($false)))
Write-Host "  备份: backup\$stamp-native-shell\index.html" -ForegroundColor Gray

if ($had) {
    $html = [regex]::Replace($html, $Pattern, "")
    Write-Host "  检测到旧注入，已先剥离（幂等）" -ForegroundColor Yellow
}

$pos = $html.LastIndexOf("</head>")
if ($pos -lt 0) { throw "index.html 中找不到 </head>" }

$html = $html.Insert($pos, $Block + "`n")
[System.IO.File]::WriteAllText($Index, $html, (New-Object System.Text.UTF8Encoding($false)))

$check = [System.IO.File]::ReadAllText($Index, [System.Text.Encoding]::UTF8)
if ($check -notmatch $Pattern) {
    # 回滚
    [System.IO.File]::WriteAllText($Index, [System.IO.File]::ReadAllText((Join-Path $bakDir "index.html")), (New-Object System.Text.UTF8Encoding($false)))
    throw "写入后校验失败，已回滚"
}

Write-Host "  已注入，位置：</head> 之前" -ForegroundColor Green
Write-Host ""
Write-Host "  下一步：浏览器 Ctrl + F5，然后随便点开一集。" -ForegroundColor Cyan
Write-Host "  · 正常：先进入原生播放页，画面由 PotPlayer 输出，右上角有提示" -ForegroundColor Gray
Write-Host "  · 失败：会提示“已回退到网页原生播放”，不影响正常观看" -ForegroundColor Gray
Write-Host "  · 关闭：控制台执行 cbNativeShell.off()" -ForegroundColor DarkGray
Write-Host ""