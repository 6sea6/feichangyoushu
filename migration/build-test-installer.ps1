param(
    [Parameter(Mandatory)][string]$OutputDirectory,
    [string]$InstallDirectory,
    [string]$MinGWBin,
    [switch]$Offline
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'installer-payload.ps1')
. (Join-Path $PSScriptRoot 'gnu-workspace.ps1')
$project = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$output = [IO.Path]::GetFullPath($OutputDirectory)
if (-not [IO.Path]::IsPathRooted($OutputDirectory) -or (Test-Path -LiteralPath $output)) {
    throw 'Use an absolute new output directory for this prototype installer.'
}
if ([string]::IsNullOrWhiteSpace($InstallDirectory)) {
    $InstallDirectory = Join-Path $project 'qa\test-install-target'
}
if (-not [IO.Path]::IsPathRooted($InstallDirectory)) {
    throw 'InstallDirectory must be an absolute path.'
}
$installRoot = [IO.Path]::GetFullPath($InstallDirectory)
$resolvedMinGW = Resolve-MinGWBin -MinGWBin $MinGWBin
$saved = @{}
foreach ($name in @('PATH','CARGO_TARGET_DIR','RUSTUP_TOOLCHAIN','TAURI_CONFIG')) {
    $saved[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
}
$target = Join-Path $project '.build\cargo-gnu'
$tools = Join-Path $project '.build\installer-tools'
$cli = Join-Path $tools 'cli-v2.10.1\cargo-tauri.exe'
$expectedWebview = '1c401b327fbc7bb9731b4e350a2194f083cbc3ede46508d52e1cae6610a39bea'
$loader = Join-Path $project 'crates\desktop\resources\webview2-loader\WebView2Loader.dll'
$expectedLoader = '8427b1fc58ec707813e5c0a51eb5d69397bb333250a7b891be4d3b123f1e0f1c'
$started = [DateTime]::UtcNow
[IO.Directory]::CreateDirectory($output) | Out-Null
try {
Invoke-GnuWorkspace -ProjectRoot $project -MinGWBin $resolvedMinGW -Action {
    Push-Location $project
    try {
        $env:PATH = $resolvedMinGW + ';' + $env:PATH
        $env:CARGO_TARGET_DIR = $target
        $env:RUSTUP_TOOLCHAIN = '1.94.0-x86_64-pc-windows-gnu'
        $configPath = Join-Path $project 'crates\desktop\tauri.test.conf.json'
        $env:TAURI_CONFIG = Get-Content -LiteralPath $configPath -Raw -Encoding UTF8
        $config = $env:TAURI_CONFIG | ConvertFrom-Json
        if ($config.identifier -ne 'cn.feichang.mathbank.test' -or
            $config.mainBinaryName -ne 'feichang-math-test-install' -or
            $config.bundle.windows.webviewInstallMode.type -ne 'offlineInstaller') {
            throw 'Refusing a non-isolated or non-offline-installer configuration.'
        }
        & (Join-Path $PSScriptRoot 'preflight.ps1') -Toolchain gnu -MinGWBin $resolvedMinGW
        if ((Get-FileHash -LiteralPath $loader).Hash.ToLowerInvariant() -ne $expectedLoader) {
            throw 'Pinned GNU WebView2Loader resource changed.'
        }
        & (Join-Path $PSScriptRoot 'build-frontend.ps1') -Offline:$Offline 2>&1 |
            Tee-Object -FilePath (Join-Path $output 'frontend-build.log')
        & (Join-Path $PSScriptRoot 'fetch-webview2.ps1')
        & (Join-Path $PSScriptRoot 'vendor\build-tools\prepare-tools.ps1') -VerifyWebviewRedirect |
            Set-Content -LiteralPath (Join-Path $output 'tool-inputs.json') -Encoding utf8
        if ((Get-FileHash -LiteralPath $cli).Hash.ToLowerInvariant() -ne '81b408cd5e29a1770e6d35aa42dfa926e53c1c9d358c0d67e18875854dca1a87') {
            throw 'Pinned Tauri CLI changed.'
        }
        $sourceCache = Join-Path $tools '.tauri'
        $destinationCache = Join-Path $target '.tauri'
        foreach ($file in Get-ChildItem -LiteralPath $sourceCache -File -Recurse) {
            $relative = $file.FullName.Substring($sourceCache.Length).TrimStart('\')
            $destination = Join-Path $destinationCache $relative
            [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($destination)) | Out-Null
            if (Test-Path -LiteralPath $destination) {
                if ((Get-FileHash -LiteralPath $file.FullName).Hash -ne (Get-FileHash -LiteralPath $destination).Hash) {
                    throw ('Existing tool cache differs: ' + $relative)
                }
            } else {
                [IO.File]::Copy($file.FullName, $destination, $false)
            }
        }
        Ensure-CargoLockedCache -Toolchain $env:RUSTUP_TOOLCHAIN -Offline:$Offline
        & rustup.exe run $env:RUSTUP_TOOLCHAIN cargo build -p math-bank-desktop --bin feichang-math --features test-install,custom-protocol --release --locked --offline 2>&1 |
            Tee-Object -FilePath (Join-Path $output 'cargo-build.log')
    if ($LASTEXITCODE -ne 0) { throw 'Test-channel application build failed.' }
    if ((Get-FileHash -LiteralPath $loader).Hash.ToLowerInvariant() -ne $expectedLoader) {
        throw 'Pinned GNU WebView2Loader changed.'
    }
    $compiledExecutable = Join-Path $target 'release\feichang-math.exe'
    $testExecutable = Join-Path $target 'release\feichang-math-test-install.exe'
    [IO.File]::Copy($compiledExecutable, $testExecutable, $true)
    if ((Get-FileHash -LiteralPath $compiledExecutable).Hash -ne (Get-FileHash -LiteralPath $testExecutable).Hash) {
        throw 'Test mainBinaryName copy changed executable bytes.'
    }
    Push-Location (Join-Path $project 'crates\desktop')
    try {
        $nsisTree = [IO.Path]::GetFullPath((Join-Path $target 'release\nsis'))
        if (-not $nsisTree.StartsWith($target.TrimEnd('\') + '\',[StringComparison]::OrdinalIgnoreCase)) {
            throw 'NSIS staging cleanup would escape the explicit Cargo target directory.'
        }
        & $cli tauri bundle --config $configPath --features test-install,custom-protocol --bundles nsis --ci --no-sign 2>&1 |
            Tee-Object -FilePath (Join-Path $output 'bundle.log')
        if ($LASTEXITCODE -ne 0) { throw 'Tauri NSIS bundling failed.' }
    } finally { Pop-Location }
    $scripts = @(Get-ChildItem -LiteralPath (Join-Path $target 'release\nsis') -Filter installer.nsi -Recurse)
    if ($scripts.Count -ne 1) { throw 'Expected exactly one generated NSIS script.' }
    $script = Get-Content -LiteralPath $scripts[0].FullName -Raw -Encoding UTF8
    $match = [regex]::Match($script, '(?m)^!define WEBVIEW2INSTALLERPATH "([^"]+)"')
    if (-not $match.Success) { throw 'No pinned offline Runtime reference in generated installer.' }
    $runtimeFile = [IO.Path]::GetFullPath($match.Groups[1].Value)
    $expectedRuntimePath = Join-Path $destinationCache 'x64\f699d81e-69ce-4b09-aa07-23ff2713045b\MicrosoftEdgeWebView2RuntimeInstallerX64.exe'
    if ($runtimeFile -ne $expectedRuntimePath -or
        (Get-FileHash -LiteralPath $runtimeFile).Hash.ToLowerInvariant() -ne $expectedWebview) {
        throw 'Bundler selected an unrecorded Runtime payload. Do not install this output.'
    }
    $main = [regex]::Match($script, '(?m)^!define MAINBINARYSRCPATH "([^"]+)"')
    $executable = Join-Path $target 'release\feichang-math-test-install.exe'
    if (-not $main.Success -or [IO.Path]::GetFullPath($main.Groups[1].Value) -ne $executable) {
        throw 'Bundler selected the wrong main binary.'
    }
    $loaderInstruction = 'File /a "/oname=WebView2Loader.dll" "' + $loader + '"'
    if (-not $script.Contains($loaderInstruction) -or
        -not $script.Contains('Delete "$INSTDIR\WebView2Loader.dll"') -or
        (Get-FileHash -LiteralPath $loader).Hash.ToLowerInvariant() -ne $expectedLoader) {
        throw 'The installer must include the pinned GNU loader in the application root.'
    }
    $resources = @()
    foreach ($entry in $config.bundle.resources.PSObject.Properties) {
        $source = if ([IO.Path]::IsPathRooted($entry.Name)) { [IO.Path]::GetFullPath($entry.Name) } else { [IO.Path]::GetFullPath((Join-Path (Join-Path $project 'crates\desktop') $entry.Name)) }
        $destination = $entry.Value.Replace('/', '\')
        if (Test-Path -LiteralPath $source -PathType Container) {
            foreach ($file in Get-ChildItem -LiteralPath $source -File -Recurse) {
                $relative = $file.FullName.Substring($source.TrimEnd('\').Length).TrimStart('\')
                $resources += [ordered]@{path=(Join-Path $destination $relative);bytes=$file.Length;sha256=(Get-FileHash -LiteralPath $file.FullName).Hash.ToLowerInvariant()}
            }
        } else {
            $resources += [ordered]@{path=$destination;bytes=(Get-Item -LiteralPath $source).Length;sha256=(Get-FileHash -LiteralPath $source).Hash.ToLowerInvariant()}
        }
    }
    $installers = @(Get-ChildItem -LiteralPath (Join-Path $target 'release\bundle\nsis') -Filter '*.exe' |
        Where-Object { $_.LastWriteTimeUtc -ge $started -and $_.Name -like '*测试版*' })
    if ($installers.Count -ne 1) { throw 'Expected one freshly generated test installer.' }
    $installer = $installers[0]
    $published = Join-Path $output 'feichang-math-prototype-x64-setup.exe'
    [IO.File]::Copy($installer.FullName, $published, $false)
    Copy-Item -LiteralPath $scripts[0].FullName -Destination (Join-Path $output 'generated-installer.nsi')
    $payload = Get-NsisPayloadIdentity $executable
    [ordered]@{
        status = 'built-test-installer-only'
        features = @('test-install','custom-protocol')
        cargo_binary = 'feichang-math'
        installed_binary = 'feichang-math-test-install.exe'
        app_identifier = $config.identifier
        permitted_install_directory = $installRoot
        executable = $executable
        executable_sha256 = (Get-FileHash -LiteralPath $executable).Hash.ToLowerInvariant()
        source_executable_sha256 = $payload.source_executable_sha256
        nsis_payload_sha256 = $payload.nsis_payload_sha256
        payload_identity = $payload
        installer = $published
        installer_bytes = (Get-Item -LiteralPath $published).Length
        installer_sha256 = (Get-FileHash -LiteralPath $published).Hash.ToLowerInvariant()
        offline_runtime_sha256 = $expectedWebview
        webview2_loader_sha256 = $expectedLoader
        resource_payload = $resources
        generated_script_sha256 = (Get-FileHash -LiteralPath $scripts[0].FullName).Hash.ToLowerInvariant()
        complete_business_release = $false
        completely_offline_build = $false
        signing = 'unsigned local prototype'
    } | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $output 'build-result.json') -Encoding utf8
    } finally {
        Pop-Location
    }
}
} finally {
    foreach ($name in $saved.Keys) { [Environment]::SetEnvironmentVariable($name, $saved[$name], 'Process') }
}
