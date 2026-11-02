$ErrorActionPreference='Stop'
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$tool=Join-Path $root 'migration/convert-word-to-pdf.ps1'
$testDoc=(Get-ChildItem -LiteralPath (Join-Path $PSScriptRoot 'inputs') -Filter '*.docx' -File|Select-Object -First 1).FullName
$output=Join-Path $PSScriptRoot 'converted-week8'
$pdf=(Get-ChildItem -LiteralPath $output -Filter '*.pdf' -File|Select-Object -First 1).FullName
$before=(Get-FileHash -LiteralPath $pdf).Hash
$processes=@(Get-Process -Name wps -ErrorAction SilentlyContinue|ForEach-Object {$_.Id})
$caught=@()
try{& $tool -DocumentPath $testDoc -OutputDirectory $output;throw 'Expected duplicate guard'}catch{if($_.Exception.Message-notmatch'Output already exists'){throw};$caught+='duplicate-output'}
$text=Join-Path $PSScriptRoot 'inputs/not-word.txt';'Not a DOCX'|Set-Content -LiteralPath $text
try{& $tool -DocumentPath $text -OutputDirectory (Join-Path $PSScriptRoot 'rejected-output');throw 'Expected extension guard'}catch{if($_.Exception.Message-notmatch'Only DOCX'){throw};$caught+='unsupported-extension'}
try{& $tool -DocumentPath (Join-Path $PSScriptRoot 'missing.docx');throw 'Expected missing-file guard'}catch{if($_.Exception.Message-notmatch'not exist'){throw};$caught+='missing-file'}
if($before-ne(Get-FileHash -LiteralPath $pdf).Hash){throw 'Existing output was modified'}
$after=@(Get-Process -Name wps -ErrorAction SilentlyContinue|ForEach-Object {$_.Id})
if(Compare-Object $processes $after){throw 'Guard failures started or closed WPS'}
@{passed=$caught;existing_pdf_unchanged=$true;no_renderer_started=$true}|ConvertTo-Json|Set-Content -LiteralPath (Join-Path $PSScriptRoot 'guards.json') -Encoding UTF8
