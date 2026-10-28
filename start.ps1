param([switch]$NoBrowser)
$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath $PSScriptRoot
$taskExpectedData = if ($env:MATH_BANK_DATA_DIR) { [IO.Path]::GetFullPath($env:MATH_BANK_DATA_DIR) } else { Join-Path $PSScriptRoot 'data' }
$taskExpectedRevision = if (Test-Path -LiteralPath '.venv\Scripts\python.exe') {
    $taskRevisionOutput = & '.venv\Scripts\python.exe' -c 'from backend.runtime_revision import source_revision; print(source_revision())'
    if ($LASTEXITCODE -ne 0 -or "$taskRevisionOutput" -notmatch '^[0-9a-f]{64}$') { throw '无法核对程序版本，未复用现有服务。' }
    "$taskRevisionOutput".Trim()
} else { '' }
try {
    $taskHealthResponse = Invoke-WebRequest -UseBasicParsing -Uri 'http://127.0.0.1:8000/api/health' -TimeoutSec 2
    $taskExistingHealth = [Text.Encoding]::UTF8.GetString($taskHealthResponse.RawContentStream.ToArray()) | ConvertFrom-Json
} catch { $taskExistingHealth = $null }
if ($taskExistingHealth -and $taskExistingHealth.status -eq 'ok') {
    if ($taskExistingHealth.data_dir -ne $taskExpectedData) { throw '8000端口正在运行另一份题库，请先关闭那份题库的启动窗口。' }
    if ($taskExpectedRevision -and $taskExistingHealth.source_revision -eq $taskExpectedRevision) {
        Write-Host '本机斐常有数已在运行：http://127.0.0.1:8000'
        if (-not $NoBrowser) { Start-Process 'http://127.0.0.1:8000' }
        exit 0
    }
    # Only replace the same project's source server, never another application
    # or an unrelated Python process. The data directory was checked above.
    $taskListener = Get-NetTCPConnection -LocalPort 8000 -State Listen -ErrorAction Stop | Select-Object -First 1
    $taskServer = Get-CimInstance Win32_Process -Filter "ProcessId = $($taskListener.OwningProcess)"
    $taskServerParent = Get-CimInstance Win32_Process -Filter "ProcessId = $($taskServer.ParentProcessId)"
    $taskPythonPattern = [regex]::Escape((Join-Path $PSScriptRoot '.venv\Scripts\python.exe'))
    $taskServerArgs = 'uvicorn\s+backend\.main:app\s+--host\s+127\.0\.0\.1\s+--port\s+8000(?:\s|$)'
    $taskOwned = ($taskServer.CommandLine -match $taskPythonPattern -and $taskServer.CommandLine -match $taskServerArgs) -or
                 ($taskServer.CommandLine -match $taskServerArgs -and $taskServerParent.CommandLine -match $taskPythonPattern -and $taskServerParent.CommandLine -match $taskServerArgs)
    if (-not $taskOwned -or ($taskExistingHealth.project_dir -and $taskExistingHealth.project_dir -ne $PSScriptRoot)) {
        throw '检测到程序更新，但现有服务不是可安全替换的本项目源码服务；未停止任何进程。'
    }
    Write-Host '检测到程序文件更新，正在重新启动本项目题库服务……'
    Stop-Process -Id $taskServer.ProcessId -ErrorAction Stop
    for ($taskWait=0; $taskWait -lt 50; $taskWait++) {
        if (-not (Get-NetTCPConnection -LocalPort 8000 -State Listen -ErrorAction SilentlyContinue)) { break }
        Start-Sleep -Milliseconds 100
    }
    if (Get-NetTCPConnection -LocalPort 8000 -State Listen -ErrorAction SilentlyContinue) { throw '旧服务尚未释放端口，未启动第二份服务。' }
}
if (-not (Test-Path -LiteralPath '.venv\Scripts\python.exe')) {
    python -m venv .venv
    if ($LASTEXITCODE -ne 0) { throw '创建Python环境失败。' }
}
$taskRequirementsHash = (Get-FileHash -LiteralPath 'requirements.txt' -Algorithm SHA256).Hash
$taskInstalledHash = if (Test-Path -LiteralPath '.venv\requirements.sha256') { (Get-Content -LiteralPath '.venv\requirements.sha256' -Raw).Trim() } else { '' }
$taskImportErrorPolicy = $ErrorActionPreference
try {
    $ErrorActionPreference = 'Continue'
    & '.venv\Scripts\python.exe' -c 'import fastapi,uvicorn,multipart,docx,reportlab,PIL,bs4,svglib,pymupdf,latex2mathml,playwright' 2>$null
    $taskDependenciesReady = $LASTEXITCODE -eq 0
} finally { $ErrorActionPreference = $taskImportErrorPolicy }
if ($taskRequirementsHash -ne $taskInstalledHash -or -not $taskDependenciesReady) {
    & '.venv\Scripts\python.exe' -m pip install -r requirements.txt
    if ($LASTEXITCODE -ne 0) { throw 'Python依赖安装失败，请检查网络。' }
    Set-Content -LiteralPath '.venv\requirements.sha256' -Value $taskRequirementsHash -Encoding ascii
}
if (-not (Test-Path -LiteralPath 'frontend\dist\index.html')) {
    Push-Location frontend
    try {
        npm install
        if ($LASTEXITCODE -ne 0) { throw '前端依赖安装失败，请检查网络后重新双击启动器。' }
        npm run build
        if ($LASTEXITCODE -ne 0) { throw '前端构建失败，请检查报错后重新双击启动器。' }
    } finally { Pop-Location }
}
Write-Host '斐常有数即将启动：http://127.0.0.1:8000 （关闭本窗口即可停止）'
$taskBrowserScript = @'
for ($taskTry=0; $taskTry -lt 60; $taskTry++) {
    try {
        $taskHealthResponse = Invoke-WebRequest -UseBasicParsing -Uri 'http://127.0.0.1:8000/api/health' -TimeoutSec 1
        $taskHealth = [Text.Encoding]::UTF8.GetString($taskHealthResponse.RawContentStream.ToArray()) | ConvertFrom-Json
        if ($taskHealth.status -eq 'ok' -and $taskHealth.data_dir -eq '{{DATA_DIR}}') { Start-Process 'http://127.0.0.1:8000'; break }
    } catch {}
    Start-Sleep -Milliseconds 500
}
'@
if (-not $NoBrowser) {
    $taskBrowserScript = $taskBrowserScript.Replace('{{DATA_DIR}}', $taskExpectedData.Replace("'", "''"))
    $taskEncodedScript = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($taskBrowserScript))
    Start-Process powershell -ArgumentList '-NoProfile','-EncodedCommand',$taskEncodedScript -WindowStyle Hidden
}
& '.venv\Scripts\python.exe' -m uvicorn backend.main:app --host 127.0.0.1 --port 8000
