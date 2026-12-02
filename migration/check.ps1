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
        & node.exe --test frontend/tests/service.test.mjs
        if($LASTEXITCODE -ne 0){throw 'Service and task state checks failed.'}
    }
    if($Module -in @('State','All')){
        & node.exe --test --test-concurrency=1 frontend/tests/editor.test.mjs frontend/tests/basket-save.test.mjs
        if($LASTEXITCODE -ne 0){throw 'Catalogue, preview and editor checks failed.'}
    }
    if($Module -in @('Core','All')){
        . (Join-Path $PSScriptRoot 'gnu-workspace.ps1')
        $previousTarget=$env:CARGO_TARGET_DIR
        Invoke-GnuWorkspace -ProjectRoot $projectRoot -Action {
            if(!(Test-Path -LiteralPath $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER)){throw 'Missing workspace linker.'}
            & rustup.exe run $env:RUSTUP_TOOLCHAIN cargo test --locked --offline -p math-bank-core --test backup_restore --test backup_output --test question_edit --test course_import --test library_package --test export_input
            if($LASTEXITCODE -ne 0){throw 'Session/restore/export input checks failed.'}
            & rustup.exe run $env:RUSTUP_TOOLCHAIN cargo test --locked --offline -p math-bank-core --lib learning::tests
            if($LASTEXITCODE -ne 0){throw 'Learning checks failed.'}
        }
        if($previousTarget -ne $env:CARGO_TARGET_DIR){throw 'GNU workspace did not restore the calling environment.'}
    }
}finally{Pop-Location}
