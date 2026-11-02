$ErrorActionPreference='Stop'
$app=$null;$docs=$null;$doc=$null
try{
 $app=New-Object -ComObject KWPS.Application;$docs=$app.Documents
 if($app.Visible -or $docs.Count-ne 0){throw 'Not a private hidden session'}
 $app.AutomationSecurity=3;$app.DisplayAlerts=0
 $path=(Get-ChildItem -LiteralPath (Join-Path $PSScriptRoot 'inputs') -Filter '*.docx' -File|Select-Object -First 1).FullName
 $a=$false;$b=$true;$c=$false;$doc=$docs.Open([ref]$path,[ref]$a,[ref]$b,[ref]$c)
 @{documents=$docs.Count;visible=$app.Visible}|ConvertTo-Json|Set-Content -LiteralPath (Join-Path $PSScriptRoot 'hold-ready.json') -Encoding UTF8
 $watch=[Diagnostics.Stopwatch]::StartNew()
 while(-not(Test-Path -LiteralPath (Join-Path $PSScriptRoot 'release-hold'))-and $watch.Elapsed.TotalSeconds-lt 90){Start-Sleep -Milliseconds 200}
 @{documents=$docs.Count;read_only=$doc.ReadOnly;visible=$app.Visible}|ConvertTo-Json|Set-Content -LiteralPath (Join-Path $PSScriptRoot 'hold-after.json') -Encoding UTF8
}finally{
 if($doc){$noSave=0;$doc.Close([ref]$noSave)}
 if($app){$noSave=0;$app.Quit([ref]$noSave)}
 foreach($o in @($doc,$docs,$app)){if($o){try{[void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($o)}catch{}}}
}
