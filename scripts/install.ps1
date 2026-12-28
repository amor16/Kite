param(
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'

$repoRoot = Split-Path -Parent $PSScriptRoot
$uiDir = Join-Path $repoRoot 'ui-topbar'
$exeSrc = Join-Path $repoRoot 'target\release\kite.exe'
$installDir = Join-Path $env:LOCALAPPDATA 'Kite'
$exeDst = Join-Path $installDir 'kite.exe'
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$runName = 'Kite'
$startMenuDir = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'
$shortcutPath = Join-Path $startMenuDir 'Kite.lnk'

if (-not $SkipBuild) {
    Write-Host '[1/5] Building frontend (ui-topbar)...'
    Push-Location $uiDir
    try {
        npm run build
        if ($LASTEXITCODE -ne 0) {
            throw "Frontend build failed with exit code $LASTEXITCODE"
        }
    } finally {
        Pop-Location
    }

    Write-Host '[2/5] Building single-file release executable...'
    Push-Location $repoRoot
    try {
        cargo build --release
        if ($LASTEXITCODE -ne 0) {
            throw "Cargo release build failed with exit code $LASTEXITCODE"
        }
    } finally {
        Pop-Location
    }
} else {
    Write-Host '[1-2/5] Skipping build (-SkipBuild).'
}

if (-not (Test-Path $exeSrc)) {
    throw "Release executable not found: $exeSrc"
}

Write-Host '[3/5] Stopping existing kite process if running...'
$running = Get-Process -Name 'kite' -ErrorAction SilentlyContinue
if ($running) {
    $running | Stop-Process -Force
    $running | Wait-Process -Timeout 5 -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 300
}

Write-Host "[4/5] Installing to $exeDst ..."
New-Item -ItemType Directory -Path $installDir -Force | Out-Null
Copy-Item -Path $exeSrc -Destination $exeDst -Force

if (-not (Test-Path $startMenuDir)) {
    New-Item -ItemType Directory -Path $startMenuDir -Force | Out-Null
}
$wsh = New-Object -ComObject WScript.Shell
$shortcut = $wsh.CreateShortcut($shortcutPath)
$shortcut.TargetPath = $exeDst
$shortcut.WorkingDirectory = $installDir
$shortcut.IconLocation = "$exeDst,0"
$shortcut.Description = 'Kite'
$shortcut.Save()

$runValue = "`"$exeDst`""
if (-not (Test-Path $runKey)) {
    New-Item -Path $runKey -Force | Out-Null
}
Set-ItemProperty -Path $runKey -Name $runName -Value $runValue -Type String

Write-Host '[5/5] Starting installed kite.exe ...'
Start-Process -FilePath $exeDst -WorkingDirectory $installDir

Write-Host 'Done.'
Write-Host "  Executable : $exeDst"
Write-Host "  Shortcut   : $shortcutPath"
Write-Host "  AutoStart  : $runKey\$runName = $runValue"
