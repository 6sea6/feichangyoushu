param([switch]$ActualPackage,[string]$Filter='')
$ErrorActionPreference='Stop'
$project=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
if(Test-Path 'R:\'){throw 'R drive is in use'}
subst.exe R: $project
if($LASTEXITCODE -ne 0){throw 'Drive mapping failed'}
Push-Location R:\
try {
 $env:PATH='C:\mingw64\bin;'+$env:PATH
 $env:CARGO_TARGET_DIR='R:\.build\cargo-gnu'
 $env:RUSTUP_TOOLCHAIN='1.94.0-x86_64-pc-windows-gnu'
 $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER='R:\.build\gnu-linker.exe'
 $env:MATH_BANK_LINK_ROOT=$project
 $env:MATH_BANK_LINK_ALIAS='R:'
 $env:MATH_BANK_GNU_LINKER='C:\mingw64\bin\x86_64-w64-mingw32-gcc.exe'
 if($ActualPackage){
  $env:MATH_BANK_PREVIEW_LOCK_ROOT=$PSScriptRoot
  $env:MATH_BANK_PREVIEW_LOCK_PACKAGE=(Get-Content -LiteralPath (Join-Path $PSScriptRoot 'input-proof.json') -Raw -Encoding UTF8 | ConvertFrom-Json).package
  $env:MATH_BANK_PREVIEW_LOCK_RESOURCES=Join-Path $project 'dev-runtime/resources'
  & rustup.exe run $env:RUSTUP_TOOLCHAIN cargo test -p math-bank-desktop --lib import_profile_tests::preview_exported_package_with_persisted_progress --locked --offline -- --ignored --nocapture --test-threads=1
 }else{
  $extra=@();if($Filter){$extra=@($Filter)}
  & rustup.exe run $env:RUSTUP_TOOLCHAIN cargo test -p math-bank-core --test course_import @extra --locked --offline
 }
 if($LASTEXITCODE -ne 0){throw 'Import preview regression failed'}
}finally{Pop-Location;subst.exe R: /D}
