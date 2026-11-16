# Dot-sourced by run-dev.ps1. The caller supplies project, frontendUrl and viteEntry.
function Test-DevelopmentPortListening {
    param([int]$Port)
    try {
        $listeners = [System.Net.NetworkInformation.IPGlobalProperties]::GetIPGlobalProperties().GetActiveTcpListeners()
        foreach ($ep in $listeners) {
            if ($ep.Port -eq $Port) { return $true }
        }
        return $false
    } catch {
        return $true
    }
}

function Get-DevelopmentServer {
    param([switch]$ReplaceSameProject)
    $port = ([Uri]$frontendUrl).Port
    if (-not (Test-DevelopmentPortListening -Port $port)) {
        return $null
    }
    $server = $null
    try { $server = Invoke-RestMethod "$frontendUrl/__math_bank_dev__" -TimeoutSec 2 -UseBasicParsing } catch {}
    if ($server -and $server.kind -eq 'math-bank-desktop-dev') {
        $sameProject = $false
        try {
            $sameProject = [string]::Equals([IO.Path]::GetFullPath([string]$server.project).TrimEnd('\'), $project.TrimEnd('\'), [StringComparison]::OrdinalIgnoreCase)
        } catch {}
        if (-not $sameProject) { throw 'The development port belongs to another project; its server has been left running.' }
        return $server
    }
    if (-not $ReplaceSameProject) { return $null }

    $owners = @(Get-NetTCPConnection -LocalPort $port -State Listen -ErrorAction SilentlyContinue | Select-Object -ExpandProperty OwningProcess -Unique)
    if (-not $owners.Count) { return $null }
    $processes = @()
    foreach ($ownerId in $owners) {
        $process = Get-CimInstance Win32_Process -Filter "ProcessId=$ownerId" -ErrorAction Stop
        # Only a direct invocation of this checkout's Vite entry is eligible.
        # Do not infer ownership from a shared node.exe or from the port alone.
        $arguments = @([regex]::Matches([string]$process.CommandLine, '"([^"]*)"|(\S+)') | ForEach-Object {
            if ($_.Groups[1].Success) { $_.Groups[1].Value } else { $_.Groups[2].Value }
        })
        $sameEntry = $false
        if ($arguments.Count -ge 2 -and [IO.Path]::GetFileName([string]$process.ExecutablePath) -eq 'node.exe' -and [IO.Path]::IsPathRooted($arguments[1])) {
            $sameEntry = [string]::Equals([IO.Path]::GetFullPath($arguments[1]), [IO.Path]::GetFullPath($viteEntry), [StringComparison]::OrdinalIgnoreCase)
        }
        if (-not $sameEntry) { throw "Port $port is occupied by an unverified server (PID $ownerId); it has been left running." }
        $processes += $process
    }

    # A local Vite dependency can also be invoked from another working directory.
    # Confirm that HTTP really serves this frontend before replacing anything.
    $token = [Guid]::NewGuid().ToString('N')
    $probeName = "__math_bank_owner_$token.txt"
    $probePath = Join-Path (Join-Path $project 'frontend') $probeName
    $probe = [IO.File]::Open($probePath, 'CreateNew', 'Write', 'Read')
    try {
        $bytes = [Text.Encoding]::ASCII.GetBytes($token)
        $probe.Write($bytes, 0, $bytes.Length)
    } finally { $probe.Dispose() }
    try {
        $content = $null
        try { $content = (Invoke-WebRequest "$frontendUrl/$probeName" -TimeoutSec 2 -UseBasicParsing).Content } catch {}
        if ([string]$content -cne $token) { throw "Port $port does not serve this project's frontend; its server has been left running." }
        # Verify all candidates again before stopping any of them (PID reuse/races).
        foreach ($process in $processes) {
            $current = Get-CimInstance Win32_Process -Filter "ProcessId=$($process.ProcessId)" -ErrorAction Stop
            if (-not $current -or $current.CreationDate -ne $process.CreationDate -or $current.CommandLine -cne $process.CommandLine) {
                throw 'The frontend process changed during verification. Please run the launcher again.'
            }
        }
        foreach ($process in $processes) {
            Write-Host "Replacing this project's unmarked Vite server (PID $($process.ProcessId)) with the desktop development server."
            Stop-Process -Id $process.ProcessId -ErrorAction Stop
            Wait-Process -Id $process.ProcessId -Timeout 5 -ErrorAction SilentlyContinue
        }
    } finally { Remove-Item -LiteralPath $probePath -ErrorAction SilentlyContinue }
    return $null
}
