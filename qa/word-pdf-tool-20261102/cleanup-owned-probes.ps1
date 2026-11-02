$ErrorActionPreference='Stop'
$expected=@()
$probe=Get-Content -LiteralPath (Join-Path $PSScriptRoot 'probe-result.json') -Raw -Encoding UTF8|ConvertFrom-Json
$start=(Get-Item -LiteralPath (Join-Path $PSScriptRoot 'probe.ps1')).CreationTimeUtc
$end=(Get-Item -LiteralPath (Join-Path $PSScriptRoot 'probe-result.json')).LastWriteTimeUtc.AddSeconds(1)
foreach($entry in $probe.after_processes){if($entry.id -notin $probe.before_processes){$expected+=@{id=$entry.id;from=$start;until=$end}}}
$check=Get-Content -LiteralPath (Join-Path $PSScriptRoot 'check/renderer-check.json') -Raw -Encoding UTF8|ConvertFrom-Json
foreach($entry in $check.owned_processes){$at=if($entry.started_utc-is[DateTime]){$entry.started_utc.ToUniversalTime()}else{[DateTime]::Parse($entry.started_utc).ToUniversalTime()};$expected+=@{id=$entry.id;from=$at.AddMilliseconds(-1);until=$at.AddMilliseconds(1)}}
$stopped=@()
foreach($entry in $expected){
 $p=Get-Process -Id $entry.id -ErrorAction SilentlyContinue
 $c=Get-CimInstance Win32_Process -Filter ('ProcessId='+[int]$entry.id) -ErrorAction SilentlyContinue
 if($p -and $c -and $p.StartTime.ToUniversalTime()-ge$entry.from -and $p.StartTime.ToUniversalTime()-le$entry.until -and $c.ExecutablePath -ieq 'E:\WPS Office\12.1.0.29161\office6\wps.exe' -and $c.CommandLine-match'(?i)/Automation' -and $p.MainWindowHandle-eq[IntPtr]::Zero){Stop-Process -Id $entry.id;$stopped+=@($entry.id)}
}
@{stopped_owned_probe_processes=$stopped;original_background_processes_alive=@(14944,24772|Where-Object {Get-Process -Id $_ -ErrorAction SilentlyContinue})}|ConvertTo-Json|Set-Content -LiteralPath (Join-Path $PSScriptRoot 'probe-cleanup.json') -Encoding UTF8
