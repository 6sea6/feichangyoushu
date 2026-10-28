param([string]$Folder='native-app')
$ErrorActionPreference='Stop'
$w=$PSScriptRoot
$vite=$null
try { $null=Invoke-RestMethod 'http://127.0.0.1:5173/__math_bank_dev__' -TimeoutSec 2 } catch {
 $vite=Start-Process -FilePath 'C:\Users\MSI-NB\.cache\codex-runtimes\codex-primary-runtime\dependencies\node\bin\node.exe' -ArgumentList @('D:\实验\1\frontend\node_modules\vite\bin\vite.js','--host','127.0.0.1','--port','5173','--strictPort') -WorkingDirectory 'D:\实验\1\frontend' -WindowStyle Hidden -PassThru
 Start-Sleep -Seconds 1
}
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=9349'
$p=Start-Process -FilePath "$w\$Folder\feichang-math.exe" -WorkingDirectory 'D:\实验\1' -WindowStyle Hidden -PassThru -RedirectStandardError "$w\$Folder-stderr.log" -RedirectStandardOutput "$w\$Folder-stdout.log"
$p.Id | Set-Content "$w\native-pid.txt"
Write-Output "Isolated app PID $($p.Id), folder $Folder"
$p.WaitForExit()
Write-Output "Isolated app exit code $($p.ExitCode)"
if($vite -and -not $vite.HasExited){Stop-Process -Id $vite.Id}
