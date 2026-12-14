# 协作者克隆仓库后的一键开发环境检查与初始化脚本（兼容 Windows PowerShell 5.1）
param(
    [switch]$CheckOnly,
    [switch]$InstallToolchain,
    [switch]$ForceFrontend,
    [switch]$SkipFrontend,
    [switch]$SkipRustFetch,
    [string]$MinGWBin
)
$ErrorActionPreference = 'Stop'
$projectRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$toolchain = '1.94.0-x86_64-pc-windows-gnu'

. (Join-Path $PSScriptRoot 'gnu-workspace.ps1')

# 1. 探测基础工具
$nodeCmd = Get-Command node.exe -ErrorAction SilentlyContinue
$npmCmd = Get-Command npm.cmd -ErrorAction SilentlyContinue
$rustupCmd = Get-Command rustup.exe -ErrorAction SilentlyContinue
$nodeVersion = if ($nodeCmd) { (& $nodeCmd.Source --version) } else { $null }
$npmVersion = if ($npmCmd) { (& $npmCmd.Source --version) } else { $null }

$missingSteps = New-Object System.Collections.Generic.List[string]
if (-not $nodeCmd -or -not $npmCmd) {
    $missingSteps.Add('请安装 Node.js 20+（确保 node.exe 与 npm.cmd 在 PATH 中）。')
}

# 2. 检查并按需安装前端锁定依赖
$viteEntry = Join-Path $projectRoot 'frontend\node_modules\vite\bin\vite.js'
$tscEntry = Join-Path $projectRoot 'frontend\node_modules\typescript\bin\tsc'
$frontendDepsReady = (Test-Path -LiteralPath $viteEntry -PathType Leaf) -and (Test-Path -LiteralPath $tscEntry -PathType Leaf)

if ($npmCmd -and -not $CheckOnly -and -not $SkipFrontend -and ($ForceFrontend -or -not $frontendDepsReady)) {
    Write-Host '正在安装前端锁定依赖（npm --prefix frontend ci --ignore-scripts --no-audit --no-fund）...'
    & $npmCmd.Source --prefix (Join-Path $projectRoot 'frontend') ci --ignore-scripts --no-audit --no-fund
    if ($LASTEXITCODE -ne 0) {
        throw '前端依赖安装失败（npm ci 返回非零退出码）。'
    }
    $frontendDepsReady = (Test-Path -LiteralPath $viteEntry -PathType Leaf) -and (Test-Path -LiteralPath $tscEntry -PathType Leaf)
}
if (-not $frontendDepsReady) {
    $missingSteps.Add('请运行：npm --prefix frontend ci（或去掉 -CheckOnly / -SkipFrontend 重新运行本脚本）。')
}

# 3. 检查并按需安装锁定的 Rust GNU 工具链
$rustToolchainReady = $false
$rustVersion = $null
if (-not $rustupCmd) {
    $missingSteps.Add('请先安装 Rustup（https://rustup.rs/）。')
} else {
    $installedToolchains = & $rustupCmd.Source toolchain list
    $rustToolchainReady = ($LASTEXITCODE -eq 0) -and [bool]($installedToolchains -match [regex]::Escape($toolchain))
    if (-not $rustToolchainReady -and $InstallToolchain -and -not $CheckOnly) {
        Write-Host "正在安装锁定 Rust 工具链 $toolchain ..."
        & $rustupCmd.Source toolchain install $toolchain --profile minimal
        if ($LASTEXITCODE -ne 0) {
            throw "安装 Rust 工具链 $toolchain 失败。"
        }
        $installedToolchains = & $rustupCmd.Source toolchain list
        $rustToolchainReady = ($LASTEXITCODE -eq 0) -and [bool]($installedToolchains -match [regex]::Escape($toolchain))
    }
    if ($rustToolchainReady) {
        $rustVersion = (& $rustupCmd.Source run $toolchain rustc --version)
    } else {
        $missingSteps.Add("请安装锁定 Rust 工具链：rustup toolchain install $toolchain --profile minimal（或追加 -InstallToolchain 参数重新运行本脚本）。")
    }
}

# 4. 探测 MinGW-w64
$resolvedMinGW = $null
$mingwError = $null
try {
    $resolvedMinGW = Resolve-MinGWBin -MinGWBin $MinGWBin
} catch {
    $mingwError = $_.Exception.Message
    $missingSteps.Add($mingwError)
}

# 5. 检查并按需预热 Cargo 锁定缓存
$cargoCacheReady = $false
if ($rustToolchainReady) {
    Push-Location $projectRoot
    try {
        $prevErrorAction = $ErrorActionPreference
        $ErrorActionPreference = 'Continue'
        try {
            & $rustupCmd.Source run $toolchain cargo fetch --locked --offline 2>$null | Out-Null
            $cargoCacheReady = ($LASTEXITCODE -eq 0)
        } finally {
            $ErrorActionPreference = $prevErrorAction
        }
        if (-not $cargoCacheReady -and -not $CheckOnly -and -not $SkipRustFetch) {
            Write-Host "正在拉取 Cargo 锁定依赖缓存（$toolchain）..."
            & $rustupCmd.Source run $toolchain cargo fetch --locked
            if ($LASTEXITCODE -ne 0) {
                throw "预热 Cargo 依赖缓存失败（退出码：$LASTEXITCODE）。"
            }
            $ErrorActionPreference = 'Continue'
            try {
                & $rustupCmd.Source run $toolchain cargo fetch --locked --offline 2>$null | Out-Null
                $cargoCacheReady = ($LASTEXITCODE -eq 0)
            } finally {
                $ErrorActionPreference = $prevErrorAction
            }
        }
    } finally {
        Pop-Location
    }
    if (-not $cargoCacheReady) {
        $missingSteps.Add("请联网预热 Cargo 锁定缓存：rustup.exe run $toolchain cargo fetch --locked")
    }
} else {
    $missingSteps.Add("待安装 $toolchain 工具链后，运行：rustup.exe run $toolchain cargo fetch --locked")
}

# 6. 输出结构化状态报告
$ready = [bool]($nodeCmd -and $npmCmd -and $frontendDepsReady -and $rustToolchainReady -and $resolvedMinGW -and $cargoCacheReady)
$report = [pscustomobject][ordered]@{
    ready = $ready
    node = $nodeVersion
    npm = $npmVersion
    frontend_deps_ready = $frontendDepsReady
    rust_toolchain_ready = $rustToolchainReady
    rust = $rustVersion
    mingw_bin = $resolvedMinGW
    cargo_cache_ready = $cargoCacheReady
    missing_steps = @($missingSteps)
}
$report | ConvertTo-Json -Depth 4

if (-not $ready) {
    [Console]::Error.WriteLine("开发环境尚未完全就绪，请按以下步骤补齐缺失项：")
    foreach ($step in $missingSteps) {
        [Console]::Error.WriteLine("  - $step")
    }
    exit 1
}
