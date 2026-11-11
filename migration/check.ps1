param([ValidateSet('State','Service','Core','Frontend','All')][string]$Module='State')
$ErrorActionPreference='Stop'
$projectRoot=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
Push-Location $projectRoot
try {
    if($Module -in @('Frontend','All')){
        & node.exe frontend/node_modules/typescript/bin/tsc --project frontend/tsconfig.json --noEmit
        if($LASTEXITCODE -ne 0){throw 'TypeScript check failed.'}
    }
    if($Module -in @('Service','All')){
        & node.exe --test qa/rust-migration/service-routes.test.mjs qa/rust-migration/service-cancellation.test.mjs qa/desktop-tasks-20261027/state.test.cjs qa/workspace-state-20261029/service.test.mjs
        if($LASTEXITCODE -ne 0){throw 'Service and task state checks failed.'}
    }
    if($Module -in @('State','All')){
        & node.exe qa/catalog-performance-20261103/ui.test.cjs
        if($LASTEXITCODE -ne 0){throw 'Catalogue lazy-loading/cache UI checks failed.'}
        & node.exe qa/workspace-state-20261029/ui.test.cjs
        if($LASTEXITCODE -ne 0){throw 'Workspace/draft UI checks failed.'}
        & node.exe qa/unsaved-exit-20261027/ui.test.cjs
        if($LASTEXITCODE -ne 0){throw 'Existing unsaved exit regression failed.'}
    }
    if($Module -in @('Core','All')){
        & (Join-Path $projectRoot 'qa/workspace-state-20261029/gnu-workspace.test.ps1')
        . (Join-Path $PSScriptRoot 'gnu-workspace.ps1')
        Invoke-GnuWorkspace -ProjectRoot $projectRoot -Action {
            & rustup.exe run $env:RUSTUP_TOOLCHAIN cargo test --locked --offline -p math-bank-core --test backup_restore --test export_input
            if($LASTEXITCODE -ne 0){throw 'Session/restore/export input checks failed.'}
            & rustup.exe run $env:RUSTUP_TOOLCHAIN cargo test --locked --offline -p math-bank-core --lib learning::tests
            if($LASTEXITCODE -ne 0){throw 'Learning checks failed.'}
        }
    }
}finally{Pop-Location}
