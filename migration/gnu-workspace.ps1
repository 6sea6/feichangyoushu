function Invoke-GnuWorkspace {
    param([Parameter(Mandatory)][string]$ProjectRoot,[Parameter(Mandatory)][scriptblock]$Action)
    $ProjectRoot=[IO.Path]::GetFullPath($ProjectRoot)
    New-Item -ItemType Directory -Path (Join-Path $ProjectRoot '.build') -Force | Out-Null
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
