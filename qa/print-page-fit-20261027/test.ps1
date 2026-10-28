param([string]$Suite='structure')
$ErrorActionPreference='Stop'
$project=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
if(Test-Path 'R:\'){throw 'R drive is in use'}
subst.exe R: $project
if($LASTEXITCODE -ne 0){throw 'Drive mapping failed'}
Push-Location R:\
try{
 $env:PATH='C:\mingw64\bin;'+$env:PATH
 $env:CARGO_TARGET_DIR='R:\.build\cargo-gnu'
 $env:RUSTUP_TOOLCHAIN='1.94.0-x86_64-pc-windows-gnu'
 $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER='R:\.build\gnu-linker.exe'
 $env:MATH_BANK_LINK_ROOT=$project
 $env:MATH_BANK_LINK_ALIAS='R:'
 $env:MATH_BANK_GNU_LINKER='C:\mingw64\bin\x86_64-w64-mingw32-gcc.exe'
 $env:MATH_BANK_PAGE_FIT_OUTPUTS=Join-Path $PSScriptRoot 'synthetic'
 $env:MATH_BANK_PAGE_FIT_NATIVE_OUTPUTS=Join-Path $PSScriptRoot 'synthetic-native'
 if($Suite -eq 'structure'){
  & rustup.exe run $env:RUSTUP_TOOLCHAIN cargo test -p math-bank-render --test structured_document --locked --offline
 }elseif($Suite -eq 'fit'){
  & rustup.exe run $env:RUSTUP_TOOLCHAIN cargo test -p math-bank-render --test page_fit --locked --offline
 }elseif($Suite -eq 'all'){
  & rustup.exe run $env:RUSTUP_TOOLCHAIN cargo test -p math-bank-render --test structured_document --test page_fit --test export_adapter --locked --offline
 }elseif($Suite -eq 'fonts'){
  & rustup.exe run $env:RUSTUP_TOOLCHAIN cargo test -p math-bank-desktop --locked --offline --features development page_fit_ -- --nocapture
 }else{throw 'Unknown test suite'}
 if($LASTEXITCODE -ne 0){throw 'Print page fitting tests failed'}
}finally{Pop-Location;subst.exe R: /D}
