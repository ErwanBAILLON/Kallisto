# The panic button: creates the KILL file, so her hands refuse everything
# immediately (even mid-sentence), whatever else is running.
# Run with -Lift to give her hands back.
param([switch]$Lift)
$home_dir = if ($env:KALLISTO_HOME) { $env:KALLISTO_HOME } else { Join-Path $env:USERPROFILE '.kallisto' }
New-Item -ItemType Directory -Force -Path $home_dir | Out-Null
$kill = Join-Path $home_dir 'KILL'
if ($Lift) { Remove-Item -Force -ErrorAction SilentlyContinue $kill; Write-Host "Hands restored ($kill removed)." }
else { New-Item -ItemType File -Force -Path $kill | Out-Null; Write-Host "Hands cut ($kill created)." }
