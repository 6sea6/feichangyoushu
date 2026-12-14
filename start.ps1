# Compatibility entry for the desktop application. -NoBrowser was used by the web launcher.
param([switch]$Build, [switch]$Check, [string]$SmokeOutput, [switch]$NoBrowser, [switch]$Offline, [string]$MinGWBin)
$ErrorActionPreference = 'Stop'
[void]$PSBoundParameters.Remove('NoBrowser')
& (Join-Path $PSScriptRoot 'migration/run-dev.ps1') @PSBoundParameters
