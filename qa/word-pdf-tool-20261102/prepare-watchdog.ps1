$ErrorActionPreference='Stop'
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$scratch=Join-Path $root ('.build/word-pdf-watchdog-'+[guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory((Join-Path $scratch 'word-pdf'))
Copy-Item -LiteralPath (Join-Path $root 'migration/convert-word-to-pdf.ps1') -Destination (Join-Path $scratch 'convert-word-to-pdf.ps1')
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'fixtures/stalled-worker.ps1') -Destination (Join-Path $scratch 'word-pdf/worker.ps1')
$scratch
