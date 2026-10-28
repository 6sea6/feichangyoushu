param([switch]$Build, [switch]$Check, [string]$SmokeOutput)
$ErrorActionPreference = 'Stop'
$project = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$runtime = Join-Path $project 'dev-runtime'
$executable = Join-Path $runtime 'feichang-math.exe'
$target = Join-Path $project '.build\cargo-gnu'
$frontendUrl = 'http://127.0.0.1:5173'
$viteEntry = Join-Path $project 'frontend\node_modules\vite\bin\vite.js'
$node = (Get-Command node.exe -ErrorAction Stop).Source

. (Join-Path $PSScriptRoot 'development-server.ps1')

if ($SmokeOutput -and (-not [IO.Path]::IsPathRooted($SmokeOutput) -or (Test-Path -LiteralPath $SmokeOutput))) {
    throw 'SmokeOutput must be a new absolute directory; the probe creates its own empty workspace.'
}
if ($Check -and -not $Build) {
    [pscustomobject]@{Mode='live-source-development';Executable=$executable;Workspace=(Join-Path $runtime 'test-data\workspace');Frontend=$frontendUrl;CargoTarget=$target;Bundling=$false}
    return
}
if (-not (Test-Path -LiteralPath $viteEntry -PathType Leaf)) { throw 'Frontend dependencies are missing. Run npm ci in frontend first.' }
$existing = Get-Process -Name 'feichang-math' -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $executable }
if ($existing -and -not ($Build -and $Check) -and -not $SmokeOutput) {
    if ($Build -or $SmokeOutput -or -not (Get-DevelopmentServer)) { throw 'Close the existing development application before rebuilding or switching to live source mode.' }
    Start-Process -FilePath $executable -WorkingDirectory $project -WindowStyle Hidden
    return
}

New-Item -ItemType Directory -Path (Join-Path $project '.build') -Force | Out-Null
try { $launchLock = [IO.File]::Open((Join-Path $project '.build\development-launch.lock'), 'OpenOrCreate', 'ReadWrite', 'None') }
catch [IO.IOException] { Write-Host 'The development application is already starting.'; return }
try {
    # Metadata may retain physical paths even when Cargo uses a mapped drive.
    $drive = @('R','Q','S','T','U','V','W','X','Y','Z') | Where-Object { [Environment]::GetLogicalDrives() -notcontains ($_ + ':\') } | Select-Object -First 1
    if (-not $drive) { throw 'No free temporary drive letter is available for the GNU development build.' }
    $alias = $drive + ':'
    & subst.exe $alias $project
    if ($LASTEXITCODE -ne 0) { throw 'The temporary GNU build mapping could not be created.' }
    $saved = @{}
    foreach ($name in @('PATH','CARGO_TARGET_DIR','RUSTUP_TOOLCHAIN','TAURI_CONFIG','CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER','MATH_BANK_LINK_ROOT','MATH_BANK_LINK_ALIAS','MATH_BANK_GNU_LINKER')) {
        $saved[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
    }
    Push-Location ($alias + '\')
    try {
        $env:PATH = 'C:\mingw64\bin;' + $env:PATH
        $env:CARGO_TARGET_DIR = $alias + '\.build\cargo-gnu'
        $env:RUSTUP_TOOLCHAIN = '1.94.0-x86_64-pc-windows-gnu'
        $env:TAURI_CONFIG = Get-Content -LiteralPath (Join-Path $project 'crates\desktop\tauri.dev.conf.json') -Raw -Encoding UTF8
        $env:MATH_BANK_LINK_ROOT = $project
        $env:MATH_BANK_LINK_ALIAS = $alias
        $env:MATH_BANK_GNU_LINKER = (Get-Command x86_64-w64-mingw32-gcc.exe -ErrorAction Stop).Source
        $adapter = $alias + '\.build\gnu-linker.exe'
        $adapterSource = Join-Path $project 'migration\gnu-linker.rs'
        if (-not (Test-Path -LiteralPath $adapter) -or (Get-Item -LiteralPath $adapterSource).LastWriteTimeUtc -gt (Get-Item -LiteralPath $adapter).LastWriteTimeUtc) {
            & rustup.exe run $env:RUSTUP_TOOLCHAIN rustc --edition=2024 $adapterSource -o $adapter
            if ($LASTEXITCODE -ne 0) { throw 'The GNU development linker adapter could not be compiled.' }
        }
        $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = $adapter
        Write-Host 'Checking the Rust development backend (incremental, offline; no installer)...'
        & rustup.exe run $env:RUSTUP_TOOLCHAIN cargo build -p math-bank-desktop --locked --offline --features development
        if ($LASTEXITCODE -ne 0) { throw 'Rust development build failed; the old executable will not be launched.' }
        Copy-Item -LiteralPath (Join-Path $project 'crates\desktop\resources\webview2-loader\WebView2Loader.dll') -Destination (Join-Path $env:CARGO_TARGET_DIR 'debug\WebView2Loader.dll') -Force
        $existing = Get-Process -Name 'feichang-math' -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $executable }
        if ($existing) {
            Write-Host 'Backend compiled. Close the existing window, then use the launcher to switch to live source mode.'
        } else {
            New-Item -ItemType Directory -Path $runtime -Force | Out-Null
            Copy-Item -LiteralPath (Join-Path $env:CARGO_TARGET_DIR 'debug\feichang-math.exe') -Destination $executable -Force
            Copy-Item -LiteralPath (Join-Path $project 'crates\desktop\resources\webview2-loader\WebView2Loader.dll') -Destination (Join-Path $runtime 'WebView2Loader.dll') -Force
            & robocopy.exe (Join-Path $env:CARGO_TARGET_DIR 'debug\resources') (Join-Path $runtime 'resources') /E /COPY:DAT /XJ /R:1 /W:1 /NFL /NDL /NP | Out-Null
            if ($LASTEXITCODE -gt 7) { throw 'Development resources could not be published.' }
        }
    } finally {
        Pop-Location
        foreach ($name in $saved.Keys) { [Environment]::SetEnvironmentVariable($name, $saved[$name], 'Process') }
        & subst.exe $alias /D
    }
} finally { $launchLock.Dispose() }

if ($Check) {
    [pscustomobject]@{Mode='live-source-development';Executable=$executable;Workspace=(Join-Path $runtime 'test-data\workspace');Frontend=$frontendUrl;CargoTarget=$target;Bundling=$false;PendingRestart=[bool]$existing}
    return
}

$vite = $null
try {
    if (-not (Get-DevelopmentServer -ReplaceSameProject)) {
        $vite = Start-Process -FilePath $node -ArgumentList @(('"' + $viteEntry + '"'),'--config',('"' + (Join-Path $project 'frontend\vite.desktop.config.mjs') + '"')) -WorkingDirectory $project -WindowStyle Hidden -PassThru -RedirectStandardOutput (Join-Path $project '.build\vite-development.log') -RedirectStandardError (Join-Path $project '.build\vite-development-error.log')
        $deadline = [DateTime]::UtcNow.AddSeconds(25)
        while (-not (Get-DevelopmentServer)) {
            if ($vite.HasExited) { throw 'The frontend development server exited; see .build/vite-development-error.log. Port 5173 must be free.' }
            if ([DateTime]::UtcNow -gt $deadline) { throw 'The frontend development server did not become ready.' }
            Start-Sleep -Milliseconds 200
        }
    }
    Write-Host 'Live frontend: http://127.0.0.1:5173. Frontend edits update automatically.'
    $arguments = if ($SmokeOutput) { @('--prototype-ui',('"' + $SmokeOutput + '"')) } else { @() }
    $launchExecutable = if ($SmokeOutput) { Join-Path $target 'debug\feichang-math.exe' } else { $executable }
    $start = @{FilePath=$launchExecutable;WorkingDirectory=$project;WindowStyle='Hidden';PassThru=$true}
    if ($arguments.Count) { $start.ArgumentList = $arguments }
    $application = Start-Process @start
    $application.WaitForExit()
    if ($application.ExitCode -ne 0) { throw ('Development application exited with code ' + $application.ExitCode) }
} finally {
    if ($vite -and -not $vite.HasExited) { $vite.Kill(); $vite.WaitForExit() }
}
