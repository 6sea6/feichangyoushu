param([switch]$Build, [switch]$Check, [string]$SmokeOutput, [switch]$Offline, [string]$MinGWBin)
$ErrorActionPreference = 'Stop'
$project = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$runtime = Join-Path $project 'dev-runtime'
$executable = Join-Path $runtime 'feichang-math.exe'
$target = Join-Path $project '.build\cargo-gnu'
$splashExe = Join-Path $project '.build\feichang-splash.exe'
$splashStateFile = Join-Path $project '.build\splash-state.txt'
$backendStampFile = Join-Path $project '.build\dev-backend.stamp'
$frontendUrl = 'http://127.0.0.1:5173'
$viteEntry = Join-Path $project 'frontend\node_modules\vite\bin\vite.js'
$nodeCmd = Get-Command node.exe -ErrorAction SilentlyContinue
if (-not $nodeCmd) { throw '缺少 Node.js 20+（未找到 node.exe），请安装并加入 PATH 后重试。' }
$node = $nodeCmd.Source

. (Join-Path $PSScriptRoot 'development-server.ps1')

function Get-BackendInputStamp {
    param([string]$Root)
    $sha = [System.Security.Cryptography.SHA256]::Create()
    $sb = [System.Text.StringBuilder]::new(32768)
    $singleFiles = @(
        'Cargo.toml', 'Cargo.lock', 'content\knowledge-taxonomy.seed.json',
        'crates\core\Cargo.toml', 'crates\render\Cargo.toml', 'crates\desktop\Cargo.toml',
        'crates\desktop\build.rs', 'crates\desktop\tauri.conf.json', 'crates\desktop\tauri.test.conf.json',
        'crates\desktop\tauri.dev.conf.json', 'crates\desktop\tauri.personal.conf.json',
        'crates\desktop\capabilities\main.json',
        'migration\font-assets.json', 'migration\gnu-linker.rs', 'migration\gnu-workspace.ps1', 'migration\splash.rs'
    )
    foreach ($rel in $singleFiles) {
        $full = Join-Path $Root $rel
        if (Test-Path -LiteralPath $full -PathType Leaf) {
            $item = Get-Item -LiteralPath $full -Force
            [void]$sb.Append($rel).Append('|').Append($item.Length).Append('|').Append($item.LastWriteTimeUtc.Ticks).Append("`n")
        }
    }
    $dirs = @(
        'crates\core\src', 'crates\core\resources',
        'crates\render\src', 'crates\render\resources',
        'crates\desktop\src', 'crates\desktop\icons', 'crates\desktop\installer', 'crates\desktop\resources'
    )
    foreach ($dirRel in $dirs) {
        $dirFull = Join-Path $Root $dirRel
        if (Test-Path -LiteralPath $dirFull -PathType Container) {
            Get-ChildItem -LiteralPath $dirFull -Recurse -File -Force | Sort-Object FullName | ForEach-Object {
                $relPath = $_.FullName.Substring($Root.Length).TrimStart('\')
                [void]$sb.Append($relPath).Append('|').Append($_.Length).Append('|').Append($_.LastWriteTimeUtc.Ticks).Append("`n")
            }
        }
    }
    $bytes = [System.Text.Encoding]::UTF8.GetBytes($sb.ToString())
    return [BitConverter]::ToString($sha.ComputeHash($bytes)).Replace('-', '')
}

function Set-SplashStage {
    param([string]$Text)
    if ($script:splashActive) {
        try { [IO.File]::WriteAllText($splashStateFile, "$Text`n", [System.Text.UTF8Encoding]::new($false)) } catch {}
    }
}

if ($SmokeOutput -and (-not [IO.Path]::IsPathRooted($SmokeOutput) -or (Test-Path -LiteralPath $SmokeOutput))) {
    throw 'SmokeOutput must be a new absolute directory; the probe creates its own empty workspace.'
}
if ($Check -and -not $Build) {
    [pscustomobject]@{Mode='live-source-development';Executable=$executable;Workspace=(Join-Path $runtime 'test-data\workspace');Frontend=$frontendUrl;CargoTarget=$target;Bundling=$false}
    return
}
if (-not (Test-Path -LiteralPath $viteEntry -PathType Leaf)) { throw '缺少前端依赖（frontend/node_modules）。请先运行 npm --prefix frontend ci，或执行 powershell -NoProfile -ExecutionPolicy Bypass -File migration\setup-dev.ps1。' }
$existing = Get-Process -Name 'feichang-math' -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $executable }
if ($existing -and -not ($Build -and $Check) -and -not $SmokeOutput) {
    if ($Build -or $SmokeOutput -or -not (Get-DevelopmentServer)) { throw 'Close the existing development application before rebuilding or switching to live source mode.' }
    Start-Process -FilePath $executable -WorkingDirectory $project -WindowStyle Hidden
    return
}

New-Item -ItemType Directory -Path (Join-Path $project '.build') -Force | Out-Null
$script:splashActive = $false
$vite = $null
$applicationLaunched = $false

try {
    if (-not $Check -and -not $SmokeOutput -and (Test-Path -LiteralPath $splashExe -PathType Leaf)) {
        [IO.File]::WriteAllText($splashStateFile, "正在启动斐常有数…`n", [System.Text.UTF8Encoding]::new($false))
        $script:splashActive = $true
        Start-Process -FilePath $splashExe -ArgumentList @('--state-file', ('"' + $splashStateFile + '"'), '--owner-pid', "$PID", '--stage', '"正在启动斐常有数…"') -WorkingDirectory $project -WindowStyle Hidden | Out-Null
    }

    # Start Vite immediately in parallel with backend build/stamp verification
    if (-not $Check) {
        if (-not (Get-DevelopmentServer -ReplaceSameProject)) {
            $vite = Start-Process -FilePath $node -ArgumentList @(('"' + $viteEntry + '"'),'--config',('"' + (Join-Path $project 'frontend\vite.desktop.config.mjs') + '"')) -WorkingDirectory $project -WindowStyle Hidden -PassThru -RedirectStandardOutput (Join-Path $project '.build\vite-development.log') -RedirectStandardError (Join-Path $project '.build\vite-development-error.log')
        }
    }

    try { $launchLock = [IO.File]::Open((Join-Path $project '.build\development-launch.lock'), 'OpenOrCreate', 'ReadWrite', 'None') }
    catch [IO.IOException] { Write-Host 'The development application is already starting.'; return }
    try {
        $publication = @{ PendingRestart = [bool]$existing }
        $currentStamp = Get-BackendInputStamp -Root $project
        $savedStamp = if (Test-Path -LiteralPath $backendStampFile -PathType Leaf) { ([IO.File]::ReadAllText($backendStampFile)).Trim() } else { '' }
        $runtimeComplete = (Test-Path -LiteralPath $executable -PathType Leaf) `
            -and (Test-Path -LiteralPath (Join-Path $runtime 'WebView2Loader.dll') -PathType Leaf) `
            -and (Test-Path -LiteralPath (Join-Path $runtime 'resources\pdfium\pdfium.dll') -PathType Leaf) `
            -and (Test-Path -LiteralPath $splashExe -PathType Leaf)
        $needsBackendBuild = $Build -or $SmokeOutput -or (-not $runtimeComplete) -or ($currentStamp -cne $savedStamp)

        if ($needsBackendBuild) {
            Set-SplashStage '正在增量编译开发后端…'
            . (Join-Path $PSScriptRoot 'gnu-workspace.ps1')
            Invoke-GnuWorkspace -ProjectRoot $project -MinGWBin $MinGWBin -Action {
                if (-not $script:splashActive -and -not $Check -and -not $SmokeOutput -and (Test-Path -LiteralPath $splashExe -PathType Leaf)) {
                    [IO.File]::WriteAllText($splashStateFile, "正在增量编译开发后端…`n", [System.Text.UTF8Encoding]::new($false))
                    $script:splashActive = $true
                    Start-Process -FilePath $splashExe -ArgumentList @('--state-file', ('"' + $splashStateFile + '"'), '--owner-pid', "$PID", '--stage', '"正在增量编译开发后端…"') -WorkingDirectory $project -WindowStyle Hidden | Out-Null
                }
                # 首次克隆无本地 Cargo 缓存且未显式要求离线时，自动拉取锁定依赖
                Ensure-CargoLockedCache -Toolchain $env:RUSTUP_TOOLCHAIN -Offline:$Offline
                $env:TAURI_CONFIG = Get-Content -LiteralPath (Join-Path $project 'crates\desktop\tauri.dev.conf.json') -Raw -Encoding UTF8
                Write-Host 'Checking the Rust development backend (incremental, offline; no installer)...'
                & rustup.exe run $env:RUSTUP_TOOLCHAIN cargo build -p math-bank-desktop --locked --offline --features development
                if ($LASTEXITCODE -ne 0) { throw 'Rust development build failed; the old executable will not be launched.' }
                Copy-Item -LiteralPath (Join-Path $project 'crates\desktop\resources\webview2-loader\WebView2Loader.dll') -Destination (Join-Path $env:CARGO_TARGET_DIR 'debug\WebView2Loader.dll') -Force
                $existing = Get-Process -Name 'feichang-math' -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $executable }
                $publication.PendingRestart = [bool]$existing
                if ($existing) {
                    Write-Host 'Backend compiled. Close the existing window, then use the launcher to switch to live source mode.'
                } else {
                    New-Item -ItemType Directory -Path $runtime -Force | Out-Null
                    $builtExe = Join-Path $env:CARGO_TARGET_DIR 'debug\feichang-math.exe'
                    $copyExe = -not (Test-Path -LiteralPath $executable -PathType Leaf)
                    if (-not $copyExe) {
                        $srcInfo = Get-Item -LiteralPath $builtExe
                        $dstInfo = Get-Item -LiteralPath $executable
                        $copyExe = ($srcInfo.Length -ne $dstInfo.Length) -or ($srcInfo.LastWriteTimeUtc -ne $dstInfo.LastWriteTimeUtc)
                    }
                    if ($copyExe) {
                        Copy-Item -LiteralPath $builtExe -Destination $executable -Force
                        (Get-Item -LiteralPath $executable).LastWriteTimeUtc = (Get-Item -LiteralPath $builtExe).LastWriteTimeUtc
                    }
                    Copy-Item -LiteralPath (Join-Path $project 'crates\desktop\resources\webview2-loader\WebView2Loader.dll') -Destination (Join-Path $runtime 'WebView2Loader.dll') -Force
                    & robocopy.exe (Join-Path $env:CARGO_TARGET_DIR 'debug\resources') (Join-Path $runtime 'resources') /E /COPY:DAT /XJ /R:1 /W:1 /NFL /NDL /NP | Out-Null
                    if ($LASTEXITCODE -gt 7) { throw 'Development resources could not be published.' }
                }
            }
            if (-not $publication.PendingRestart -and -not $SmokeOutput) {
                $postStamp = Get-BackendInputStamp -Root $project
                [IO.File]::WriteAllText($backendStampFile, $postStamp, [System.Text.UTF8Encoding]::new($false))
            }
        } else {
            Write-Host 'Rust development backend is up to date (fast stamp hit).'
        }
    } finally { $launchLock.Dispose() }

    if ($Check) {
        [pscustomobject]@{Mode='live-source-development';Executable=$executable;Workspace=(Join-Path $runtime 'test-data\workspace');Frontend=$frontendUrl;CargoTarget=$target;Bundling=$false;PendingRestart=$publication.PendingRestart}
        return
    }

    Set-SplashStage '正在连接前端开发服务…'
    $deadline = [DateTime]::UtcNow.AddSeconds(25)
    while (-not (Get-DevelopmentServer)) {
        if ($vite -and $vite.HasExited) { throw 'The frontend development server exited; see .build/vite-development-error.log. Port 5173 must be free.' }
        if ([DateTime]::UtcNow -gt $deadline) { throw 'The frontend development server did not become ready.' }
        Start-Sleep -Milliseconds 40
    }
    Write-Host 'Live frontend: http://127.0.0.1:5173. Frontend edits update automatically.'
    Set-SplashStage '正在打开本地工作空间…'
    $arguments = if ($SmokeOutput) { @('--prototype-ui',('"' + $SmokeOutput + '"')) } else { @() }
    $launchExecutable = if ($SmokeOutput) { Join-Path $target 'debug\feichang-math.exe' } else { $executable }
    $previousSplashEnv = $env:MATH_BANK_SPLASH_STATE
    try {
        if ($script:splashActive) {
            $env:MATH_BANK_SPLASH_STATE = $splashStateFile
        }
        $start = @{FilePath=$launchExecutable;WorkingDirectory=$project;WindowStyle='Hidden';PassThru=$true}
        if ($arguments.Count) { $start.ArgumentList = $arguments }
        $application = Start-Process @start
        $applicationLaunched = $true
    } finally {
        if ($null -eq $previousSplashEnv) { Remove-Item Env:MATH_BANK_SPLASH_STATE -ErrorAction SilentlyContinue }
        else { $env:MATH_BANK_SPLASH_STATE = $previousSplashEnv }
    }
    $application.WaitForExit()
    if ($application.ExitCode -ne 0) { throw ('Development application exited with code ' + $application.ExitCode) }
} finally {
    if ($script:splashActive -and -not $applicationLaunched) {
        try { [IO.File]::WriteAllText($splashStateFile, "CLOSE`n", [System.Text.UTF8Encoding]::new($false)) } catch {}
    }
    if ($vite -and -not $vite.HasExited) { $vite.Kill(); $vite.WaitForExit() }
}
