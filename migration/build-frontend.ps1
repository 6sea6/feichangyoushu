param([switch]$Offline)
$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '..\frontend')
try {
    $installArguments = @('ci', '--ignore-scripts', '--no-audit', '--no-fund')
    if ($Offline) { $installArguments += '--offline' }
    & npm.cmd @installArguments
    if ($LASTEXITCODE -ne 0) { throw 'npm ci failed' }
    & npm.cmd run build
    if ($LASTEXITCODE -ne 0) { throw 'frontend build failed' }
} finally {
    Pop-Location
}
