Write-Host "Stopping CloudBridge & Jellyfin..." -ForegroundColor Yellow
Get-Process -Name "cloud-bridge", "jellyfin" -ErrorAction SilentlyContinue | Stop-Process -Force
Write-Host "Stopped." -ForegroundColor Green
