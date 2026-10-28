$ErrorActionPreference='Stop'
$project='D:\实验\1'
& subst.exe R: $project
try {
 $env:PATH='C:\mingw64\bin;'+$env:PATH
 $env:RUSTUP_TOOLCHAIN='1.94.0-x86_64-pc-windows-gnu'
 $env:CARGO_TARGET_DIR='R:\.build\cargo-gnu'
 $env:MATH_BANK_LINK_ROOT=$project
 $env:MATH_BANK_LINK_ALIAS='R:'
 $env:MATH_BANK_GNU_LINKER=(Get-Command x86_64-w64-mingw32-gcc.exe).Source
 $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER='R:\.build\gnu-linker.exe'
 $env:TAURI_CONFIG=Get-Content "$project\crates\desktop\tauri.dev.conf.json" -Raw
 Push-Location 'R:\'
 try {
  & cargo.exe test -p math-bank-core --locked --offline text_option_columns_reserve_real_cell_padding
  if($LASTEXITCODE -ne 0){throw 'Core padding test failed'}
  & cargo.exe test -p math-bank-desktop --lib --features development --locked --offline print_fonts::tests
  if($LASTEXITCODE -ne 0){throw 'Formula measurement tests failed'}
 } finally {Pop-Location}
} finally { & subst.exe R: /D }
