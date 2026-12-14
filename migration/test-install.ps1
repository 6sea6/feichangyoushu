param(
    [Parameter(Mandatory)][string]$BuildResult,
    [Parameter(Mandatory)][string]$ReportDirectory,
    [string]$InstallDirectory,
    [switch]$KeepRunning,
    [switch]$ResumeInstalled
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'test-data-snapshot.ps1')
$reportRoot = [IO.Path]::GetFullPath($ReportDirectory)
if (-not [IO.Path]::IsPathRooted($ReportDirectory) -or (Test-Path -LiteralPath $reportRoot)) { throw 'Use a new absolute report directory.' }
$build = Get-Content -LiteralPath $BuildResult -Raw | ConvertFrom-Json
$targetRaw = if (-not [string]::IsNullOrWhiteSpace($InstallDirectory)) { $InstallDirectory } else { [string]$build.permitted_install_directory }
if ([string]::IsNullOrWhiteSpace($targetRaw) -or -not [IO.Path]::IsPathRooted($targetRaw)) { throw 'Install directory must be an absolute path.' }
$target = [IO.Path]::GetFullPath($targetRaw)
if ($build.status -ne 'built-test-installer-only' -or $build.app_identifier -ne 'cn.feichang.mathbank.test' -or
    $build.permitted_install_directory -ne $target) { throw 'Not the isolated local test installer.' }
if ((Get-FileHash -LiteralPath $build.installer).Hash.ToLowerInvariant() -ne $build.installer_sha256) { throw 'Installer SHA256 mismatch.' }
# 自底向上校验目标安装目录及已存在父目录均非重解析点
$currentDir = $target
while ($currentDir) {
    if (Test-Path -LiteralPath $currentDir) {
        $item = Get-Item -LiteralPath $currentDir -Force
        if (-not $item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw ('Unsafe install directory: ' + $currentDir) }
    }
    $parentDir = [IO.Path]::GetDirectoryName($currentDir)
    if (-not $parentDir -or $parentDir -eq $currentDir) { break }
    $currentDir = $parentDir
}
[IO.Directory]::CreateDirectory($target) | Out-Null
if (-not $ResumeInstalled -and @(Get-ChildItem -LiteralPath $target -Force).Count -ne 0) { throw 'Initial test installation requires an empty directory.' }
$registry = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\斐常有数测试版'
if (-not $ResumeInstalled -and (Test-Path -LiteralPath $registry)) { throw 'A test application is already registered.' }
if (-not $build.nsis_payload_sha256) { throw 'Verified NSIS payload identity is required.' }
if (-not $build.webview2_loader_sha256 -or -not $build.resource_payload) { throw 'Pinned loader and resource inventory are required.' }
# 自动探测本机已安装的 WebView2 Runtime 版本
$runtimeCandidates = @()
foreach ($progRoot in @(${env:ProgramFiles(x86)}, $env:ProgramFiles)) {
    if ($progRoot) {
        $wvRoot = Join-Path $progRoot 'Microsoft\EdgeWebView\Application'
        if (Test-Path -LiteralPath $wvRoot -PathType Container) {
            $runtimeCandidates += Get-ChildItem -LiteralPath $wvRoot -Filter 'msedgewebview2.exe' -Recurse -ErrorAction SilentlyContinue
        }
    }
}
$runtime = ($runtimeCandidates | Sort-Object { $_.VersionInfo.FileVersion } -Descending | Select-Object -First 1).FullName
if (-not $runtime -or -not (Test-Path -LiteralPath $runtime -PathType Leaf)) { throw 'This local reuse test requires an installed WebView2 Runtime (msedgewebview2.exe); missing-Runtime installation needs a separate clean environment.' }
[IO.Directory]::CreateDirectory($reportRoot) | Out-Null
$executable = Join-Path $target 'feichang-math-test-install.exe'
$uninstaller = Join-Path $target 'uninstall.exe'
$desktop = Join-Path ([Environment]::GetFolderPath('Desktop')) '斐常有数测试版.lnk'
$startMenu = Join-Path ([Environment]::GetFolderPath('StartMenu')) 'Programs\斐常有数测试版.lnk'
function Wait-Child([Diagnostics.Process]$Process, [int]$Seconds) {
    if (-not $Process.WaitForExit($Seconds * 1000)) { $Process.Kill(); throw 'Test process timed out.' }
    if ($Process.ExitCode -ne 0) { throw ('Test process failed: ' + $Process.ExitCode) }
}
function Assert-InstalledPackage {
    if ((Get-FileHash -LiteralPath $executable).Hash.ToLowerInvariant() -ne $build.nsis_payload_sha256) { throw 'Installed executable differs from the verified NSIS payload.' }
    if ((Get-FileHash -LiteralPath (Join-Path $target 'WebView2Loader.dll')).Hash.ToLowerInvariant() -ne $build.webview2_loader_sha256) { throw 'Installed WebView2Loader is missing or changed.' }
    foreach ($resource in $build.resource_payload) {
        $path = [IO.Path]::GetFullPath((Join-Path $target $resource.path))
        if (-not $path.StartsWith($target + '\',[StringComparison]::OrdinalIgnoreCase) -or
            (Get-FileHash -LiteralPath $path).Hash.ToLowerInvariant() -ne $resource.sha256) { throw ('Installed resource differs: ' + $resource.path) }
    }
    if (-not (Test-Path -LiteralPath $uninstaller) -or -not (Test-Path -LiteralPath $registry)) { throw 'Uninstall entry missing.' }
    if ((Get-Content -LiteralPath (Join-Path $target 'TEST-INSTALLATION.txt') -TotalCount 1) -ne 'cn.feichang.mathbank.test') { throw 'Test marker missing.' }
    foreach ($shortcut in @($desktop,$startMenu)) { if (-not (Test-Path -LiteralPath $shortcut)) { throw ('Shortcut missing: ' + $shortcut) } }
}
function Install-TestPackage {
    $process = Start-Process -FilePath $build.installer -ArgumentList @('/S',('/D=' + $target)) -WindowStyle Hidden -PassThru
    Wait-Child $process 180
    Assert-InstalledPackage
}
function Invoke-InstalledSmoke([string]$Name) {
    if (@(Get-CimInstance Win32_Process -Filter "Name='feichang-math-test-install.exe'" | Where-Object { $_.ExecutablePath -eq $executable }).Count -ne 0) { throw 'Close the previous test instance before this smoke test.' }
    $report = Join-Path $reportRoot ($Name + '.json')
    $process = Start-Process -FilePath $executable -ArgumentList @('--test-install-smoke',('"' + $report + '"')) -WorkingDirectory $target -WindowStyle Normal -PassThru
    Wait-Child $process 60
    $result = Get-Content -LiteralPath $report -Raw | ConvertFrom-Json
    if ($result.status -ne 'succeeded' -or $result.identifier -ne 'cn.feichang.mathbank.test' -or
        $result.result.main.app.packaged_protocol -ne $true -or
        $result.paths.root -ne (Join-Path $target 'test-data') -or
        $result.result.main.page.total -ne 0 -or -not $result.main_window_visible) {
        throw 'Installed smoke did not validate the isolated empty visible window.'
    }
    return $result
}
if ($ResumeInstalled) { Assert-InstalledPackage } else { Install-TestPackage }
$firstSmoke = Invoke-InstalledSmoke 'first-start'
$primary = Start-Process -FilePath $executable -WorkingDirectory $target -WindowStyle Normal -PassThru
try {
    Start-Sleep -Seconds 3
    $secondary = Start-Process -FilePath $executable -WorkingDirectory $target -WindowStyle Normal -PassThru
    Wait-Child $secondary 15
    $instances = @(Get-CimInstance Win32_Process -Filter "Name='feichang-math-test-install.exe'" | Where-Object { $_.ExecutablePath -eq $executable })
    if ($instances.Count -ne 1 -or $instances[0].ProcessId -ne $primary.Id) { throw 'Repeated launch did not retain one test instance.' }
    $all = @(Get-CimInstance Win32_Process)
    $ids = New-Object 'Collections.Generic.HashSet[int]'
    [void]$ids.Add($primary.Id)
    do {
        $changed = $false
        foreach ($process in $all) { if ($ids.Contains([int]$process.ParentProcessId) -and $ids.Add([int]$process.ProcessId)) { $changed = $true } }
    } while ($changed)
    $members = @($all | Where-Object { $ids.Contains([int]$_.ProcessId) } | Select-Object ProcessId,ParentProcessId,Name,ExecutablePath,CommandLine)
    $listeners = @(netstat.exe -ano -p tcp | Where-Object { $_ -match 'LISTENING\s+(\d+)\s*$' -and $ids.Contains([int]$Matches[1]) })
    [ordered]@{scope='single finite installed-app sample, not a complete dependency or memory audit';processes=$members;tcp_listeners=$listeners} |
        ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $reportRoot 'installed-processes.json') -Encoding utf8
    if ($listeners.Count -ne 0 -or @($members | Where-Object { $_.Name -match '^(python\d*|pythonw|node|chrome|msedge|cmd|powershell|pwsh)\.exe$' }).Count -ne 0) { throw 'Unexpected external runtime, console, or local TCP listener in the installed-app sample.' }
} finally {
    $primary.Refresh()
    if (-not $primary.HasExited) { $primary.Kill(); $primary.WaitForExit() }
}
Start-Sleep -Seconds 2
$proof = Join-Path $target 'test-data\uninstall-preservation-proof.txt'
[IO.File]::WriteAllText($proof, 'Synthetic test data; retain this file during uninstall.', (New-Object Text.UTF8Encoding($false)))
$proofHash = (Get-FileHash -LiteralPath $proof).Hash
$database = Join-Path $target 'test-data\workspace\bank.sqlite3'
$databaseHash = (Get-FileHash -LiteralPath $database).Hash
$workspaceRoot = Join-Path $target 'test-data\workspace'
$workspaceFiles = @(Get-TestDataSnapshot $workspaceRoot)
$remove = Start-Process -FilePath $uninstaller -ArgumentList '/S' -WindowStyle Hidden -PassThru
Wait-Child $remove 120
$deadline = [DateTime]::UtcNow.AddSeconds(60)
while ((Test-Path -LiteralPath $executable) -or (Test-Path -LiteralPath $registry)) {
    if ([DateTime]::UtcNow -gt $deadline) { throw 'Uninstall did not remove test executable and registration.' }
    Start-Sleep -Milliseconds 250
}
if ((Get-FileHash -LiteralPath $proof).Hash -ne $proofHash -or (Get-FileHash -LiteralPath $database).Hash -ne $databaseHash) { throw 'Uninstall changed retained test data.' }
Assert-TestDataSnapshot $workspaceRoot $workspaceFiles
if ((Test-Path -LiteralPath $desktop) -or (Test-Path -LiteralPath $startMenu)) { throw 'Uninstall left test shortcuts.' }
Install-TestPackage
Assert-TestDataSnapshot $workspaceRoot $workspaceFiles
if ((Get-FileHash -LiteralPath $proof).Hash -ne $proofHash) { throw 'Reinstall overwrote retained test data.' }
$reinstalled = Invoke-InstalledSmoke 'reinstalled-start'
if ($reinstalled.source_revision -ne $firstSmoke.source_revision) { throw 'Reinstall changed application revision.' }
$shell = New-Object -ComObject WScript.Shell
$links = @($desktop,$startMenu) | ForEach-Object { $link=$shell.CreateShortcut($_); [ordered]@{path=$_;target=$link.TargetPath;arguments=$link.Arguments;working_directory=$link.WorkingDirectory} }
foreach ($link in $links) { if ($link.target -ne $executable) { throw 'Test shortcut target is wrong.' } }
$files = @(Get-ChildItem -LiteralPath $target -File -Recurse | Where-Object { -not $_.FullName.StartsWith((Join-Path $target 'test-data') + '\',[StringComparison]::OrdinalIgnoreCase) })
[ordered]@{
    status = 'passed-local-prototype-install-tests'
    source_revision = $firstSmoke.source_revision
    install_directory = $target
    executable = $executable
    startup_working_directory = $target
    installed_executable_sha256 = (Get-FileHash -LiteralPath $executable).Hash.ToLowerInvariant()
    webview2_loader_sha256 = $build.webview2_loader_sha256
    verified_resource_count = @($build.resource_payload).Count
    program_file_bytes = [long]($files | Measure-Object -Property Length -Sum).Sum
    reused_runtime = (Get-Item -LiteralPath $runtime).VersionInfo.FileVersion
    installer_bytes = $build.installer_bytes
    installer_sha256 = $build.installer_sha256
    single_instance = 'one test process after repeated launch'
    uninstall_preserved_database_main_file_sha256 = $databaseHash.ToLowerInvariant()
    uninstall_preserved_workspace_files = $workspaceFiles
    uninstall_preserved_synthetic_file_sha256 = $proofHash.ToLowerInvariant()
    reinstalled_empty_question_count = $reinstalled.result.main.page.total
    shortcuts = $links
    registration = Get-ItemProperty -LiteralPath $registry | Select-Object DisplayName,DisplayVersion,InstallLocation,UninstallString
    complete_business_release = $false
    clean_windows_offline_installation = 'not tested; existing Runtime reused; development tools present'
    visible_visual_review = 'not performed; computer-use kernel failed before initialization'
    shutdown_scope = 'smoke app exits itself; interactive repeat-launch instance forcibly stopped solely for uninstall preparation'
} | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $reportRoot 'installation-result.json') -Encoding utf8
if ($KeepRunning) { Start-Process -FilePath $desktop -WindowStyle Normal | Out-Null }
