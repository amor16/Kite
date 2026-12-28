param(
    [switch]$PurgeData
)

$ErrorActionPreference = 'Stop'

$installDir = Join-Path $env:LOCALAPPDATA 'Kite'
$exeDst = Join-Path $installDir 'kite.exe'
$uiCacheDir = Join-Path $installDir 'ui-cache'
$dataDir = Join-Path $env:APPDATA 'Kite'
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$runName = 'Kite'
$shortcutPath = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Kite.lnk'

Write-Host '[1/4] Stopping kite process if running...'
$running = Get-Process -Name 'kite' -ErrorAction SilentlyContinue
if ($running) {
    $running | Stop-Process -Force
    $running | Wait-Process -Timeout 5 -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 300
}

Write-Host '[2/4] Removing autostart registry entry...'
if (Test-Path $runKey) {
    Remove-ItemProperty -Path $runKey -Name $runName -ErrorAction SilentlyContinue
}

Write-Host '[3/4] Removing Start Menu shortcut...'
if (Test-Path $shortcutPath) {
    Remove-Item -Path $shortcutPath -Force
}

Write-Host '[4/4] Removing installed files...'
if (Test-Path $exeDst) {
    Remove-Item -Path $exeDst -Force
}
if (Test-Path $uiCacheDir) {
    Remove-Item -Path $uiCacheDir -Recurse -Force
}
if ($PurgeData) {
    if (Test-Path $installDir) {
        Remove-Item -Path $installDir -Recurse -Force
    }
    if (Test-Path $dataDir) {
        Remove-Item -Path $dataDir -Recurse -Force
    }
    Write-Host "Purged data directories: $installDir, $dataDir"
} else {
    Write-Host "Kept user data in $dataDir (pass -PurgeData to remove everything)."
}

Write-Host 'Uninstall complete.'
