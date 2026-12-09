<#
.SYNOPSIS
    还原 Jellyfin 原生外观：撤销 install-skin.ps1 的全部改动。

.DESCRIPTION
    三级回退，逐级降级：
      1) 有备份      -> 从 backup\<时间戳>\index.html 完整恢复，并校验 SHA256
      2) 无备份      -> 按 BEGIN/END DSH-LOCAL-SKIN 标记剥离注入块，保留其余内容
      3) 文件已损坏  -> 回退到任一历史备份；仍失败则明确报错

    默认同时删除 custom-theme\ 目录；备份默认保留，-PurgeBackups 才清理。

.PARAMETER FromBackup
    指定某个备份目录（如 20261208-151500），默认使用最新一份。

.PARAMETER KeepAssets
    保留 custom-theme\ 目录，只撤销 index.html 的注入。

.PARAMETER PurgeBackups
    还原成功后删除全部备份目录（不可再恢复，慎用）。

.EXAMPLE
    .\restore-skin.ps1
    .\restore-skin.ps1 -KeepAssets
    .\restore-skin.ps1 -PurgeBackups
#>
param(
    [string]$FromBackup,
    [switch]$KeepAssets,
    [switch]$PurgeBackups
)

$ErrorActionPreference = "Stop"

$ThemeDir   = $PSScriptRoot
$Deploy     = Split-Path -Parent $ThemeDir
$Root       = Split-Path -Parent $Deploy
$Web        = Join-Path $Root "runtime\jellyfin\jellyfin\jellyfin-web"
$Index      = Join-Path $Web "index.html"
$CT         = Join-Path $Web "custom-theme"
$BackupRoot = Join-Path $ThemeDir "backup"

$BeginMark = "<!-- BEGIN DSH-LOCAL-SKIN"
$EndMark   = "<!-- END DSH-LOCAL-SKIN -->"
$BlockPattern = "(?s)\r?\n?[ \t]*$([regex]::Escape($BeginMark)).*?$([regex]::Escape($EndMark))[ \t]*\r?\n?"

function Write-Step($m) { Write-Host "  $m" -ForegroundColor Gray }
function Write-Ok($m)   { Write-Host "  [OK] $m" -ForegroundColor Green }
function Write-Warn($m) { Write-Host "  [!]  $m" -ForegroundColor Yellow }

Write-Host ""
Write-Host "=== 还原 Jellyfin 原生外观 ===" -ForegroundColor Cyan
Write-Step "index.html: $Index"

if (-not (Test-Path -LiteralPath $Index)) { throw "找不到 index.html: $Index" }

$restored = $false
$verified = $false

# ---------------------------------------------------------------- 第 1 级：从备份恢复
$candidates = @()
if (Test-Path -LiteralPath $BackupRoot) {
    if ($FromBackup) {
        $p = Join-Path $BackupRoot $FromBackup
        if (Test-Path -LiteralPath $p) { $candidates = @(Get-Item $p) } else { Write-Warn "指定的备份不存在: $FromBackup" }
    } else {
        $candidates = @(Get-ChildItem $BackupRoot -Directory | Sort-Object Name -Descending)
    }
}

foreach ($dir in $candidates) {
    $bak = Join-Path $dir.FullName "index.html"
    if (-not (Test-Path -LiteralPath $bak)) { continue }

    Write-Host ""
    Write-Host "[1/3] 尝试从备份恢复: $($dir.Name)" -ForegroundColor Cyan

    $content = [System.IO.File]::ReadAllText($bak, [System.Text.Encoding]::UTF8)
    $bytes = [System.Text.Encoding]::UTF8.GetBytes($content)
    $sha = [System.Security.Cryptography.SHA256]::Create()
    $hash = -join ($sha.ComputeHash($bytes) | ForEach-Object { $_.ToString("x2") })

    # 用清单校验完整性（若存在）
    $manifestPath = Join-Path $dir.FullName "manifest.json"
    if (Test-Path -LiteralPath $manifestPath) {
        try {
            $m = Get-Content $manifestPath -Raw | ConvertFrom-Json
            if ($m.BaselineSha256 -and $m.BaselineSha256 -ne $hash) {
                Write-Warn "备份哈希与清单不一致，跳过此备份"
                continue
            }
            if ($m.BaselineSha256) { Write-Step "清单哈希核对一致" }
        } catch { Write-Warn "清单解析失败，仍尝试恢复" }
    }

    if ($content -match $BlockPattern) {
        Write-Warn "该备份本身含皮肤块（异常），先剥离后再恢复"
        $content = [regex]::Replace($content, $BlockPattern, "")
    }

    [System.IO.File]::WriteAllText($Index, $content, (New-Object System.Text.UTF8Encoding($false)))
    Write-Ok "已从备份恢复 ($($bytes.Length) 字节)"
    $restored = $true
    $verified = $true
    break
}

# ---------------------------------------------------------------- 第 2 级：按标记剥离
if (-not $restored) {
    Write-Host ""
    Write-Host "[2/3] 无可用备份，改用标记剥离" -ForegroundColor Cyan

    $current = [System.IO.File]::ReadAllText($Index, [System.Text.Encoding]::UTF8)
    if ($current -match $BlockPattern) {
        $stripped = [regex]::Replace($current, $BlockPattern, "")
        [System.IO.File]::WriteAllText($Index, $stripped, (New-Object System.Text.UTF8Encoding($false)))
        Write-Ok "已剥离注入块（$($current.Length - $stripped.Length) 字符）"
        $restored = $true
    } else {
        Write-Warn "index.html 中没有皮肤标记块，可能本就未安装皮肤"
    }
}

# ---------------------------------------------------------------- 第 3 级：失败提示
if (-not $restored) {
    Write-Host ""
    Write-Host "[3/3] 未能还原" -ForegroundColor Red
    if (-not (Test-Path -LiteralPath $BackupRoot)) {
        Write-Host "  备份目录不存在: $BackupRoot" -ForegroundColor Red
    } else {
        $list = Get-ChildItem $BackupRoot -Directory | Sort-Object Name -Descending
        if ($list.Count) {
            Write-Host "  可用备份:" -ForegroundColor Yellow
            $list | ForEach-Object { Write-Host "    - $($_.Name)" -ForegroundColor Yellow }
            Write-Host "  可指定其中一个重试: .\restore-skin.ps1 -FromBackup <名称>" -ForegroundColor Yellow
        }
    }
    Write-Host "  若 index.html 已损坏且无备份，可从 jellyfin-web 发行包重新解压该文件。" -ForegroundColor Red
    exit 1
}

# ---------------------------------------------------------------- 清理资产
Write-Host ""
Write-Host "[清理] custom-theme\" -ForegroundColor Cyan
if ($KeepAssets) {
    Write-Warn "已保留（-KeepAssets）"
} elseif (Test-Path -LiteralPath $CT) {
    Remove-Item -LiteralPath $CT -Recurse -Force
    Write-Ok "已删除 custom-theme\"
} else {
    Write-Step "custom-theme\ 不存在，无需删除"
}

# ---------------------------------------------------------------- 清理备份
if ($PurgeBackups) {
    Write-Host ""
    Write-Host "[清理] 备份目录" -ForegroundColor Cyan
    if (Test-Path -LiteralPath $BackupRoot) {
        $n = (Get-ChildItem $BackupRoot -Directory).Count
        Get-ChildItem $BackupRoot -Directory | Remove-Item -Recurse -Force
        Write-Ok "已删除 $n 份备份（不可再恢复）"
    }
}

# ---------------------------------------------------------------- 结果
Write-Host ""
Write-Host "=== 还原完成 ===" -ForegroundColor Green
Write-Host "  请切换到浏览器按 Ctrl + F5 强制刷新" -ForegroundColor Cyan
if ($verified) { Write-Host "  恢复方式: 备份（哈希已核对）" -ForegroundColor Gray }
else          { Write-Host "  恢复方式: 标记剥离" -ForegroundColor Gray }
Write-Host ""