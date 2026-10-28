param([string]$Suite='core')
$ErrorActionPreference='Stop'
$project=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
if(Test-Path 'R:\'){throw 'R drive is in use'}
subst.exe R: $project
Push-Location R:\
try{
 $env:PATH='C:\mingw64\bin;'+$env:PATH
 $env:CARGO_TARGET_DIR='R:\.build\cargo-gnu'
 $env:RUSTUP_TOOLCHAIN='1.94.0-x86_64-pc-windows-gnu'
 $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER='R:\.build\gnu-linker.exe'
 $env:MATH_BANK_LINK_ROOT=$project
 $env:MATH_BANK_LINK_ALIAS='R:'
 $env:MATH_BANK_GNU_LINKER='C:\mingw64\bin\x86_64-w64-mingw32-gcc.exe'
 if($Suite -eq 'core'){
  & rustup.exe run $env:RUSTUP_TOOLCHAIN cargo test -p math-bank-core --lib print_content --locked --offline
 }elseif($Suite -eq 'typography'){
  & rustup.exe run $env:RUSTUP_TOOLCHAIN cargo test -p math-bank-render --test print_typography --locked --offline
 }else{
  & rustup.exe run $env:RUSTUP_TOOLCHAIN cargo test -p math-bank-render --test print_typography --test export_adapter --test page_fit --locked --offline
 }
 if($LASTEXITCODE -ne 0){throw 'Focused regression failed'}
}finally{Pop-Location;subst.exe R: /D}
