param(
    [ValidateSet('msvc','gnu')][string]$Toolchain = 'gnu',
    [string]$MinGWBin
)
$ErrorActionPreference = 'Stop'
$projectRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$rustName = "1.94.0-x86_64-pc-windows-$Toolchain"
if (-not (Get-Command rustup.exe -ErrorAction SilentlyContinue)) { throw '缺少 Rustup 开发工具。' }
$installed = & rustup.exe toolchain list
if ($LASTEXITCODE -ne 0 -or -not ($installed -match [regex]::Escape($rustName))) {
    throw "缺少已锁定工具链 $rustName；开发机先运行 rustup toolchain install $rustName --profile minimal。"
}
$resolvedMinGW = $null
if ($Toolchain -eq 'msvc') {
    $linker = Get-Command link.exe -ErrorAction SilentlyContinue
    $compiler = Get-Command cl.exe -ErrorAction SilentlyContinue
    if (-not $linker -or -not $compiler -or $linker.Source -match '[\\/]Git[\\/]') {
        throw '缺少 MSVC C++ Build Tools 或当前不是 x64 Native Tools 开发终端。Git 的 link.exe 不能用于构建。请安装 Visual Studio 2022 C++ Build Tools 与 Windows SDK，再从 x64 Native Tools 终端运行构建脚本。'
    }
} else {
    . (Join-Path $PSScriptRoot 'gnu-workspace.ps1')
    # 使用统一探测逻辑解析 MinGW bin 目录，不强制预先将 C:\mingw64\bin 写入全局 PATH
    $resolvedMinGW = Resolve-MinGWBin -MinGWBin $MinGWBin
    $hasGcc = (Test-Path -LiteralPath (Join-Path $resolvedMinGW 'gcc.exe') -PathType Leaf) -or (Get-Command gcc.exe -ErrorAction SilentlyContinue)
    if (-not $hasGcc) {
        throw "GNU 构建需要在 MinGW 目录（$resolvedMinGW）或 PATH 中提供 gcc.exe。"
    }
}
if (-not (Get-Command node.exe -ErrorAction SilentlyContinue)) { throw '缺少 Node.js 20+（未找到 node.exe）。' }
if (-not (Get-Command npm.cmd -ErrorAction SilentlyContinue)) { throw '缺少仅供开发构建使用的 Node/npm。' }

# 检查前端依赖与 Cargo 锁定缓存是否就绪（只读探测，不改写进程外环境）
$frontendDepsReady = Test-Path -LiteralPath (Join-Path $projectRoot 'frontend\node_modules\vite\bin\vite.js') -PathType Leaf
$cargoCacheReady = $false
Push-Location $projectRoot
try {
    $prevErrorAction = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        & rustup.exe run $rustName cargo fetch --locked --offline 2>$null | Out-Null
        $cargoCacheReady = ($LASTEXITCODE -eq 0)
    } finally {
        $ErrorActionPreference = $prevErrorAction
    }
} finally {
    Pop-Location
}

[pscustomobject]@{
    toolchain = $rustName
    rust = (& rustup.exe run $rustName rustc --version)
    node = (& node.exe --version)
    npm = (& npm.cmd --version)
    platform = [System.Runtime.InteropServices.RuntimeInformation]::OSDescription
    mingw_bin = $resolvedMinGW
    frontend_deps_ready = $frontendDepsReady
    cargo_cache_ready = $cargoCacheReady
}
