param([string]$Stage='after')
$ErrorActionPreference='Stop'
$destination=Join-Path $PSScriptRoot ('word-'+$Stage)
New-Item -ItemType Directory -Path $destination -Force | Out-Null
foreach($file in Get-ChildItem -LiteralPath (Join-Path $PSScriptRoot $Stage) -Filter '*.docx' -File){
 $pdf=Join-Path $destination ($file.BaseName+'.pdf')
 if(Test-Path -LiteralPath $pdf){continue}
 $app=$null;$doc=$null;$initial=-1
 try{
  $hash=(Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash
  $app=New-Object -ComObject Word.Application;$initial=$app.Documents.Count;$alerts=$app.DisplayAlerts;$security=$app.AutomationSecurity
  if($initial -eq 0){$app.Visible=$false};$app.DisplayAlerts=0;$app.AutomationSecurity=3
  $hostPath=$app.Path
  $doc=$app.Documents.Open($file.FullName,$false,$true,$false);$doc.Repaginate()
  $evidence=[ordered]@{input=$file.FullName;application_path=$hostPath;actual_host=$(if($hostPath -match '(?i)wps'){'WPS Office'}else{$app.Name});version=$app.Version;pages=$doc.ComputeStatistics(2);math=$doc.OMaths.Count;images=$doc.InlineShapes.Count;sha256=$hash;read_only=$true}
  $doc.ExportAsFixedFormat($pdf,17);$doc.Close(0);$doc=$null
  if($hash -ne (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash){throw 'Read-only source changed'}
  $evidence|ConvertTo-Json -Depth 5|Set-Content -LiteralPath (Join-Path $destination ($file.BaseName+'.json')) -Encoding utf8
  Write-Output ($file.BaseName+' | '+$evidence.pages+' pages | '+$evidence.actual_host)
 }finally{
  if($doc){try{$doc.Close(0)}catch{}}
  if($app){if($initial -eq 0){try{$app.Quit(0)}catch{}}else{try{$app.DisplayAlerts=$alerts;$app.AutomationSecurity=$security}catch{}}}
  [GC]::Collect();[GC]::WaitForPendingFinalizers()
 }
}
