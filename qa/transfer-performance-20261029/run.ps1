param([Parameter(Mandatory=$true)][ValidateSet('before','after','after-final','verify','export-verify')][string]$Phase)
$ErrorActionPreference='Stop'
$auditRoot=$PSScriptRoot
$projectRoot=[IO.Path]::GetFullPath((Join-Path $auditRoot '../..'))
$drive=@('R','Q','S','T','U','V','W','X','Y','Z')|Where-Object{[Environment]::GetLogicalDrives() -notcontains ($_+':\')}|Select-Object -First 1
if(-not $drive){throw 'No free build drive.'}
$alias=$drive+':'
& subst.exe $alias $projectRoot
if($LASTEXITCODE -ne 0){throw 'Build mapping failed.'}
Push-Location ($alias+'\')
try{
    $env:CARGO_TARGET_DIR=$alias+'\.build\cargo-gnu'
    $env:RUSTUP_TOOLCHAIN='1.94.0-x86_64-pc-windows-gnu'
    $env:MATH_BANK_LINK_ROOT=$projectRoot
    $env:MATH_BANK_LINK_ALIAS=$alias
    $env:MATH_BANK_GNU_LINKER=(Get-Command x86_64-w64-mingw32-gcc.exe).Source
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=$alias+'\.build\gnu-linker.exe'
    if($Phase -eq 'export-verify'){
        & cargo test --locked --offline -p math-bank-core --test library_package 2>&1 | Tee-Object -FilePath (Join-Path $auditRoot 'export-final-tests.log')
        if($LASTEXITCODE -ne 0){throw 'Final export regression tests failed.'}
    }elseif($Phase -eq 'verify'){
        & cargo test --locked --offline -p math-bank-core --test course_import --test library_package --test archive --test originals --test backup_output 2>&1 | Tee-Object -FilePath (Join-Path $auditRoot 'tests.log')
        if($LASTEXITCODE -ne 0){throw 'Transfer regression tests failed.'}
        & cargo test --locked --offline -p math-bank-core --lib course_ 2>&1 | Tee-Object -FilePath (Join-Path $auditRoot 'course-unit-tests.log')
        if($LASTEXITCODE -ne 0){throw 'Course unit tests failed.'}
    }else{
        & cargo run --locked --offline -p math-bank-core --example transfer_benchmark -- (Join-Path $auditRoot ($Phase+'.json')) 2>&1 | Tee-Object -FilePath (Join-Path $auditRoot ($Phase+'.log'))
        if($LASTEXITCODE -ne 0){throw 'Synthetic transfer benchmark failed.'}
    }
}finally{Pop-Location;& subst.exe $alias /D}
