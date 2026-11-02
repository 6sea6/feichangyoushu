param([Parameter(Mandatory=$true)][string]$ConfigPath)
$ErrorActionPreference='Stop'
$c=Get-Content -LiteralPath $ConfigPath -Raw -Encoding UTF8|ConvertFrom-Json
$before=@(Get-Process -Name wps -ErrorAction SilentlyContinue|ForEach-Object {$_.Id})
$app=New-Object -ComObject KWPS.Application
if($app.Visible -or $app.Documents.Count-ne 0){throw 'Not a private hidden test renderer'}
$owned=@(Get-CimInstance Win32_Process -Filter "Name='wps.exe'"|Where-Object {$_.ProcessId-notin$before -and $_.CommandLine-match'(?i)/Automation'}|ForEach-Object {$p=Get-Process -Id $_.ProcessId;@{id=$p.Id;exe=$_.ExecutablePath;started_utc=$p.StartTime.ToUniversalTime().ToString('o')}})
@{stage='intentional-test-stall';owned_processes=$owned}|ConvertTo-Json -Depth 5|Set-Content -LiteralPath (Join-Path $c.job 'progress.json') -Encoding UTF8
Start-Sleep -Seconds 40
