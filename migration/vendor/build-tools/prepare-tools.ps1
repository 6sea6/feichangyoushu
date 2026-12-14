param(
    [string]$ToolRoot,
    [switch]$VerifyWebviewRedirect,
    [switch]$SkipWebView2
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
Add-Type -AssemblyName System.IO.Compression.FileSystem
Add-Type -AssemblyName System.Net.Http

function Get-Sha256([string]$Path) {
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

function Assert-Directory([string]$Path) {
    $full = [IO.Path]::GetFullPath($Path)
    $current = $full
    while ($current) {
        if (Test-Path -LiteralPath $current) {
            $item = Get-Item -LiteralPath $current -Force
            if (-not $item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
                throw "Unsafe tool directory: $current"
            }
        }
        $parent = [IO.Path]::GetDirectoryName($current)
        if ($parent -eq $current) { break }
        $current = $parent
    }
    [IO.Directory]::CreateDirectory($full) | Out-Null
}

function Assert-Input([string]$Path, [string]$Hash, [long]$Length) {
    $item = Get-Item -LiteralPath $Path -Force
    if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        $item.Length -ne $Length -or (Get-Sha256 $Path) -ne $Hash) {
        throw "Pinned build input mismatch: $Path"
    }
}

function Copy-Pinned([string]$Source, [string]$Target) {
    Assert-Directory ([IO.Path]::GetDirectoryName($Target))
    if (Test-Path -LiteralPath $Target) {
        Assert-Input $Target (Get-Sha256 $Source) (Get-Item -LiteralPath $Source).Length
    } else {
        [IO.File]::Copy($Source, $Target, $false)
    }
}

function Expand-Pinned([string]$Source, [string]$Target, [string]$Prefix) {
    Assert-Directory $Target
    $rootPrefix = [IO.Path]::GetFullPath($Target).TrimEnd('\') + '\'
    $archive = [IO.Compression.ZipFile]::OpenRead($Source)
    try {
        foreach ($entry in $archive.Entries) {
            if (-not $entry.FullName.StartsWith($Prefix, [StringComparison]::Ordinal)) {
                throw "Unexpected archive prefix: $($entry.FullName)"
            }
            $relative = $entry.FullName.Substring($Prefix.Length).Replace('/', '\')
            if (-not $relative) { continue }
            $destination = [IO.Path]::GetFullPath((Join-Path $Target $relative))
            if (-not $destination.StartsWith($rootPrefix, [StringComparison]::OrdinalIgnoreCase)) {
                throw "Tool archive path escapes output: $relative"
            }
            if ($entry.FullName.EndsWith('/')) {
                Assert-Directory $destination
                continue
            }
            Assert-Directory ([IO.Path]::GetDirectoryName($destination))
            $stream = $entry.Open()
            try {
                if (Test-Path -LiteralPath $destination) {
                    $algorithm = [Security.Cryptography.SHA256]::Create()
                    try {
                        $expected = [BitConverter]::ToString($algorithm.ComputeHash($stream)).Replace('-', '').ToLowerInvariant()
                    } finally { $algorithm.Dispose() }
                    Assert-Input $destination $expected $entry.Length
                } else {
                    $output = [IO.File]::Open($destination, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::None)
                    try { $stream.CopyTo($output) } finally { $output.Dispose() }
                    if ((Get-Item -LiteralPath $destination).Length -ne $entry.Length) {
                        throw "Incomplete tool extraction: $destination"
                    }
                }
            } finally { $stream.Dispose() }
        }
    } finally { $archive.Dispose() }
}

$projectToolRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..\..\.build\installer-tools'))
if (-not $ToolRoot) { $ToolRoot = $projectToolRoot }
$toolRootFull = [IO.Path]::GetFullPath($ToolRoot)
if (-not [IO.Path]::IsPathRooted($ToolRoot) -or $toolRootFull.TrimEnd('\') -ne $projectToolRoot.TrimEnd('\')) {
    throw 'Tool preparation only writes the current project .build\installer-tools directory.'
}
Assert-Directory $toolRootFull
$cliZip = Join-Path $PSScriptRoot 'cargo-tauri-x86_64-pc-windows-msvc.zip'
$nsisZip = Join-Path $PSScriptRoot 'nsis-3.11.zip'
$plugin = Join-Path $PSScriptRoot 'nsis_tauri_utils.dll'
$webviewRoot = Join-Path ([IO.Path]::GetDirectoryName($PSScriptRoot)) 'webview2'
$webview = Join-Path $webviewRoot 'MicrosoftEdgeWebView2RuntimeInstallerX64.exe'
Assert-Input $cliZip '50a3ed1c43f75ea3b6e7233a52d8a7c994cfffd98d8545ff397db8b464338d9c' 7443301
Assert-Input $nsisZip 'c7d27f780ddb6cffb4730138cd1591e841f4b7edb155856901cdf5f214394fa1' 2361546
Assert-Input $plugin '5ba143b5db4a87d32d6e7802e033330aae56cbceabe0d1e3ba41948385ad4709' 34304
if ($SkipWebView2 -and $VerifyWebviewRedirect) {
    throw 'Cannot combine -SkipWebView2 with -VerifyWebviewRedirect.'
}
if (-not $SkipWebView2) {
    Assert-Input $webview '1c401b327fbc7bb9731b4e350a2194f083cbc3ede46508d52e1cae6610a39bea' 214884560
}
$expectedUrl = 'https://msedge.sf.dl.delivery.mp.microsoft.com/filestreamingservice/files/f699d81e-69ce-4b09-aa07-23ff2713045b/MicrosoftEdgeWebView2RuntimeInstallerX64.exe'
$resolvedUrl = $null
if (-not $SkipWebView2 -and $VerifyWebviewRedirect) {
    $client = New-Object Net.Http.HttpClient
    $request = New-Object Net.Http.HttpRequestMessage([Net.Http.HttpMethod]::Head, 'https://go.microsoft.com/fwlink/?linkid=2124701')
    try {
        $response = $client.SendAsync($request).GetAwaiter().GetResult()
        try {
            $response.EnsureSuccessStatusCode() | Out-Null
            $resolvedUrl = $response.RequestMessage.RequestUri.AbsoluteUri
            if ($resolvedUrl -ne $expectedUrl) {
                throw "Rolling WebView2 URL changed. Refusing unrecorded input: $resolvedUrl"
            }
        } finally { $response.Dispose() }
    } finally { $request.Dispose(); $client.Dispose() }
}
$cliRoot = Join-Path $toolRootFull 'cli-v2.10.1'
$cacheRoot = Join-Path $toolRootFull '.tauri'
$nsisRoot = Join-Path $cacheRoot 'NSIS'
Expand-Pinned $cliZip $cliRoot ''
Expand-Pinned $nsisZip $nsisRoot 'nsis-3.11/'
Copy-Pinned $plugin (Join-Path $nsisRoot 'Plugins\x86-unicode\additional\nsis_tauri_utils.dll')
$webviewTarget = $null
if (-not $SkipWebView2) {
    $webviewTarget = Join-Path $cacheRoot 'x64\f699d81e-69ce-4b09-aa07-23ff2713045b\MicrosoftEdgeWebView2RuntimeInstallerX64.exe'
    Copy-Pinned $webview $webviewTarget
}
[pscustomobject]@{
    cli = Join-Path $cliRoot 'cargo-tauri.exe'
    cache_prepared_at = $cacheRoot
    cli_expected_cache = 'cargo metadata target_directory/.tauri when bundle.useLocalToolsDir=true; otherwise %LOCALAPPDATA%/tauri'
    webview2_installer = $webviewTarget
    webview2_sha256 = if ($webviewTarget) { Get-Sha256 $webviewTarget } else { $null }
    checked_rolling_url = $resolvedUrl
    offline_tool_preparation = (-not $VerifyWebviewRedirect -and -not $SkipWebView2)
    cli_offline_installer_still_requires_head = $true
    system_tools_installed = $false
} | ConvertTo-Json -Depth 4
