$ErrorActionPreference = 'Stop'
$auditRoot = $PSScriptRoot
$projectRoot = [IO.Path]::GetFullPath((Join-Path $auditRoot '../..'))
$drive = @('R','Q','S','T','U','V','W','X','Y','Z') | Where-Object { [Environment]::GetLogicalDrives() -notcontains ($_ + ':\') } | Select-Object -First 1
if (-not $drive) { throw 'No free build drive.' }
$alias = $drive + ':'
& subst.exe $alias $projectRoot
if ($LASTEXITCODE -ne 0) { throw 'Build mapping failed.' }
Push-Location ($alias+'\')
try {
    $env:CARGO_TARGET_DIR=$alias+'\.build\cargo-gnu'
    $env:RUSTUP_TOOLCHAIN='1.94.0-x86_64-pc-windows-gnu'
    $env:MATH_BANK_LINK_ROOT=$projectRoot
    $env:MATH_BANK_LINK_ALIAS=$alias
    $env:MATH_BANK_GNU_LINKER=(Get-Command x86_64-w64-mingw32-gcc.exe).Source
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=$alias+'\.build\gnu-linker.exe'
    if (-not (Test-Path -LiteralPath $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER)) { throw 'Use the normal development build once to prepare the linker adapter.' }
    & cargo test --locked --offline -p math-bank-core --test question_edit --test course_import --test backup_restore --test export_input --test workspace_safety --test archive 2>&1 | Tee-Object -FilePath (Join-Path $auditRoot 'core-tests.log')
    if ($LASTEXITCODE -ne 0) { throw 'Targeted core tests failed.' }
    & cargo test --locked --offline -p math-bank-core --lib learning::tests 2>&1 | Tee-Object -FilePath (Join-Path $auditRoot 'learning-tests.log')
    if ($LASTEXITCODE -ne 0) { throw 'Learning tests failed.' }
    & cargo test --locked --offline -p math-bank-render --test export_adapter --test page_fit --test print_alignment 2>&1 | Tee-Object -FilePath (Join-Path $auditRoot 'render-tests.log')
    if ($LASTEXITCODE -ne 0) { throw 'Render structure tests failed.' }
} finally {
    Pop-Location
    & subst.exe $alias /D
}
