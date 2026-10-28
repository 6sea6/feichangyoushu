param([Parameter(Mandatory)][string]$InputFile)
$ErrorActionPreference='Stop'
$copy=Join-Path ([IO.Path]::GetTempPath()) ('print-line-measure-'+[guid]::NewGuid().ToString('N')+'.docx')
Copy-Item -LiteralPath $InputFile -Destination $copy
$app=$null;$doc=$null;$initial=-1
try{
 $app=New-Object -ComObject Word.Application
 $initial=$app.Documents.Count;$alerts=$app.DisplayAlerts
 if($initial -eq 0){$app.Visible=$false};$app.DisplayAlerts=0
 $doc=$app.Documents.Open($copy,$false,$true,$false);$doc.Repaginate()
 $rows=@()
 foreach($p in $doc.Paragraphs){
  $r=$p.Range.Duplicate;$r.Collapse(1)
  $last=$p.Range.Duplicate;$last.Start=$last.End-1
  $rows+=,[ordered]@{text=$p.Range.Text.Trim();page=$r.Information(3);y=$r.Information(6);line=$p.LineSpacing;before=$p.SpaceBefore;after=$p.SpaceAfter;style=$p.Style.NameLocal;size=$p.Range.Font.Size;mark_size=$last.Font.Size;table=$r.Information(12);keep=$p.KeepWithNext;lines=$p.Range.ComputeStatistics(1)}
 }
 $rows | ConvertTo-Json -Depth 4
}finally{
 if($doc){try{$doc.Close(0)}catch{}}
 if($app){if($initial -eq 0){try{$app.Quit(0)}catch{}}else{try{$app.DisplayAlerts=$alerts}catch{}}}
}
