$ErrorActionPreference = 'Stop'
$repository = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..'))
. (Join-Path $repository 'migration\development-server.ps1')
$node = (Get-Command node.exe -ErrorAction Stop).Source
$viteEntry = Join-Path $repository 'frontend\node_modules\vite\bin\vite.js'
$temporary = Join-Path ([IO.Path]::GetTempPath()) ('math-bank-server-test-' + [Guid]::NewGuid().ToString('N'))
$project = Join-Path $temporary ('project ' + [char]0x4e2d + [char]0x6587)
$frontend = Join-Path $project 'frontend'
New-Item -ItemType Directory -Path $frontend -Force | Out-Null
[IO.File]::WriteAllText((Join-Path $frontend 'index.html'), '<!doctype html><title>Independent frontend</title>')
$other = Join-Path $temporary 'other-frontend'
New-Item -ItemType Directory -Path $other | Out-Null
[IO.File]::WriteAllText((Join-Path $other 'index.html'), '<!doctype html><title>Other frontend</title>')
$fixture = Join-Path $temporary 'fixture.cjs'
[IO.File]::WriteAllText($fixture, @'
const http=require('node:http');
http.createServer((req,res)=>{
 if(process.argv[4]==='unmarked'){res.setHeader('Content-Type','text/html');res.end('<!doctype html><title>Unmarked service</title>');return;}
 res.setHeader('Content-Type','application/json; charset=utf-8');
 res.end(JSON.stringify({kind:'math-bank-desktop-dev',project:process.argv[3],pid:process.pid}));
}).listen(Number(process.argv[2]),'127.0.0.1');
'@)
$children = @()
function Assert($condition, $message) { if (-not $condition) { throw $message } }
function Start-Fixture([string]$kind, [string]$servedRoot) {
    $listener = New-Object Net.Sockets.TcpListener([Net.IPAddress]::Loopback, 0)
    $listener.Start(); $port = $listener.LocalEndpoint.Port; $listener.Stop()
    $script:frontendUrl = "http://127.0.0.1:$port"
    $arguments = if ($kind -eq 'vite') {
        @(('"' + $viteEntry + '"'), ('"' + $servedRoot + '"'), '--host', '127.0.0.1', '--port', $port, '--strictPort', '--configLoader', 'native')
    } else { @(('"' + $fixture + '"'), $port, ('"' + $servedRoot + '"'), $kind) }
    $process = Start-Process -FilePath $node -ArgumentList $arguments -WorkingDirectory $temporary -WindowStyle Hidden -PassThru -RedirectStandardOutput (Join-Path $temporary "$port.log") -RedirectStandardError (Join-Path $temporary "$port.error.log")
    $script:children += $process
    $deadline = [DateTime]::UtcNow.AddSeconds(15)
    while ($true) {
        try { $null = Invoke-WebRequest $frontendUrl -TimeoutSec 1 -UseBasicParsing; break } catch {}
        if ($process.HasExited -or [DateTime]::UtcNow -gt $deadline) { throw "Fixture server failed: $(Get-Content (Join-Path $temporary "$port.error.log") -Raw)" }
        Start-Sleep -Milliseconds 100
    }
    return $process
}
try {
    $own = Start-Fixture 'vite' $frontend
    Assert ($null -eq (Get-DevelopmentServer)) 'Reading an unmarked server must not mutate it'
    Assert (-not $own.HasExited) 'Read-only identification stopped a server'
    Assert ($null -eq (Get-DevelopmentServer -ReplaceSameProject)) 'Replacement must request a fresh marked server'
    $own.Refresh(); Assert $own.HasExited 'Verified same-project Vite was not stopped'
    Assert (-not @(Get-ChildItem $frontend -Filter '__math_bank_owner_*.txt').Count) 'Ownership probe was not removed'

    $foreign = Start-Fixture 'vite' $other
    $rejected = $false
    try { $null = Get-DevelopmentServer -ReplaceSameProject } catch { $rejected = $_.Exception.Message -like '*does not serve*' }
    Assert $rejected 'Using this Vite dependency from a different root must be rejected'
    $foreign.Refresh(); Assert (-not $foreign.HasExited) 'Another frontend was stopped'

    $marked = Start-Fixture 'marked' $project
    $identity = Get-DevelopmentServer -ReplaceSameProject
    Assert ($identity.pid -eq $marked.Id) 'Marked same-project server was not reused'
    $marked.Refresh(); Assert (-not $marked.HasExited) 'Marked server was stopped'

    $different = Start-Fixture 'marked' $other
    $rejected = $false
    try { $null = Get-DevelopmentServer -ReplaceSameProject } catch { $rejected = $_.Exception.Message -like '*another project*' }
    Assert $rejected 'A marker from another project must be rejected'
    $different.Refresh(); Assert (-not $different.HasExited) 'A foreign marked server was stopped'

    $unknown = Start-Fixture 'unmarked' $project
    $rejected = $false
    try { $null = Get-DevelopmentServer -ReplaceSameProject } catch { $rejected = $_.Exception.Message -like '*unverified server*' }
    Assert $rejected 'An unknown Node service must be rejected before creating a probe'
    $unknown.Refresh(); Assert (-not $unknown.HasExited) 'An unknown service was stopped'
    Assert (-not @(Get-ChildItem $frontend -Filter '__math_bank_owner_*.txt').Count) 'A rejected server left a probe file'
    Write-Host 'PASS same-project recovery, different-root and unknown-process protection, Unicode marker reuse, and foreign marker protection'
} finally {
    foreach ($process in $children) { $process.Refresh(); if (-not $process.HasExited) { Stop-Process -Id $process.Id; $process.WaitForExit() } }
    # Keep fixture logs for diagnostics; tests never open a question workspace.
    Write-Host "Independent fixture logs: $temporary"
}
