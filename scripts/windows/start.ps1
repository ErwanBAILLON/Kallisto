# Starts Kallisto: the supervisor (which starts and restarts the seven
# services) and the sprite. Safe to run twice: it does nothing if she is up.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$bin = Join-Path $root 'bin'
if (-not (Test-Path (Join-Path $bin 'kallisto.exe'))) { $bin = Join-Path $root 'target\release' }

if (Get-Process -Name 'kallisto' -ErrorAction SilentlyContinue) {
    Write-Host 'Kallisto is already running.'
    exit 0
}
Start-Process -FilePath (Join-Path $bin 'kallisto.exe') -WorkingDirectory $bin -WindowStyle Hidden
$body = Join-Path $bin 'kallisto-body.exe'
if (Test-Path $body) { Start-Process -FilePath $body -WorkingDirectory $bin }
Write-Host 'Kallisto started. Acting is OFF unless KALLISTO_ACT=on; hands are dry-run unless KALLISTO_HANDS=live.'
