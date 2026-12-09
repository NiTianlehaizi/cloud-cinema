<#
.SYNOPSIS
    为本地 Jellyfin 安装"本地化"皮肤：默认 ElegantFin 主题 + KefinTweaks 功能增强（也支持切换回 Finimalism）。

.DESCRIPTION
    所有 CSS / JS / 字体 / 脚本资产均下载到 jellyfin-web\custom-theme\ 并由本地相对路径引用，
    运行期不请求 jsdelivr / Google Fonts / GitHub API / i.ibb.co。

    唯一改动的文件是 jellyfin-web\index.html，注入内容被 BEGIN/END 标记包裹，
    restore-skin.ps1 可据此精确剥离，或从 backup 完整还原。

.PARAMETER Preset
    皮肤方案。
      elegantfin (默认) = ElegantFin 主题 + KefinTweaks 交互增强
      finimalism        = Finimalism 主题 + Media Bar 首页幻条

.PARAMETER NoKefinTweaks
    仅在使用 -Preset elegantfin 时生效：只安装纯 ElegantFin CSS，不注入 KefinTweaks JS。

.PARAMETER LiteBlur
    追加轻量化覆盖样式，关闭大面积 backdrop-filter 毛玻璃以换取更高帧率。

.PARAMETER Variant
    仅在使用 -Preset finimalism 时生效：11 = Modded UI（默认）；12 = 经典布局。

.PARAMETER NoMediaBar
    不安装首页顶部大海报轮播（Media Bar），适合极简或最低开销模式。

.PARAMETER Force
    即使 custom-theme 资产已存在，也重新下载覆盖。

.EXAMPLE
    .\install-skin.ps1
    .\install-skin.ps1 -NoKefinTweaks
    .\install-skin.ps1 -LiteBlur
    .\install-skin.ps1 -Preset finimalism -NoMediaBar
#>
param(
    [ValidateSet("elegantfin", "finimalism")]
    [string]$Preset = "elegantfin",
    [switch]$NoKefinTweaks,
    [switch]$LiteBlur,
    [ValidateSet("11", "12")]
    [string]$Variant = "11",
    [switch]$NoMediaBar,
    [switch]$Force
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

# ---------------------------------------------------------------- 路径与常量
$ThemeDir   = $PSScriptRoot
$Deploy     = Split-Path -Parent $ThemeDir
$Root       = Split-Path -Parent $Deploy
$Web        = Join-Path $Root "runtime\jellyfin\jellyfin\jellyfin-web"
$Index      = Join-Path $Web "index.html"
$CT         = Join-Path $Web "custom-theme"
$ImgDir     = Join-Path $CT "img"
$FontDir    = Join-Path $CT "fonts"
$KefinDir   = Join-Path $CT "kefin-tweaks"
$BackupRoot = Join-Path $ThemeDir "backup"

$BeginMark = "<!-- BEGIN DSH-LOCAL-SKIN"
$EndMark   = "<!-- END DSH-LOCAL-SKIN -->"
$BlockPattern = "(?s)\r?\n?[ \t]*$([regex]::Escape($BeginMark)).*?$([regex]::Escape($EndMark))[ \t]*\r?\n?"

$UserAgent = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36"
$JsDelivr  = "https://cdn.jsdelivr.net/gh"

function Write-Step($msg) { Write-Host "  $msg" -ForegroundColor Gray }
function Write-Ok($msg)   { Write-Host "  [OK] $msg" -ForegroundColor Green }
function Write-Warn($msg) { Write-Host "  [!]  $msg" -ForegroundColor Yellow }

function Get-RemoteText {
    param([string]$Url, [int]$Tries = 4)
    for ($i = 1; $i -le $Tries; $i++) {
        try {
            return (Invoke-WebRequest -Uri $Url -UseBasicParsing -TimeoutSec 60 -Headers @{ "User-Agent" = $UserAgent }).Content
        } catch {
            if ($i -eq $Tries) { throw "下载失败（$Tries 次）: $Url`n$($_.Exception.Message)" }
            Start-Sleep -Seconds 3
        }
    }
}

function Save-RemoteBinary {
    param([string]$Url, [string]$Destination, [int]$Tries = 4)
    for ($i = 1; $i -le $Tries; $i++) {
        try {
            Invoke-WebRequest -Uri $Url -OutFile $Destination -UseBasicParsing -TimeoutSec 90 -Headers @{
                "User-Agent"      = $UserAgent
                "Accept"          = "*/*"
                "Accept-Language" = "en-US,en;q=0.9"
            }
            return $true
        } catch {
            if ($i -eq $Tries) { return $false }
            Start-Sleep -Seconds 3
        }
    }
}

function Sync-GoogleFonts {
    param([string[]]$FamilyUrls, [string]$OutDir)
    $all = ""
    foreach ($u in $FamilyUrls) {
        $all += (Get-RemoteText $u) + "`n"
    }
    $urls = [regex]::Matches($all, 'url\((https://fonts\.gstatic\.com/[^)]+)\)') | ForEach-Object { $_.Groups[1].Value } | Sort-Object -Unique
    $map = @{}; $fontOk = 0
    foreach ($u in $urls) {
        $name = ($u -split '/')[-1]
        if (-not $name.EndsWith(".woff2")) { $name = ($u -replace '[^\w\.]', '_') + ".woff2" }
        $dest = Join-Path $OutDir $name
        if (-not $Force -and (Test-Path $dest) -and (Get-Item $dest).Length -gt 200) {
            $map[$u] = "./" + $name; $fontOk++; continue
        }
        if (Save-RemoteBinary $u $dest) { $map[$u] = "./" + $name; $fontOk++ }
    }
    $localized = $all
    foreach ($k in $map.Keys) { $localized = $localized.Replace($k, $map[$k]) }
    [System.IO.File]::WriteAllText((Join-Path $OutDir "fonts.css"), $localized, (New-Object System.Text.UTF8Encoding($false)))
    Write-Ok "字体 $fontOk/$($urls.Count) 个 woff2 + fonts.css 已生成"
}

# ---------------------------------------------------------------- 前置校验
Write-Host ""
Write-Host "=== Jellyfin 本地化皮肤安装 ===" -ForegroundColor Cyan
Write-Step "方案预设   : $Preset"
if ($Preset -eq "elegantfin") {
    Write-Step "功能增强   : $(if ($NoKefinTweaks) { '不安装 (-NoKefinTweaks)' } else { 'KefinTweaks（本地化）' })"
    Write-Step "首页大海报 : $(if ($NoMediaBar) { '不安装 (-NoMediaBar)' } else { 'Media Bar v6 + ElegantFin 官方适配样式' })"
} else {
    Write-Step "主题版本   : Finimalism$Variant"
    Write-Step "首页幻条   : $(if ($NoMediaBar) { '不安装 (-NoMediaBar)' } else { 'Media Bar v6' })"
}
if ($LiteBlur) { Write-Step "性能优化   : 开启 (-LiteBlur 关闭大面积毛玻璃)" }
Write-Step "webdir     : $Web"

if (-not (Test-Path -LiteralPath $Web))   { throw "找不到 jellyfin-web 目录: $Web" }
if (-not (Test-Path -LiteralPath $Index)) { throw "找不到 index.html: $Index" }

foreach ($d in @($CT, $ImgDir, $FontDir)) {
    New-Item -ItemType Directory -Path $d -Force | Out-Null
}
New-Item -ItemType Directory -Path $BackupRoot -Force | Out-Null

# ---------------------------------------------------------------- 备份 index.html
Write-Host ""
Write-Host "[1/5] 备份 index.html" -ForegroundColor Cyan

$original = [System.IO.File]::ReadAllText($Index, [System.Text.Encoding]::UTF8)
$hadSkin  = $original -match $BlockPattern
$baseHtml = if ($hadSkin) { [regex]::Replace($original, $BlockPattern, "") } else { $original }

if ($hadSkin) { Write-Warn "检测到已安装的皮肤块，将先剥离再重新注入（幂等）" }

$stamp     = Get-Date -Format "yyyyMMdd-HHmmss"
$backupDir = Join-Path $BackupRoot $stamp
New-Item -ItemType Directory -Path $backupDir -Force | Out-Null

$baseBytes = [System.Text.Encoding]::UTF8.GetBytes($baseHtml)
$sha256    = [System.Security.Cryptography.SHA256]::Create()
$baseHash  = -join ($sha256.ComputeHash($baseBytes) | ForEach-Object { $_.ToString("x2") })

[System.IO.File]::WriteAllText((Join-Path $backupDir "index.html"), $baseHtml, (New-Object System.Text.UTF8Encoding($false)))
Write-Ok "已保存干净基线: backup\$stamp\index.html"
Write-Step "基线 SHA256: $baseHash"

# ---------------------------------------------------------------- 资产下载
Write-Host ""
Write-Host "[2/5] 同步本地化资产到 custom-theme\" -ForegroundColor Cyan

try {
    if ($Preset -eq "elegantfin") {
        # ---- ElegantFin CSS
        $efPath = Join-Path $CT "elegantfin.css"
        if ($Force -or -not (Test-Path $efPath)) {
            $src = Get-RemoteText "$JsDelivr/lscambo13/ElegantFin@main/Theme/ElegantFin-jellyfin-theme-build-latest-minified.css"

            # 1) 移除 Google Fonts @import（注意 URL 内含分号，按括号闭合匹配）
            $impCount = ([regex]::Matches($src, '@import\s+url\([^)]*fonts\.googleapis[^)]*\)\s*;')).Count
            $src = [regex]::Replace($src, '@import\s+url\([^)]*fonts\.googleapis[^)]*\)\s*;', '/* [localized] Google Fonts moved to fonts/fonts.css */')

            # 2) 本地化内联的 fonts.gstatic.com 图标字体（Material Symbols Rounded）
            $gstaticUrls = [regex]::Matches($src, 'https://fonts\.gstatic\.com/[^)"''\s]+') | ForEach-Object { $_.Value } | Sort-Object -Unique
            $gIdx = 0
            foreach ($gu in $gstaticUrls) {
                $gIdx++
                $fname = if ($gu -match 'kit=') { "material-symbols-rounded-minimal.woff2" } elseif ($gu -match 'materialsymbolsrounded') { "material-symbols-rounded.woff2" } else { "ef-font-$gIdx.woff2" }
                $dest = Join-Path $FontDir $fname
                if (Save-RemoteBinary $gu $dest) {
                    $src = $src.Replace($gu, "./fonts/$fname")
                } else {
                    Write-Warn "图标字体下载失败: $fname"
                }
            }

            [System.IO.File]::WriteAllText($efPath, $src, (New-Object System.Text.UTF8Encoding($false)))
            Write-Ok "elegantfin.css  ($($src.Length) 字符, 移除 $impCount 处 @import, 本地化 $($gstaticUrls.Count) 个图标字体)"
        } else {
            Write-Step "elegantfin.css 已存在，跳过（-Force 可重下）"
        }

        # ---- Inter 字体本地化
        $fontsCss = Join-Path $FontDir "fonts.css"
        $needFonts = $Force -or -not (Test-Path $fontsCss) -or (-not ((Get-Content $fontsCss -Raw) -match "Inter"))
        if ($needFonts) {
            Sync-GoogleFonts -FamilyUrls @(
                "https://fonts.googleapis.com/css2?family=Inter:ital,opsz,wght@0,14..32,100..900;1,14..32,100..900&display=swap"
            ) -OutDir $FontDir
        } else {
            Write-Step "fonts.css（Inter）已存在，跳过"
        }

        # ---- Media Bar 首页大海报 + 本地无缝背景融合样式
        if (-not $NoMediaBar) {
            foreach ($pair in @(
                @{ N = "media-bar.css"; U = "$JsDelivr/MakD/Jellyfin-Media-Bar@6/slideshowpure.css" },
                @{ N = "media-bar.js";  U = "$JsDelivr/MakD/Jellyfin-Media-Bar@6/slideshowpure.js"  }
            )) {
                $p = Join-Path $CT $pair.N
                if ($Force -or -not (Test-Path $p)) {
                    $src = Get-RemoteText $pair.U
                    [System.IO.File]::WriteAllText($p, $src, (New-Object System.Text.UTF8Encoding($false)))
                    Write-Ok "$($pair.N)  ($($src.Length) 字符)"
                } else { Write-Step "$($pair.N) 已存在，跳过" }
            }
            $blendSrc = Join-Path $ThemeDir "mediabar-blend.css"
            if (Test-Path $blendSrc) {
                Copy-Item -Path $blendSrc -Destination (Join-Path $CT "mediabar-blend.css") -Force
                Write-Ok "mediabar-blend.css 已同步到 custom-theme\"
            }
        }

        # ---- 本地中文界面补丁（翻译 KefinTweaks & Media Bar 英文标签）
        $zhSrc = Join-Path $ThemeDir "zh-cn-patch.js"
        if (Test-Path $zhSrc) {
            Copy-Item -Path $zhSrc -Destination (Join-Path $CT "zh-cn-patch.js") -Force
            Write-Ok "zh-cn-patch.js 已同步到 custom-theme\"
        }

        # ---- KefinTweaks 全量本地化（通过 GitHub Archive zip，避免 API 限流）
        if (-not $NoKefinTweaks) {
            $ktInjector = Join-Path $KefinDir "injector.js"
            if ($Force -or -not (Test-Path $ktInjector)) {
                $tmpZip = Join-Path $env:TEMP "kefin-tweaks-$stamp.zip"
                $tmpDir = Join-Path $env:TEMP "kefin-tweaks-$stamp"
                try {
                    Write-Step "正在下载 KefinTweaks 源码包..."
                    $ok = Save-RemoteBinary "https://github.com/ranaldsgift/KefinTweaks/archive/refs/heads/main.zip" $tmpZip
                    if (-not $ok) { throw "下载 KefinTweaks zip 失败" }

                    if (Test-Path $tmpDir) { Remove-Item $tmpDir -Recurse -Force }
                    Expand-Archive -Path $tmpZip -DestinationPath $tmpDir -Force
                    $extractedRoot = Get-ChildItem $tmpDir -Directory | Select-Object -First 1
                    if (-not $extractedRoot) { throw "解压 KefinTweaks zip 后未找到目录" }

                    if (Test-Path $KefinDir) { Remove-Item $KefinDir -Recurse -Force }
                    New-Item -ItemType Directory -Path $KefinDir -Force | Out-Null

                    # 仅复制运行时所需目录与入口脚本，跳过 README 截图（pages\images）以节省体积
                    foreach ($item in @("injector.js", "kefinTweaks-plugin.js", "scripts", "styles", "configuration", "locales", "pages")) {
                        $srcItem = Join-Path $extractedRoot.FullName $item
                        if (Test-Path $srcItem) {
                            Copy-Item -Path $srcItem -Destination (Join-Path $KefinDir $item) -Recurse -Force
                        }
                    }
                    $docImages = Join-Path $KefinDir "pages\images"
                    if (Test-Path $docImages) { Remove-Item $docImages -Recurse -Force }

                    $ktCount = (Get-ChildItem $KefinDir -Recurse -File).Count
                    Write-Ok "KefinTweaks 已本地化到 custom-theme\kefin-tweaks\（$ktCount 个文件）"
                } finally {
                    if (Test-Path $tmpZip) { Remove-Item $tmpZip -Force -ErrorAction SilentlyContinue }
                    if (Test-Path $tmpDir) { Remove-Item $tmpDir -Recurse -Force -ErrorAction SilentlyContinue }
                }
            } else {
                Write-Step "kefin-tweaks\injector.js 已存在，跳过（-Force 可重下）"
            }
        }
    }
    else {
        # ---- Finimalism 预设（保留以便随时对比/切回）
        $finPath = Join-Path $CT "finimalism.css"
        if ($Force -or -not (Test-Path $finPath)) {
            $src = Get-RemoteText "$JsDelivr/tedhinklater/finimalism@main/Finimalism$Variant.css"
            $impCount = ([regex]::Matches($src, '@import\s+url\([^)]*fonts\.googleapis[^)]*\)\s*;')).Count
            $src = [regex]::Replace($src, "@import\s+url\([^)]*fonts\.googleapis[^)]*\)\s*;", "/* [localized] Google Fonts moved to fonts.css */")
            $imgCount = ([regex]::Matches($src, "https://i\.ibb\.co/[^'`")\s]+")).Count
            # 修正：finimalism.css 位于 custom-theme/ 下，图标位于 custom-theme/img/，应为 ./img/
            $src = [regex]::Replace($src, "https://i\.ibb\.co/[^'`")\s]+", { param($m) "./img/" + (($m.Value -split '/')[-1]) })
            [System.IO.File]::WriteAllText($finPath, $src, (New-Object System.Text.UTF8Encoding($false)))
            Write-Ok "finimalism.css  ($($src.Length) 字符, 移除 $impCount 处字体 @import, 本地化 $imgCount 处图标)"
        } else { Write-Step "finimalism.css 已存在，跳过（-Force 可重下）" }

        if (-not $NoMediaBar) {
            foreach ($pair in @(
                @{ N = "media-bar.css"; U = "$JsDelivr/MakD/Jellyfin-Media-Bar@6/slideshowpure.css" },
                @{ N = "media-bar.js";  U = "$JsDelivr/MakD/Jellyfin-Media-Bar@6/slideshowpure.js"  }
            )) {
                $p = Join-Path $CT $pair.N
                if ($Force -or -not (Test-Path $p)) {
                    $src = Get-RemoteText $pair.U
                    [System.IO.File]::WriteAllText($p, $src, (New-Object System.Text.UTF8Encoding($false)))
                    Write-Ok "$($pair.N)  ($($src.Length) 字符)"
                } else { Write-Step "$($pair.N) 已存在，跳过" }
            }
        }

        $logoMap = @{
            "anidb.png" = "https://i.ibb.co/GNzTYhz/anidb.png";             "anilist.png" = "https://i.ibb.co/tM2cNLZm/anilist.png"
            "applemusic.png" = "https://i.ibb.co/wZq3Xw5K/applemusic.png";  "imdb.png" = "https://i.ibb.co/WWKKmLcC/imdb.png"
            "kinopoisk.png" = "https://i.ibb.co/N6TZ0yjZ/kinopoisk.png";    "kitsu.png" = "https://i.ibb.co/Ng8RmDFg/kitsu.png"
            "musicbrainz.png" = "https://i.ibb.co/r2mW8XbQ/musicbrainz.png"; "myanimelist.png" = "https://i.ibb.co/YFbTWhnQ/myanimelist.png"
            "shokoanime.png" = "https://i.ibb.co/mChjxCk6/shokoanime.png";  "theaudiodb.png" = "https://i.ibb.co/TMqCZLtp/theaudiodb.png"
            "tmdb.png" = "https://i.ibb.co/Mk9r3tqm/tmdb.png";              "tmdbcollection.png" = "https://i.ibb.co/9kvKdzj9/tmdbcollection.png"
            "trakt.png" = "https://i.ibb.co/G6p74rm/trakt.png";             "tvdb.png" = "https://i.ibb.co/0jKrJ38d/tvdb.png"
            "tvmaze.png" = "https://i.ibb.co/YTqbgfJc/tvmaze.png"
        }
        $logoOk = 0; $logoFail = @()
        foreach ($n in $logoMap.Keys) {
            $dest = Join-Path $ImgDir $n
            if (-not $Force -and (Test-Path $dest) -and (Get-Item $dest).Length -gt 200) { $logoOk++; continue }
            if (Save-RemoteBinary $logoMap[$n] $dest) { $logoOk++ } else { $logoFail += $n }
        }
        Write-Ok "详情页徽标 $logoOk/$($logoMap.Count) 张就绪"
        if ($logoFail.Count) { Write-Warn "以下徽标下载失败: $($logoFail -join ', ')" }

        $fontsCss = Join-Path $FontDir "fonts.css"
        if ($Force -or -not (Test-Path $fontsCss) -or (-not ((Get-Content $fontsCss -Raw) -match "Geom"))) {
            Sync-GoogleFonts -FamilyUrls @(
                "https://fonts.googleapis.com/css2?family=Geom:ital,wght@0,300..900;1,300..900&display=swap",
                "https://fonts.googleapis.com/css2?family=Archivo+Narrow:ital,wght@0,400..700;1,400..700&display=swap",
                "https://fonts.googleapis.com/css2?family=IBM+Plex+Mono:wght@400;600&display=swap"
            ) -OutDir $FontDir
        } else { Write-Step "fonts.css 已存在，跳过" }
    }

    # ---- 可选轻量性能覆盖 CSS（-LiteBlur）
    $litePath = Join-Path $CT "lite-blur.css"
    if ($LiteBlur) {
        $liteCss = @"
/* Performance override: disable heavy real-time backdrop-filter blur */
.skinHeader, .mainDrawer, .dialog, .toast, .appfooter, .headerTabs, .cardOverlayContainer, .paperList, .selectionCommandsPanel {
  backdrop-filter: none !important;
  -webkit-backdrop-filter: none !important;
}
"@
        [System.IO.File]::WriteAllText($litePath, $liteCss, (New-Object System.Text.UTF8Encoding($false)))
        Write-Ok "lite-blur.css 已生成"
    }
}
catch {
    Write-Host ""
    Write-Host "资产准备失败，index.html 未被修改。" -ForegroundColor Red
    Write-Host $_.Exception.Message -ForegroundColor Red
    exit 1
}

# ---------------------------------------------------------------- 组装注入块
Write-Host ""
Write-Host "[3/5] 组装注入块" -ForegroundColor Cyan

$tag = if ($Preset -eq "elegantfin") {
    $parts = @("elegantfin")
    if (-not $NoKefinTweaks) { $parts += "kefintweaks" }
    if (-not $NoMediaBar)    { $parts += "mediabar" }
    $parts -join "+"
} else {
    "finimalism$Variant"
}

$lines = New-Object System.Collections.Generic.List[string]
$lines.Add("$BeginMark ($tag) | managed by deploy\theme\install-skin.ps1 -->")
$lines.Add('<link rel="stylesheet" href="custom-theme/fonts/fonts.css">')

if ($Preset -eq "elegantfin") {
    $lines.Add('<link rel="stylesheet" href="custom-theme/elegantfin.css">')
    if (-not $NoMediaBar) {
        $lines.Add('<link rel="stylesheet" href="custom-theme/media-bar.css">')
        $lines.Add("<link rel=`"stylesheet`" href=`"custom-theme/mediabar-blend.css?v=$stamp`">")
        $lines.Add('<script>window.SlideshowConfig = { enableTrailers: false, layout: "classic" };</script>')
        $lines.Add('<script defer src="custom-theme/media-bar.js"></script>')
    }
    if ($LiteBlur) {
        $lines.Add('<link rel="stylesheet" href="custom-theme/lite-blur.css">')
    }
    if (-not $NoKefinTweaks) {
        $lines.Add('<script>window.KefinTweaksConfig = { kefinTweaksRoot: "custom-theme/kefin-tweaks/", kefinTweaksRootResolved: "custom-theme/kefin-tweaks/", flattenSingleSeasonShows: { hideSingleSeasonContainer: true }, seriesInfo: { use24HourTimeFormat: true }, scripts: { skinManager: false, games: false, flattenSingleSeasonShows: true, seriesInfo: true, itemDetailsCollections: true, versionPreferences: true, infiniteScroll: true, removeContinue: true, subtitleSearch: true, watchlist: true, homeScreen: true, search: true, headerTabs: true, backdropLeakFix: true } };</script>')
        $lines.Add('<script defer src="custom-theme/kefin-tweaks/injector.js"></script>')
    }
    if (Test-Path (Join-Path $CT "zh-cn-patch.js")) {
        $lines.Add("<script defer src=`"custom-theme/zh-cn-patch.js?v=$stamp`"></script>")
    }
} else {
    $lines.Add('<link rel="stylesheet" href="custom-theme/finimalism.css">')
    if ($LiteBlur) {
        $lines.Add('<link rel="stylesheet" href="custom-theme/lite-blur.css">')
    }
    if (-not $NoMediaBar) {
        $lines.Add('<link rel="stylesheet" href="custom-theme/media-bar.css">')
        $lines.Add('<script>window.SlideshowConfig = { enableTrailers: false, layout: "classic" };</script>')
        $lines.Add('<script defer src="custom-theme/media-bar.js"></script>')
    }
}
$lines.Add($EndMark)
$block = ($lines -join "`n")

# ---------------------------------------------------------------- 注入
Write-Host ""
Write-Host "[4/5] 注入 index.html" -ForegroundColor Cyan

$headClose = $baseHtml.LastIndexOf("</head>")
if ($headClose -lt 0) {
    Write-Host "index.html 中找不到 </head>，无法注入。" -ForegroundColor Red
    exit 1
}

$injected = $baseHtml.Insert($headClose, $block + "`n")

try {
    [System.IO.File]::WriteAllText($Index, $injected, (New-Object System.Text.UTF8Encoding($false)))
    $check = [System.IO.File]::ReadAllText($Index, [System.Text.Encoding]::UTF8)
    if ($check -notmatch $BlockPattern) { throw "写入后校验失败：找不到注入块" }
    Write-Ok "已注入，位置：</head> 之前（方案: $tag）"
}
catch {
    Write-Host "注入失败，正在回滚..." -ForegroundColor Red
    [System.IO.File]::WriteAllText($Index, $baseHtml, (New-Object System.Text.UTF8Encoding($false)))
    Write-Host "已回滚到注入前状态。错误: $($_.Exception.Message)" -ForegroundColor Red
    exit 1
}

# ---------------------------------------------------------------- 清单与自检
Write-Host ""
Write-Host "[5/5] 写入清单并自检" -ForegroundColor Cyan

$assets = Get-ChildItem $CT -Recurse -File | ForEach-Object {
    [pscustomobject]@{
        Path   = $_.FullName.Substring($CT.Length + 1)
        Bytes  = $_.Length
        Sha256 = (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower()
    }
}
$manifest = [pscustomobject]@{
    InstalledAt    = (Get-Date).ToString("o")
    Preset         = $Preset
    Tag            = $tag
    LiteBlur       = [bool]$LiteBlur
    WebDir         = $Web
    IndexFile      = $Index
    BaselineSha256 = $baseHash
    BaselineLength = $baseBytes.Length
    BackupDir      = $backupDir
    AssetCount     = $assets.Count
    Assets         = $assets
}
$manifest | ConvertTo-Json -Depth 5 | Out-File (Join-Path $backupDir "manifest.json") -Encoding utf8
Write-Ok "清单: backup\$stamp\manifest.json（$($assets.Count) 个资产）"

# 外链审计（仅审计激活中的核心 CSS）
$auditFiles = if ($Preset -eq "elegantfin") {
    @((Join-Path $CT "elegantfin.css"), (Join-Path $FontDir "fonts.css"))
} else {
    @((Join-Path $CT "finimalism.css"), (Join-Path $FontDir "fonts.css"))
}
$leaks = @()
foreach ($fp in $auditFiles) {
    if (-not (Test-Path $fp)) { continue }
    $t = [System.IO.File]::ReadAllText($fp)
    foreach ($pat in @("googleapis", "gstatic", "i\.ibb\.co", "jsdelivr")) {
        if ($t -match $pat) { $leaks += "$(Split-Path $fp -Leaf) -> $pat" }
    }
}
if ($leaks.Count) {
    Write-Warn "核心 CSS 外链残留:"
    $leaks | ForEach-Object { Write-Warn "  $_" }
} else {
    Write-Ok "外链审计通过：激活 CSS 内无 googleapis / gstatic / i.ibb.co / jsdelivr"
}

Write-Host ""
Write-Host "=== 安装完成 ($tag) ===" -ForegroundColor Green
Write-Host "  打开      : http://127.0.0.1:8096/" -ForegroundColor Cyan
Write-Host "  强制刷新  : Ctrl + F5" -ForegroundColor Cyan
Write-Host "  还原      : .\restore-skin.ps1" -ForegroundColor Yellow
Write-Host "  备份位置  : $backupDir" -ForegroundColor Gray
if ($Preset -eq "elegantfin") {
    Write-Host ""
    Write-Host "  [Jellyfin 12 提示] 若部分页面样式不完整，请在右上角 头像 -> 显示 -> 显示模式" -ForegroundColor DarkYellow
    Write-Host "                     切换为「Desktop (Legacy)」（桌面旧版）以获得 ElegantFin 最佳效果。" -ForegroundColor DarkYellow
}
