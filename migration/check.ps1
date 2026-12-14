param(
    [ValidateSet('State','Service','Core','Frontend','All')][string]$Module='State',
    [switch]$Offline,
    [string]$MinGWBin
)
$ErrorActionPreference='Stop'
$projectRoot=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
Push-Location $projectRoot
try {
    if($Module -in @('Frontend','Service','State','All')){
        if(-not (Get-Command node.exe -ErrorAction SilentlyContinue)){throw '缺少 Node.js（未找到 node.exe），请先安装 Node.js 20+。'}
    }
    if($Module -in @('Frontend','All')){
        if(-not (Test-Path -LiteralPath 'frontend/node_modules/typescript/bin/tsc' -PathType Leaf)){
            throw '缺少前端依赖（frontend/node_modules）。请先运行 npm --prefix frontend ci 或 migration\setup-dev.ps1。'
        }
        & node.exe frontend/node_modules/typescript/bin/tsc --project frontend/tsconfig.json --noEmit
        if($LASTEXITCODE -ne 0){throw 'TypeScript check failed.'}
    }
    if($Module -in @('Service','All')){
        if(-not (Test-Path -LiteralPath 'frontend/node_modules/vite/bin/vite.js' -PathType Leaf)){
            throw '缺少前端依赖（frontend/node_modules）。请先运行 npm --prefix frontend ci 或 migration\setup-dev.ps1。'
        }
        & node.exe --test frontend/tests/service.test.mjs
        if($LASTEXITCODE -ne 0){throw 'Service and task state checks failed.'}
    }
    if($Module -in @('State','All')){
        if(-not (Test-Path -LiteralPath 'frontend/node_modules/vite/bin/vite.js' -PathType Leaf)){
            throw '缺少前端依赖（frontend/node_modules）。请先运行 npm --prefix frontend ci 或 migration\setup-dev.ps1。'
        }
        & node.exe --test --test-concurrency=1 frontend/tests/editor.test.mjs frontend/tests/basket-save.test.mjs
        if($LASTEXITCODE -ne 0){throw 'Catalogue, preview and editor checks failed.'}
    }
    if($Module -in @('Core','All')){
        . (Join-Path $PSScriptRoot 'gnu-workspace.ps1')
        $previousTarget=$env:CARGO_TARGET_DIR
        Invoke-GnuWorkspace -ProjectRoot $projectRoot -MinGWBin $MinGWBin -Action {
            if(!(Test-Path -LiteralPath $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER)){throw 'Missing workspace linker.'}
            # 首次克隆无本地 Cargo 缓存且未显式要求离线时，自动拉取锁定依赖
            Ensure-CargoLockedCache -Toolchain $env:RUSTUP_TOOLCHAIN -Offline:$Offline
            & rustup.exe run $env:RUSTUP_TOOLCHAIN cargo test --locked --offline -p math-bank-core --test backup_restore --test backup_output --test question_edit --test course_import --test library_package --test export_input
            if($LASTEXITCODE -ne 0){throw 'Session/restore/export input checks failed.'}
            & rustup.exe run $env:RUSTUP_TOOLCHAIN cargo test --locked --offline -p math-bank-core --lib learning::tests
            if($LASTEXITCODE -ne 0){throw 'Learning checks failed.'}
        }
        if($previousTarget -ne $env:CARGO_TARGET_DIR){throw 'GNU workspace did not restore the calling environment.'}
    }
}finally{Pop-Location}
