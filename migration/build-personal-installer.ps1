param(
    [Parameter(Mandatory)][string]$OutputDirectory,
    [string]$TargetDirectory,
    [string]$MinGWBin = 'C:\mingw64\bin',
    [string]$SeedWorkspaceZip,
    [switch]$Candidate,
    [switch]$OfflineWebView2
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'installer-payload.ps1')
. (Join-Path $PSScriptRoot 'gnu-workspace.ps1')

function Normalize-DrivePath([string]$PathValue) {
    $full = [IO.Path]::GetFullPath($PathValue)
    if ($full -match '^[a-z]:') {
        return $full.Substring(0, 1).ToUpperInvariant() + $full.Substring(1)
    }
    return $full
}

function Update-ExplorerIconCache {
    param([Parameter(Mandatory)][string]$FilePath)
    if (-not ('Feichang.ShellIconRefresh' -as [type])) {
        Add-Type @"
using System;
using System.Runtime.InteropServices;
namespace Feichang {
    public static class ShellIconRefresh {
        [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
        public static extern void SHUpdateImageW(string pszHashItem, int iIndex, uint uFlags, int iImageIndex);
        [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
        public static extern void SHChangeNotify(int wEventId, uint uFlags, string dwItem1, IntPtr dwItem2);
        [DllImport("shell32.dll")]
        public static extern void SHChangeNotify(int wEventId, uint uFlags, IntPtr dwItem1, IntPtr dwItem2);
    }
}
"@
    }
    try {
        [Feichang.ShellIconRefresh]::SHUpdateImageW($FilePath, 0, 0, -1)
        [Feichang.ShellIconRefresh]::SHChangeNotify(0x00008000, 0x1003, [IntPtr]::Zero, [IntPtr](-1))
        [Feichang.ShellIconRefresh]::SHChangeNotify(0x00002000, 0x1005, $FilePath, [IntPtr]::Zero)
        [Feichang.ShellIconRefresh]::SHChangeNotify(0x08000000, 0x1000, [IntPtr]::Zero, [IntPtr]::Zero)
        $targetDir = Normalize-DrivePath ([IO.Path]::GetDirectoryName($FilePath))
        $shell = New-Object -ComObject Shell.Application
        foreach ($win in @($shell.Windows())) {
            try {
                if ($win.LocationURL -like 'file:*') {
                    $winDir = Normalize-DrivePath ([Uri]$win.LocationURL).LocalPath
                    if ($winDir -ieq $targetDir) { $win.Refresh() }
                }
            } catch {}
        }
    } catch {}
}

function Invoke-LoggedNative {
    param(
        [Parameter(Mandatory)][scriptblock]$Command,
        [Parameter(Mandatory)][string]$LogPath,
        [Parameter(Mandatory)][string]$FailureMessage
    )
    $prev = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    $global:LASTEXITCODE = 0
    try {
        & $Command 2>&1 | Tee-Object -FilePath $LogPath
        if ($LASTEXITCODE -ne 0) { throw $FailureMessage }
    } finally {
        $ErrorActionPreference = $prev
    }
}

$project = Normalize-DrivePath (Join-Path $PSScriptRoot '..')
if (-not $TargetDirectory) { $TargetDirectory = Join-Path $project '.build\cargo-gnu' }
if (-not [IO.Path]::IsPathRooted($OutputDirectory) -or (Test-Path -LiteralPath $OutputDirectory)) {
    throw '指定一个尚不存在的绝对输出目录。'
}
if (-not [IO.Path]::IsPathRooted($TargetDirectory)) { throw 'Cargo target 必须是绝对目录。' }
$gates = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'release-gates.json') -Raw -Encoding UTF8 | ConvertFrom-Json
$pending = @($gates.gates | Where-Object { $_.required -and $_.status -ne 'passed' })
if (-not $Candidate -and (-not $gates.release_enabled -or $pending.Count)) {
    throw ('发行验收未完成；可用 -Candidate 生成明确标记的待验收安装包。剩余：' + ($pending.id -join ', '))
}
$output = Normalize-DrivePath $OutputDirectory
$target = Normalize-DrivePath $TargetDirectory
$toolRoot = Join-Path $project '.build\installer-tools'
$cli = Join-Path $toolRoot 'cli-v2.10.1\cargo-tauri.exe'
$runtimeHash = '00e9d4b9a1fc262393234092f4aa5ec565479caed2801d2df01634a7429674eb'
$loader = Join-Path $project 'crates\desktop\resources\webview2-loader\WebView2Loader.dll'
$loaderHash = '8427b1fc58ec707813e5c0a51eb5d69397bb333250a7b891be4d3b123f1e0f1c'
[IO.Directory]::CreateDirectory($output) | Out-Null
$started = [DateTime]::UtcNow
Invoke-GnuWorkspace -ProjectRoot $project -Action {
    Push-Location $project
    try {
        $env:PATH = $MinGWBin + ';' + $env:PATH
        $env:CARGO_TARGET_DIR = $target
        $env:RUSTUP_TOOLCHAIN = '1.94.0-x86_64-pc-windows-gnu'
        $configPath = Join-Path $project 'crates\desktop\tauri.personal.conf.json'
        $configRaw = Get-Content -LiteralPath $configPath -Raw -Encoding UTF8
        $config = $configRaw | ConvertFrom-Json
        if ($config.identifier -ne 'cn.feichang.mathbank' -or $config.mainBinaryName -ne 'feichang-math') {
            throw '个人版应用身份或主程序名称配置无效。'
        }
        if ($SeedWorkspaceZip) {
            $seedFull = Normalize-DrivePath $SeedWorkspaceZip
            if (-not (Test-Path -LiteralPath $seedFull -PathType Leaf)) {
                throw "指定的内置题库种子包不存在：$seedFull"
            }
            $seedItem = Get-Item -LiteralPath $seedFull -Force
            if ($seedItem.PSIsContainer -or ($seedItem.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
                throw "内置题库种子包必须是普通文件（不允许重解析点）：$seedFull"
            }
            Add-Type -AssemblyName System.IO.Compression.FileSystem
            $seedZipHandle = [IO.Compression.ZipFile]::OpenRead($seedFull)
            try {
                $hasDb = $false
                foreach ($entry in $seedZipHandle.Entries) {
                    $entryName = $entry.FullName
                    if ($entryName.EndsWith('/')) {
                        if ($entryName -ne 'assets/' -and $entryName -ne 'originals/') {
                            throw "内置题库种子包包含未授权目录条目：$entryName（请使用 build_workspace_seed 生成，而非 workspace backup）"
                        }
                        continue
                    }
                    if ($entryName -eq 'bank.sqlite3') { $hasDb = $true; continue }
                    if ($entryName -cmatch '^assets/[0-9a-f]{64}\.(png|jpg|gif|webp|svg)$') { continue }
                    if ($entryName -cmatch '^originals/[0-9a-f]{64}\.pdf\.gz$') { continue }
                    throw "内置题库种子包包含未授权条目：$entryName（请使用 build_workspace_seed 生成，而非 workspace backup）"
                }
                if (-not $hasDb) { throw "内置题库种子包缺少 bank.sqlite3：$seedFull" }
            } finally { $seedZipHandle.Dispose() }
            $desktopDir = (Normalize-DrivePath (Join-Path $project 'crates\desktop')).TrimEnd('\') + '\'
            $relativeUri = ([Uri]$desktopDir).MakeRelativeUri([Uri]$seedFull)
            $seedSource = if ($relativeUri.IsAbsoluteUri) { $seedFull } else { [Uri]::UnescapeDataString($relativeUri.ToString()).Replace('\', '/') }
            $config.bundle.resources | Add-Member -NotePropertyName $seedSource -NotePropertyValue 'resources/seed-workspace.zip' -Force
            $config.bundle.windows.nsis | Add-Member -NotePropertyName 'compression' -NotePropertyValue 'zlib' -Force
        }
        if ($OfflineWebView2) {
            $config.bundle.windows.webviewInstallMode = [pscustomobject]@{ type = 'offlineInstaller'; silent = $true }
        } else {
            if ($config.bundle.windows.webviewInstallMode.type -ne 'downloadBootstrapper') {
                throw '个人版默认安装包必须使用 downloadBootstrapper 模式（如需离线 Runtime 请传入 -OfflineWebView2）。'
            }
        }
        if ($OfflineWebView2 -or $SeedWorkspaceZip) {
            $effectiveJson = $config | ConvertTo-Json -Depth 10
            $effectiveConfigPath = Join-Path $output 'tauri.personal.effective.conf.json'
            $effectiveJson | Set-Content -LiteralPath $effectiveConfigPath -Encoding utf8
            $env:TAURI_CONFIG = $effectiveJson
        } else {
            $effectiveConfigPath = $configPath
            $env:TAURI_CONFIG = $configRaw
        }
        & (Join-Path $PSScriptRoot 'preflight.ps1') -Toolchain gnu
        Invoke-LoggedNative -LogPath (Join-Path $output 'frontend-build.log') -FailureMessage '前端构建失败。' -Command {
            & (Join-Path $PSScriptRoot 'build-frontend.ps1') -Offline
        }
        if ($OfflineWebView2) {
            & (Join-Path $PSScriptRoot 'fetch-webview2.ps1')
            & (Join-Path $PSScriptRoot 'vendor\build-tools\prepare-tools.ps1') |
                Set-Content -LiteralPath (Join-Path $output 'tool-inputs.json') -Encoding utf8
        }
        if ((Get-FileHash -LiteralPath $cli).Hash.ToLowerInvariant() -ne '81b408cd5e29a1770e6d35aa42dfa926e53c1c9d358c0d67e18875854dca1a87' -or
            (Get-FileHash -LiteralPath $loader).Hash.ToLowerInvariant() -ne $loaderHash) { throw '锁定的 CLI 或 GNU WebView2Loader 已改变。' }
        $sourceCache = Join-Path $toolRoot '.tauri'
        $cache = Join-Path $target '.tauri'
        foreach ($file in Get-ChildItem -LiteralPath $sourceCache -File -Recurse) {
            $relative = $file.FullName.Substring($sourceCache.Length).TrimStart('\')
            if (-not $OfflineWebView2 -and $relative.StartsWith('x64\', [StringComparison]::OrdinalIgnoreCase)) { continue }
            $destination = Join-Path $cache $relative
            [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($destination)) | Out-Null
            if (Test-Path -LiteralPath $destination) {
                if ((Get-FileHash -LiteralPath $destination).Hash -ne (Get-FileHash -LiteralPath $file.FullName).Hash) { throw "构建缓存不匹配：$relative" }
            } else { [IO.File]::Copy($file.FullName, $destination, $false) }
        }
        Invoke-LoggedNative -LogPath (Join-Path $output 'cargo-build.log') -FailureMessage '个人版 Release 构建失败。' -Command {
            & rustup.exe run $env:RUSTUP_TOOLCHAIN cargo build -p math-bank-desktop --bin feichang-math --features custom-protocol --release --locked --offline
        }
        Push-Location (Join-Path $project 'crates\desktop')
        try {
            Invoke-LoggedNative -LogPath (Join-Path $output 'bundle.log') -FailureMessage '个人版 NSIS 打包失败。' -Command {
                & $cli tauri bundle --config $effectiveConfigPath --features custom-protocol --bundles nsis --ci --no-sign
            }
        } finally { Pop-Location }
        $scripts = @(Get-ChildItem -LiteralPath (Join-Path $target 'release\nsis') -Filter installer.nsi -Recurse |
            Where-Object { $_.LastWriteTimeUtc -ge $started })
        if ($scripts.Count -ne 1) { throw '必须生成一份新 NSIS 脚本。' }
        $script = Get-Content -LiteralPath $scripts[0].FullName -Raw -Encoding UTF8
        $runtime = [regex]::Match($script, '(?m)^!define WEBVIEW2INSTALLERPATH "([^"]+)"')
        $exe = Join-Path $target 'release\feichang-math.exe'
        $main = [regex]::Match($script, '(?m)^!define MAINBINARYSRCPATH "([^"]+)"')
        if (-not $main.Success -or $main.Groups[1].Value -ne $exe -or
            -not $script.Contains('File /a "/oname=WebView2Loader.dll" "' + $loader + '"') -or
            -not $script.Contains('RequestExecutionLevel user') -or
            -not $script.Contains('StrCpy $INSTDIR "$LOCALAPPDATA\Programs\${PRODUCTNAME}"')) {
            throw '安装包选用了错误的程序、Loader、权限或默认目录。'
        }
        $expectedIcon = Join-Path $project 'crates\desktop\icons\icon.ico'
        $iconDef = [regex]::Match($script, '(?m)^!define INSTALLERICON "([^"]+)"')
        if (-not $iconDef.Success -or $iconDef.Groups[1].Value -ne $expectedIcon -or
            -not $script.Contains('!define MUI_UNICON "${INSTALLERICON}"')) {
            throw '安装包未正确配置应用图标（INSTALLERICON / MUI_UNICON）。'
        }
        if ($OfflineWebView2) {
            $runtimePath = Join-Path $cache 'x64\43207df9-e138-4c66-b6d4-73b5f82d6702\MicrosoftEdgeWebView2RuntimeInstallerX64.exe'
            if (-not $script.Contains('!define INSTALLWEBVIEW2MODE "offlineInstaller"') -or
                -not $runtime.Success -or $runtime.Groups[1].Value -ne $runtimePath -or
                (Get-FileHash -LiteralPath $runtimePath).Hash.ToLowerInvariant() -ne $runtimeHash) {
                throw '离线安装包未正确嵌入锁定的 WebView2 Runtime。'
            }
        } else {
            if (-not ($script -match '(?m)^!define INSTALLWEBVIEW2MODE "downloadBootstrapper"') -or $runtime.Success) {
                throw '安装包未使用 downloadBootstrapper 模式或仍嵌入了离线 Runtime。'
            }
        }
        if ($SeedWorkspaceZip -and -not $script.Contains('seed-workspace.zip')) {
            throw '安装包未嵌入指定的内置题库种子包（seed-workspace.zip）。'
        }
        $installers = @(Get-ChildItem -LiteralPath (Join-Path $target 'release\bundle\nsis') -Filter '*.exe' |
            Where-Object { $_.LastWriteTimeUtc -ge $started -and $_.Name -notlike '*测试版*' })
        if ($installers.Count -ne 1) { throw '必须生成一份个人版安装包。' }
        $name = if ($Candidate) { 'feichang-math-personal-x64-candidate-setup.exe' } else { 'feichang-math-personal-x64-setup.exe' }
        $published = Join-Path $output $name
        [IO.File]::Copy($installers[0].FullName, $published, $false)
        Update-ExplorerIconCache -FilePath $published
        Copy-Item -LiteralPath $scripts[0].FullName -Destination (Join-Path $output 'generated-installer.nsi')
        $resources = @()
        foreach ($entry in $config.bundle.resources.PSObject.Properties) {
            $source = if ([IO.Path]::IsPathRooted($entry.Name)) { $entry.Name } else { Join-Path (Join-Path $project 'crates\desktop') $entry.Name }
            $files = if (Test-Path -LiteralPath $source -PathType Container) { @(Get-ChildItem -LiteralPath $source -File -Recurse) } else { @(Get-Item -LiteralPath $source) }
            foreach ($file in $files) {
                $relative = if ($files.Count -eq 1 -and -not (Test-Path -LiteralPath $source -PathType Container)) { $entry.Value } else {
                    Join-Path $entry.Value ($file.FullName.Substring([IO.Path]::GetFullPath($source).TrimEnd('\').Length).TrimStart('\'))
                }
                $resources += [ordered]@{path=$relative;bytes=$file.Length;sha256=(Get-FileHash -LiteralPath $file.FullName).Hash.ToLowerInvariant()}
            }
        }
        [ordered]@{
            status=$(if ($Candidate) {'built-personal-candidate-awaiting-acceptance'} else {'built-personal-release'})
            toolchain=$env:RUSTUP_TOOLCHAIN;features=@('custom-protocol');app_identifier=$config.identifier
            default_program_directory='%LOCALAPPDATA%\Programs\斐常有数';user_directory='$INSTDIR\data'
            empty_initial_workspace=(-not [bool]$SeedWorkspaceZip);uninstall_keeps_workspace=$true
            installer=$published;installer_bytes=(Get-Item -LiteralPath $published).Length
            installer_sha256=(Get-FileHash -LiteralPath $published).Hash.ToLowerInvariant()
            payload_identity=(Get-NsisPayloadIdentity $exe);resource_payload=$resources
            webview2_mode=$(if ($OfflineWebView2) {'offlineInstaller'} else {'downloadBootstrapper'})
            offline_runtime_sha256=$(if ($OfflineWebView2) {$runtimeHash} else {$null});webview2_loader_sha256=$loaderHash
            completely_offline_build=$false;signing='unsigned personal build'
            pending_gates=@($pending.id)
        } | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $output 'build-result.json') -Encoding utf8
    } finally {
        Pop-Location
    }
}
