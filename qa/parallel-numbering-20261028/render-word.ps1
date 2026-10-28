param([Parameter(Mandatory)][string]$InputFile,[string]$ReviewName='word')
$ErrorActionPreference='Stop'
$output=Join-Path $PSScriptRoot ($ReviewName+'.pdf')
if(Test-Path -LiteralPath $output){throw 'Word review output already exists'}
$temporary=Join-Path ([IO.Path]::GetTempPath()) ('print-fit-word-'+[guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $temporary | Out-Null
$copy=Join-Path $temporary 'review.docx'
Copy-Item -LiteralPath $InputFile -Destination $copy
$app=$null;$doc=$null;$initial=-1
try{
 $app=New-Object -ComObject Word.Application
 $initial=$app.Documents.Count;$alerts=$app.DisplayAlerts
 if($initial -eq 0){$app.Visible=$false};$app.DisplayAlerts=0
 $doc=$app.Documents.Open($copy,$false,$true,$false);$doc.Repaginate()
 $questions=@();$captions=@()
 foreach($p in $doc.Paragraphs){
  $text=$p.Range.Text.Trim();$range=$p.Range.Duplicate;$range.Collapse(1)
  if($text -match '^\d+\. '){$questions+=,[ordered]@{text=$text;page=$range.Information(3);y=$range.Information(6)}}
  if($text -match ('^'+[char]0x7b2c+'\s*\d+\s*'+[char]0x9898)){$captions+=,[ordered]@{text=$text;page=$range.Information(3);y=$range.Information(6)}}
 }
 $pictures=@();foreach($picture in $doc.InlineShapes){$range=$picture.Range.Duplicate;$range.Collapse(1);$pictures+=,[ordered]@{alt=$picture.AlternativeText;page=$range.Information(3);y=$range.Information(6);width_pt=$picture.Width;height_pt=$picture.Height}}
 $evidence=[ordered]@{source_sha256=(Get-FileHash -LiteralPath $copy -Algorithm SHA256).Hash;application=$app.Name;application_path=$app.Path;version=$app.Version;actual_host=$(if($app.Path -match '(?i)wps'){'WPS Office'}else{$app.Name});pages=$doc.ComputeStatistics(2);questions=$questions;captions=$captions;pictures=$pictures;source_opened_read_only=$true}
 $doc.ExportAsFixedFormat($output,17)
 $evidence | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $PSScriptRoot ($ReviewName+'-evidence.json')) -Encoding UTF8
 [pscustomobject]@{Pages=$evidence.pages;Pictures=$pictures.Count;Host=$evidence.actual_host;Pdf=$output}
}finally{
 if($doc){try{$doc.Close(0)}catch{}}
 if($app){if($initial -eq 0){try{$app.Quit(0)}catch{}}else{try{$app.DisplayAlerts=$alerts}catch{}}}
}
