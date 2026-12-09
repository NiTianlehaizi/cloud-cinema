$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
$Deploy = $PSScriptRoot
$JfDir = Join-Path $Root "runtime\jellyfin\jellyfin"
$JfExe = Join-Path $JfDir "jellyfin.exe"
$BridgeData = Join-Path $Deploy "cloud-bridge-data"
$StrmDir = Join-Path $BridgeData "cloud-library"

New-Item -ItemType Directory -Path $BridgeData, $StrmDir, (Join-Path $Deploy "jellyfin-data"), (Join-Path $Deploy "jellyfin-cache"), (Join-Path $Deploy "jellyfin-config"), (Join-Path $Deploy "jellyfin-log") -Force | Out-Null

# Export CloudBridge paths so Jellyfin's CloudBridge plugin always inherits the exact deploy\cloud-bridge-data directory
$env:CLOUD_BRIDGE_BIND = "127.0.0.1:19800"
$env:CLOUD_BRIDGE_DATA = $BridgeData
$env:CLOUD_STRM_DIR = $StrmDir
$env:JELLYFIN_URL = "http://127.0.0.1:8096"

# If Jellyfin is not running, start Jellyfin (its built-in CloudBridge plugin automatically starts cloud-bridge.exe)
$existingJf = Get-Process -Name "jellyfin" -ErrorAction SilentlyContinue
if (-not $existingJf) {
  Get-Process -Name "cloud-bridge" -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
  $ffmpegCandidates = @(
    (Join-Path $Root "runtime\ffmpeg\bin\ffmpeg.exe"),
    (Join-Path $env:USERPROFILE "ffmpeg\bin\ffmpeg.exe"),
    (Get-Command ffmpeg -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source -ErrorAction SilentlyContinue)
  ) | Where-Object { $_ -and (Test-Path -LiteralPath $_) }
  $ffmpeg = $ffmpegCandidates | Select-Object -First 1
  $jfArgs = @(
    "--datadir", (Join-Path $Deploy "jellyfin-data"),
    "--cachedir", (Join-Path $Deploy "jellyfin-cache"),
    "--configdir", (Join-Path $Deploy "jellyfin-config"),
    "--logdir", (Join-Path $Deploy "jellyfin-log"),
    "--webdir", (Join-Path $JfDir "jellyfin-web")
  )
  if ($ffmpeg) {
    $jfArgs += @("--ffmpeg", $ffmpeg)
  }
  Write-Host "[1/2] 正在启动 Jellyfin 12.4（内置 CloudBridge 插件将自动静默拉起网盘加速服务）..." -ForegroundColor Cyan
  Start-Process -FilePath $JfExe -ArgumentList $jfArgs -WorkingDirectory $JfDir -WindowStyle Minimized
} else {
  Write-Host "[1/2] Jellyfin 12.4 已在运行 (PID $($existingJf[0].Id))" -ForegroundColor Green
  if (-not (Get-Process -Name "cloud-bridge" -ErrorAction SilentlyContinue)) {
    Write-Host "      检测到 CloudBridge 未运行，正在自动补拉..." -ForegroundColor Yellow
    $BridgeExe = Join-Path $Root "runtime\cloud-bridge\cloud-bridge.exe"
    Start-Process -FilePath $BridgeExe -WorkingDirectory $BridgeData -WindowStyle Hidden
  }
}

Write-Host "[2/2] 等待 Jellyfin (8096) 与 CloudBridge (19800) 就绪..." -ForegroundColor Cyan
$jfOk = $false
$cbOk = $false
for ($i = 0; $i -lt 30; $i++) {
  if (-not $jfOk) {
    try { (Invoke-WebRequest -Uri "http://127.0.0.1:8096/health" -UseBasicParsing -TimeoutSec 2).StatusCode | Out-Null; $jfOk = $true } catch {}
  }
  if (-not $cbOk) {
    try { (Invoke-WebRequest -Uri "http://127.0.0.1:19800/health" -UseBasicParsing -TimeoutSec 2).StatusCode | Out-Null; $cbOk = $true } catch {}
  }
  if ($jfOk -and $cbOk) { break }
  Start-Sleep -Milliseconds 700
}

Write-Host ""
Write-Host "Jellyfin 媒体中心:  http://127.0.0.1:8096/  (就绪: $jfOk)" -ForegroundColor Green
Write-Host "CloudBridge 控制台: http://127.0.0.1:19800/ (就绪: $cbOk)" -ForegroundColor Green
Write-Host "STRM 媒体库目录:    $StrmDir" -ForegroundColor Yellow

if ($args -contains "--open-browser") {
  Start-Process "http://127.0.0.1:8096/"
}
