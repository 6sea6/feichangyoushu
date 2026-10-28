param([ValidateSet('msvc','gnu')][string]$Toolchain = 'msvc')
$ErrorActionPreference = 'Stop'
$rustName = "1.94.0-x86_64-pc-windows-$Toolchain"
if (-not (Get-Command rustup.exe -ErrorAction SilentlyContinue)) { throw '缺少 Rustup 开发工具。' }
$installed = & rustup.exe toolchain list
if ($LASTEXITCODE -ne 0 -or -not ($installed -match [regex]::Escape($rustName))) {
    throw "缺少已锁定工具链 $rustName；开发机先运行 rustup toolchain install $rustName --profile minimal。"
}
if ($Toolchain -eq 'msvc') {
    $linker = Get-Command link.exe -ErrorAction SilentlyContinue
    $compiler = Get-Command cl.exe -ErrorAction SilentlyContinue
    if (-not $linker -or -not $compiler -or $linker.Source -match '[\\/]Git[\\/]') {
        throw '缺少 MSVC C++ Build Tools 或当前不是 x64 Native Tools 开发终端。Git 的 link.exe 不能用于构建。请安装 Visual Studio 2022 C++ Build Tools 与 Windows SDK，再从 x64 Native Tools 终端运行构建脚本。'
    }
} else {
    if (-not (Get-Command gcc.exe -ErrorAction SilentlyContinue)) { throw 'GNU 补充验证需要 MinGW-w64 gcc 在 PATH 中。' }
}
if (-not (Get-Command npm.cmd -ErrorAction SilentlyContinue)) { throw '缺少仅供开发构建使用的 Node/npm。' }
[pscustomobject]@{
    toolchain = $rustName
    rust = (& rustup.exe run $rustName rustc --version)
    node = (& node.exe --version)
    npm = (& npm.cmd --version)
    platform = [System.Runtime.InteropServices.RuntimeInformation]::OSDescription
}
