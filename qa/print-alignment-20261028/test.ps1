param([string]$Suite='focused')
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
 if($Suite -eq 'focused'){
  & rustup.exe run $env:RUSTUP_TOOLCHAIN cargo test -p math-bank-render --test print_alignment --locked --offline
 }elseif($Suite -eq 'all'){
  & rustup.exe run $env:RUSTUP_TOOLCHAIN cargo test -p math-bank-render --test print_alignment --test structured_document --test export_adapter --test page_fit --locked --offline
  if($LASTEXITCODE -ne 0){throw 'Render alignment tests failed'}
  & rustup.exe run $env:RUSTUP_TOOLCHAIN cargo test -p math-bank-core --lib print_rules::figure_flow --locked --offline
 }elseif($Suite -eq 'core'){
  & rustup.exe run $env:RUSTUP_TOOLCHAIN cargo test -p math-bank-core --lib print_rules::figure_flow --locked --offline
 }else{throw 'Unknown suite'}
 if($LASTEXITCODE -ne 0){throw 'Print alignment tests failed'}
}finally{Pop-Location;subst.exe R: /D}
