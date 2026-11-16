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

function Invoke-GnuWorkspace {
    param([Parameter(Mandatory)][string]$ProjectRoot,[Parameter(Mandatory)][scriptblock]$Action)
    $ProjectRoot=[IO.Path]::GetFullPath($ProjectRoot)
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
        $env:PATH='C:\mingw64\bin;'+$env:PATH
        $env:CARGO_TARGET_DIR=$alias+'\.build\cargo-gnu'
        $env:RUSTUP_TOOLCHAIN='1.94.0-x86_64-pc-windows-gnu'
        $env:MATH_BANK_LINK_ROOT=$ProjectRoot
        $env:MATH_BANK_LINK_ALIAS=$alias
        $env:MATH_BANK_GNU_LINKER=(Get-Command x86_64-w64-mingw32-gcc.exe -ErrorAction Stop).Source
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
