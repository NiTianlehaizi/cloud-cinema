# 本机版启动入口：启动 Jellyfin 后，优先用 Firefox Web 应用（PWA）窗口打开。
# 原版入口 一键启动-Jellyfin网盘影院.bat 保持不动，仍走默认浏览器。
$ErrorActionPreference = "Stop"

$Deploy   = $PSScriptRoot
$StartAll = Join-Path $Deploy "start-all.ps1"

if (-not (Test-Path -LiteralPath $StartAll)) {
    Write-Host "找不到 start-all.ps1，无法启动服务。" -ForegroundColor Red
    exit 1
}

# 1) 复用标准启动流程：启动 Jellyfin、插件自动拉起 CloudBridge、等待 8096 与 19800 就绪。
#    此处不传 --open-browser，避免先把默认浏览器拉起来。
& $StartAll

# 2) 定位 Firefox Web 应用快捷方式（不硬编码 UUID，跟随 Firefox 自身维护的 .lnk）
$appName    = "Jellyfin.lnk"
$searchDirs = @(
    (Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\Firefox Web 应用"),
    (Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"),
    (Join-Path $env:USERPROFILE "Desktop")
)

$lnk = $null
foreach ($dir in $searchDirs) {
    if (-not (Test-Path -LiteralPath $dir)) { continue }
    $lnk = Get-ChildItem -LiteralPath $dir -Filter $appName -File -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $lnk) {
        $lnk = Get-ChildItem -LiteralPath $dir -Filter $appName -File -Recurse -ErrorAction SilentlyContinue | Select-Object -First 1
    }
    if ($lnk) { break }
}

# 3) 启动应用窗口
if ($lnk) {
    try {
        Start-Process -FilePath $lnk.FullName
        Write-Host ""
        Write-Host "[本机版] 已用 Firefox Web 应用打开 Jellyfin" -ForegroundColor Green
        Write-Host "         快捷方式: $($lnk.FullName)" -ForegroundColor DarkGray
    }
    catch {
        Write-Host ""
        Write-Host "[本机版] 唤起 Firefox Web 应用失败，改用默认浏览器" -ForegroundColor Yellow
        Start-Process "http://127.0.0.1:8096/"
    }
}
else {
    Write-Host ""
    Write-Host "[本机版] 未找到 Jellyfin.lnk，改用默认浏览器打开" -ForegroundColor Yellow
    Write-Host "         如需应用窗口，请在 Firefox 中把 http://127.0.0.1:8096/ 安装为 Web 应用" -ForegroundColor DarkGray
    Start-Process "http://127.0.0.1:8096/"
}