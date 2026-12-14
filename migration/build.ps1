param(
    [ValidateSet('Test','Prototype','Candidate','Release')][string]$Mode = 'Test',
    [ValidateSet('msvc','gnu')][string]$Toolchain = 'gnu',
    [string]$OutputDirectory,
    [switch]$Offline,
    [string]$MinGWBin
)
$ErrorActionPreference = 'Stop'
$projectRoot = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
if ($Mode -in @('Candidate','Release')) {
    if ($Toolchain -ne 'gnu') { throw '个人版安装包使用已锁定 GNU 路线。' }
    if (-not $OutputDirectory) { throw '安装包必须显式指定绝对输出目录。' }
    $installerParams = @{ OutputDirectory = $OutputDirectory; Candidate = ($Mode -eq 'Candidate'); Offline = [bool]$Offline }
    if (-not [string]::IsNullOrWhiteSpace($MinGWBin)) { $installerParams.MinGWBin = $MinGWBin }
    & (Join-Path $PSScriptRoot 'build-personal-installer.ps1') @installerParams
    return
}
if ($Toolchain -eq 'gnu' -and -not [string]::IsNullOrWhiteSpace($MinGWBin)) {
    & (Join-Path $PSScriptRoot 'preflight.ps1') -Toolchain $Toolchain -MinGWBin $MinGWBin
} else {
    & (Join-Path $PSScriptRoot 'preflight.ps1') -Toolchain $Toolchain
}
$rustName = "1.94.0-x86_64-pc-windows-$Toolchain"
$cargoArguments = @('--locked')
if ($Offline) { $cargoArguments += '--offline' }
$checks = {
    $env:MATH_BANK_PDFIUM_DIRECTORY = Join-Path $projectRoot 'crates\desktop\resources\pdfium'
    $env:MATH_BANK_FONT_DIRECTORY = Join-Path $projectRoot 'crates\desktop\resources\fonts'
    # math-bank-core 的 #[ignore] 测试均为需外部 QA 环境变量的手动探针，常规测试不启用 --include-ignored
    & rustup.exe run $rustName cargo test -p math-bank-core @cargoArguments
    if ($LASTEXITCODE -ne 0) { throw 'Rust core 隔离测试失败。' }
    & rustup.exe run $rustName cargo test -p math-bank-render @cargoArguments -- --include-ignored
    if ($LASTEXITCODE -ne 0) { throw 'Rust render 隔离测试失败。' }
    # crates/desktop/build.rs 在非 development 模式下需要读取 frontend/dist，须先构建前端
    & (Join-Path $PSScriptRoot 'build-frontend.ps1') -Offline:$Offline
    & rustup.exe run $rustName cargo test -p math-bank-desktop --lib @cargoArguments
    if ($LASTEXITCODE -ne 0) { throw '桌面来源隔离测试失败。' }
    & (Join-Path $PSScriptRoot 'check.ps1') -Module Service
    if ($LASTEXITCODE -ne 0) { throw 'TypeScript service cancellation checks failed.' }
    if ($Mode -eq 'Prototype') {
        if (-not $OutputDirectory -or $OutputDirectory -notmatch '^(?:[A-Za-z]:[\\/]|\\\\[^\\]+\\[^\\]+)') {
            throw '原型必须显式指定新的绝对输出目录。'
        }
        if (Test-Path -LiteralPath $OutputDirectory) { throw '原型输出目录必须不存在。' }
        & rustup.exe run $rustName cargo build -p math-bank-desktop @cargoArguments
        if ($LASTEXITCODE -ne 0) { throw '桌面原型构建失败。' }
        $targetRoot = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $projectRoot 'target' }
        $executable = Join-Path $targetRoot 'debug\feichang-math.exe'
        $process = Start-Process -FilePath $executable -ArgumentList @('--prototype-exports', ('"' + $OutputDirectory + '"')) -WindowStyle Hidden -PassThru
        if (-not $process.WaitForExit(30000)) { Stop-Process -Id $process.Id; throw '导出原型超时。' }
        if ($process.ExitCode -ne 0) { throw '导出原型生成失败。' }
        foreach ($probe in @(
            @('--prototype-fonts', 'directwrite-fonts.json'),
            @('--prototype-bundled-fonts', 'directwrite-bundled-fonts.json')
        )) {
            $process = Start-Process -FilePath $executable -ArgumentList @($probe[0], ('"' + (Join-Path $OutputDirectory $probe[1]) + '"')) -WindowStyle Hidden -PassThru
            if (-not $process.WaitForExit(30000)) { Stop-Process -Id $process.Id; throw '字体原型探针超时。' }
            if ($process.ExitCode -ne 0) { throw 'DirectWrite 原型探针失败。' }
        }
        $process = Start-Process -FilePath $executable -ArgumentList @('--prototype-pdf', ('"' + $OutputDirectory + '"')) -WindowStyle Hidden -PassThru
        if (-not $process.WaitForExit(120000)) {
            Stop-Process -Id $process.Id
            throw 'PDF 原型整体超时。'
        }
        if ($process.ExitCode -ne 0) { throw 'PDF 原型失败，请检查 prototype-result.json。' }
        Write-Output "原型输出：$OutputDirectory；文件生成不是实际渲染验收。"
    }
}
if($Toolchain -eq 'gnu'){
    . (Join-Path $PSScriptRoot 'gnu-workspace.ps1')
    Invoke-GnuWorkspace -ProjectRoot $projectRoot -MinGWBin $MinGWBin -Action $checks
}else{
    Push-Location $projectRoot
    try{& $checks}finally{Pop-Location}
}
