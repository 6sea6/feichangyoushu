param(
    [Parameter(Mandatory)][string]$BuildResult,
    [Parameter(Mandatory)][string]$InstallationResult,
    [Parameter(Mandatory)][string]$OutputDirectory
)
$ErrorActionPreference = 'Stop'
$build = Get-Content -LiteralPath $BuildResult -Raw | ConvertFrom-Json
$installation = Get-Content -LiteralPath $InstallationResult -Raw | ConvertFrom-Json
$executableRaw = [string]$installation.executable
if ([string]::IsNullOrWhiteSpace($executableRaw) -or -not [IO.Path]::IsPathRooted($executableRaw)) { throw 'Use the verified isolated test installation.' }
$executable = [IO.Path]::GetFullPath($executableRaw)
$installDir = [IO.Path]::GetDirectoryName($executable)
if ($build.app_identifier -ne 'cn.feichang.mathbank.test' -or
    $installation.status -ne 'passed-local-prototype-install-tests' -or
    [IO.Path]::GetFileName($executable) -ine 'feichang-math-test-install.exe' -or
    $installDir.TrimEnd('\') -ine ([string]$build.permitted_install_directory).TrimEnd('\') -or
    -not (Test-Path -LiteralPath $executable -PathType Leaf)) { throw 'Use the verified isolated test installation.' }
if ((Get-FileHash -LiteralPath $executable).Hash.ToLowerInvariant() -ne $build.nsis_payload_sha256) { throw 'Installed test executable changed.' }
if (-not [IO.Path]::IsPathRooted($OutputDirectory) -or (Test-Path -LiteralPath $OutputDirectory)) { throw 'Use a new absolute synthetic business output directory.' }
$process = Start-Process -FilePath $executable -ArgumentList @('--prototype-business',('"'+$OutputDirectory+'"')) -WorkingDirectory $installDir -WindowStyle Hidden -PassThru
if (-not $process.WaitForExit(120000)) { $process.Kill(); throw 'Installed learning business timed out.' }
if ($process.ExitCode -ne 0) { throw ('Installed learning business failed: '+$process.ExitCode) }
$result = Get-Content -LiteralPath (Join-Path $OutputDirectory 'business-smoke.json') -Raw | ConvertFrom-Json
if ($result.status -ne 'succeeded' -or $result.source_revision -ne $installation.source_revision -or
    $result.result.business.ok -ne $true -or $result.result.business.app.packaged_protocol -ne $true -or
    $result.result.isolated_write.denied -ne $true -or @($result.result.business.fetches).Count -ne 0) { throw 'Native learning business report did not pass.' }
[ordered]@{
    status = 'passed-installed-learning-business'
    source_revision = $result.source_revision
    executable = $executable
    installed_sha256 = $build.nsis_payload_sha256
    synthetic_workspace = (Join-Path $OutputDirectory 'workspace')
    native_commands_exercised = @($result.result.business.ipc_transport_calls | Sort-Object -Unique)
    scope = 'actual installed native IPC and isolated synthetic workspace; no full course import/export or manual visual acceptance'
} | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $OutputDirectory 'installed-business-verification.json') -Encoding utf8
