function Repair-IncrementalBuildState {
    param([Parameter(Mandatory)][string]$BuildRoot)
    if (-not (Test-Path -LiteralPath $BuildRoot)) { return }
    try {
        $item = Get-Item -LiteralPath $BuildRoot -Force -ErrorAction SilentlyContinue
        if ($item -and (($item.Attributes -band [IO.FileAttributes]::NotContentIndexed) -eq 0)) {
            $item.Attributes = $item.Attributes -bor [IO.FileAttributes]::NotContentIndexed
        }
    } catch {}

    $activeRustc = Get-Process -Name 'rustc' -ErrorAction SilentlyContinue
    if ($activeRustc) { return }

    $incRoot = Join-Path $BuildRoot 'cargo-gnu\debug\incremental'
    if (Test-Path -LiteralPath $incRoot) {
        Get-ChildItem -LiteralPath $incRoot -Directory -Force -ErrorAction SilentlyContinue | ForEach-Object {
            Get-ChildItem -LiteralPath $_.FullName -Directory -Filter '*-working' -Force -ErrorAction SilentlyContinue | ForEach-Object {
                $prefix = $_.Name -replace '-working$', ''
                $lockFile = Join-Path $_.Parent.FullName ($prefix + '.lock')
                Remove-Item -LiteralPath $_.FullName -Recurse -Force -ErrorAction SilentlyContinue
                if (Test-Path -LiteralPath $lockFile) {
                    Remove-Item -LiteralPath $lockFile -Force -ErrorAction SilentlyContinue
                }
            }
        }
    }

    $fpRoot = Join-Path $BuildRoot 'cargo-gnu\debug\.fingerprint'
    if (Test-Path -LiteralPath $fpRoot) {
        Get-ChildItem -LiteralPath $fpRoot -Recurse -File -Filter 'output-*' -Force -ErrorAction SilentlyContinue | Where-Object { $_.Length -gt 0 } | ForEach-Object {
            try {
                $raw = [IO.File]::ReadAllText($_.FullName)
                if ($raw -match 'error finalizing incremental compilation session directory') {
                    [IO.File]::WriteAllText($_.FullName, '')
                }
            } catch {}
        }
    }
}

# 自动定位包含 x86_64-w64-mingw32-gcc.exe 的 MinGW-w64 bin 目录，支持显式参数、环境变量、PATH 与常见安装路径
function Resolve-MinGWBin {
    param([string]$MinGWBin)
    $exeName = 'x86_64-w64-mingw32-gcc.exe'
    if (-not [string]::IsNullOrWhiteSpace($MinGWBin)) {
        $resolved = [IO.Path]::GetFullPath($MinGWBin)
        if (-not (Test-Path -LiteralPath (Join-Path $resolved $exeName) -PathType Leaf)) {
            throw "指定的 MinGW 目录缺少 $exeName ：$resolved"
        }
        return $resolved
    }
    if (-not [string]::IsNullOrWhiteSpace($env:MATH_BANK_MINGW_BIN)) {
        $fromEnv = [IO.Path]::GetFullPath($env:MATH_BANK_MINGW_BIN)
        if (-not (Test-Path -LiteralPath (Join-Path $fromEnv $exeName) -PathType Leaf)) {
            throw "环境变量 MATH_BANK_MINGW_BIN 指向的目录缺少 $exeName ：$fromEnv"
        }
        return $fromEnv
    }
    $inPath = Get-Command $exeName -ErrorAction SilentlyContinue
    if ($inPath) {
        return [IO.Path]::GetDirectoryName($inPath.Source)
    }
    $candidates = @(
        'C:\mingw64\bin',
        'C:\msys64\mingw64\bin',
        'C:\msys64\ucrt64\bin'
    )
    if ($env:USERPROFILE) {
        $candidates += @(
            (Join-Path $env:USERPROFILE 'scoop\apps\mingw\current\bin'),
            (Join-Path $env:USERPROFILE 'scoop\shims')
        )
    }
    if ($env:LOCALAPPDATA) {
        $candidates += (Join-Path $env:LOCALAPPDATA 'Microsoft\WinGet\Links')
    }
    foreach ($candidate in $candidates) {
        if (-not [string]::IsNullOrWhiteSpace($candidate) -and (Test-Path -LiteralPath (Join-Path $candidate $exeName) -PathType Leaf)) {
            return [IO.Path]::GetFullPath($candidate)
        }
    }
    throw "缺少 MinGW-w64（未找到 $exeName）。请安装 MinGW-w64 并将其 bin 目录加入 PATH，或设置环境变量 MATH_BANK_MINGW_BIN 指向其 bin 目录。"
}

# 检查已锁定的 Rust GNU 工具链是否安装
function Assert-RustGnuToolchain {
    param([string]$Toolchain = '1.94.0-x86_64-pc-windows-gnu')
    if (-not (Get-Command rustup.exe -ErrorAction SilentlyContinue)) {
        throw '缺少 rustup.exe，请先安装 Rustup（https://rustup.rs/）。'
    }
    $installed = & rustup.exe toolchain list
    if ($LASTEXITCODE -ne 0 -or -not ($installed -match [regex]::Escape($Toolchain))) {
        throw "缺少已锁定 Rust 工具链 $Toolchain，请先运行：rustup toolchain install $Toolchain --profile minimal"
    }
}

# 检查并按需拉取 Cargo.lock 对应的本地依赖缓存（仅在缓存缺失且未指定 -Offline 时联网获取）
function Ensure-CargoLockedCache {
    param(
        [string]$Toolchain = '1.94.0-x86_64-pc-windows-gnu',
        [switch]$Offline
    )
    $previousErrorAction = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        & rustup.exe run $Toolchain cargo fetch --locked --offline 2>$null | Out-Null
        $offlineExit = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $previousErrorAction
    }
    if ($offlineExit -eq 0) { return }
    if ($Offline) {
        throw "本地 Cargo 离线缓存不完整，请先联网运行：rustup.exe run $Toolchain cargo fetch --locked，或去掉 -Offline 参数。"
    }
    Write-Host "本地 Cargo 依赖缓存尚未就绪，正在执行 cargo fetch --locked（$Toolchain）..."
    & rustup.exe run $Toolchain cargo fetch --locked
    if ($LASTEXITCODE -ne 0) {
        throw "拉取 Cargo 锁定依赖缓存失败（退出码：$LASTEXITCODE）。"
    }
}

function Invoke-GnuWorkspace {
    param([Parameter(Mandatory)][string]$ProjectRoot,[Parameter(Mandatory)][scriptblock]$Action,[string]$MinGWBin)
    $ProjectRoot=[IO.Path]::GetFullPath($ProjectRoot)
    $toolchain = '1.94.0-x86_64-pc-windows-gnu'
    Assert-RustGnuToolchain -Toolchain $toolchain
    $resolvedMinGW = Resolve-MinGWBin -MinGWBin $MinGWBin
    $buildRoot = Join-Path $ProjectRoot '.build'
    New-Item -ItemType Directory -Path $buildRoot -Force | Out-Null
    Repair-IncrementalBuildState -BuildRoot $buildRoot
    $drive=@('R','Q','S','T','U','V','W','X','Y','Z') | Where-Object { [Environment]::GetLogicalDrives() -notcontains ($_+':\') } | Select-Object -First 1
    if(-not $drive){throw 'No free temporary drive for the GNU workspace.'}
    $alias=$drive+':'
    & subst.exe $alias $ProjectRoot
    if($LASTEXITCODE -ne 0){throw 'GNU workspace mapping failed.'}
    $saved=@{}
    foreach($name in @('PATH','CARGO_TARGET_DIR','RUSTUP_TOOLCHAIN','TAURI_CONFIG','CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER','MATH_BANK_LINK_ROOT','MATH_BANK_LINK_ALIAS','MATH_BANK_GNU_LINKER')){$saved[$name]=[Environment]::GetEnvironmentVariable($name,'Process')}
    Push-Location ($alias+'\')
    try {
        $env:PATH=$resolvedMinGW+';'+$env:PATH
        $env:CARGO_TARGET_DIR=$alias+'\.build\cargo-gnu'
        $env:RUSTUP_TOOLCHAIN=$toolchain
        $env:MATH_BANK_LINK_ROOT=$ProjectRoot
        $env:MATH_BANK_LINK_ALIAS=$alias
        $env:MATH_BANK_GNU_LINKER=Join-Path $resolvedMinGW 'x86_64-w64-mingw32-gcc.exe'
        $adapter=$alias+'\.build\gnu-linker.exe'
        $adapterSource=Join-Path $ProjectRoot 'migration\gnu-linker.rs'
        if(-not(Test-Path -LiteralPath $adapter) -or (Get-Item -LiteralPath $adapterSource).LastWriteTimeUtc -gt (Get-Item -LiteralPath $adapter).LastWriteTimeUtc){
            & rustup.exe run $env:RUSTUP_TOOLCHAIN rustc --edition=2024 $adapterSource -o $adapter
            if($LASTEXITCODE -ne 0){throw 'GNU linker adapter compilation failed.'}
        }
        $splashExe=$alias+'\.build\feichang-splash.exe'
        $splashWrapper=$alias+'\migration\splash.rs'
        $splashCore=Join-Path $ProjectRoot 'crates\desktop\src\splash.rs'
        $splashWrapperHost=Join-Path $ProjectRoot 'migration\splash.rs'
        if((Test-Path -LiteralPath $splashWrapperHost) -and (Test-Path -LiteralPath $splashCore)){
            $needSplash = -not (Test-Path -LiteralPath $splashExe)
            if(-not $needSplash){
                $exeTime = (Get-Item -LiteralPath $splashExe).LastWriteTimeUtc
                $needSplash = ((Get-Item -LiteralPath $splashWrapperHost).LastWriteTimeUtc -gt $exeTime) -or ((Get-Item -LiteralPath $splashCore).LastWriteTimeUtc -gt $exeTime)
            }
            if($needSplash){
                & rustup.exe run $env:RUSTUP_TOOLCHAIN rustc --edition=2024 --cfg feichang_standalone_splash -O -C strip=symbols -C link-arg=-Wl,--subsystem,windows $splashWrapper -o $splashExe
                if($LASTEXITCODE -ne 0){throw 'Native splash compilation failed.'}
            }
        }
        $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=$adapter
        & $Action
    } finally {
        Pop-Location
        foreach($name in $saved.Keys){
            if($null -eq $saved[$name]){Remove-Item -LiteralPath ('Env:'+ $name) -ErrorAction SilentlyContinue}
            else{[Environment]::SetEnvironmentVariable($name,$saved[$name],'Process')}
        }
        & subst.exe $alias /D
    }
}
