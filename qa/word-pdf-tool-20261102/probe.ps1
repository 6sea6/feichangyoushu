$ErrorActionPreference='Stop'
$app=$null;$docs=$null;$owned=$false
$before=@(Get-Process -Name wps,WINWORD -ErrorAction SilentlyContinue|ForEach-Object {$_.Id})
try {
 $app=New-Object -ComObject KWPS.Application
 $docs=$app.Documents
 $result=[ordered]@{application=$app.Name;path=$app.Path;version=$app.Version;visible=$app.Visible;documents=$docs.Count;before_processes=$before;after_processes=@(Get-Process -Name wps,WINWORD -ErrorAction SilentlyContinue|ForEach-Object {[ordered]@{id=$_.Id;window=$_.MainWindowHandle.ToInt64()}})}
 try{$result.hwnd=$app.Hwnd}catch{$result.hwnd_error=$_.Exception.Message}
 $owned=($docs.Count -eq 0 -and -not $app.Visible)
 $result|ConvertTo-Json -Depth 5|Set-Content -LiteralPath (Join-Path $PSScriptRoot 'probe-result.json') -Encoding UTF8
} finally {
 if($owned -and $null-ne$app){try{$app.Quit(0)}catch{}}
 foreach($o in @($docs,$app)){if($null-ne$o){try{[void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($o)}catch{}}}
}
