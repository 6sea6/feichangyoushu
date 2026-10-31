param([Parameter(Mandatory)][string]$InputFile,[Parameter(Mandatory)][string]$Output)
$ErrorActionPreference='Stop'
$reviewCopy=Join-Path (Split-Path $Output) 'render-copy.docx'
Copy-Item -LiteralPath $InputFile -Destination $reviewCopy
$app=$null;$doc=$null;$initial=-1;$alerts=$null
try {
 $app=New-Object -ComObject Word.Application
 $initial=$app.Documents.Count;$alerts=$app.DisplayAlerts
 if($initial -eq 0){$app.Visible=$false};$app.DisplayAlerts=0
 $missing=[Type]::Missing
 $doc=$app.Documents.Open($reviewCopy,$false,$true,$false,$missing,$missing,$missing,$missing,$missing,$missing,$missing,$false)
 $doc.Repaginate()
 $found=@()
 foreach($p in $doc.Paragraphs){
  $t=$p.Range.Text.Trim()
  if($t -match '^(1|8|76|102|116)\. '){$range=$p.Range.Duplicate;$range.Collapse(1);$found+=,[ordered]@{text=$t.Substring(0,[Math]::Min(180,$t.Length));page=$range.Information(3);y=$range.Information(6)}}
 }
 $proof=[ordered]@{application=$app.Name;application_path=$app.Path;version=$app.Version;host=$(if($app.Path -match '(?i)wps'){'WPS Office'}else{$app.Name});pages=$doc.ComputeStatistics(2);editable_math_count=$doc.OMaths.Count;selected_paragraphs=$found;read_only=$true}
 $doc.ExportAsFixedFormat($Output,17)
 $proof | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path (Split-Path $Output) 'word-render-proof.json') -Encoding utf8
 $proof | ConvertTo-Json -Depth 6
} finally {
 if($doc){try{$doc.Close(0)}catch{}}
 if($app){if($initial -eq 0){try{$app.Quit(0)}catch{}}else{try{$app.DisplayAlerts=$alerts}catch{}}}
}
