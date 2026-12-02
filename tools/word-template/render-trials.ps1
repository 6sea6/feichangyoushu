param([Parameter(Mandatory)][string]$Directory)
$ErrorActionPreference='Stop'
$known=@(Get-Process wps -ErrorAction SilentlyContinue | ForEach-Object Id)
$app=New-Object -ComObject KWPS.Application
$owned=$false
$discard=0
try {
    $private=@(Get-CimInstance Win32_Process -Filter "Name='wps.exe'" | Where-Object {
        $_.ProcessId -notin $known -and $_.CommandLine -match '(?i)/Automation' -and
        $_.ExecutablePath -ieq (Join-Path $app.Path 'wps.exe')
    })
    if ($app.Visible -or $app.Documents.Count -or !$private.Count) {throw 'Private WPS session unavailable'}
    $owned=$true
    $app.DisplayAlerts=0
    $app.AutomationSecurity=3
    if ($app.AutomationSecurity -ne 3) {throw 'Cannot disable macros'}
    $no=$false
    $ro=$true
    foreach ($file in (Get-ChildItem -LiteralPath $Directory -Filter '*.docx' -File)) {
        $path=$file.FullName
        $pdf=[IO.Path]::ChangeExtension($path,'pdf')
        $doc=$app.Documents.Open([ref]$path,[ref]$no,[ref]$ro,[ref]$no)
        try {
            if (!$doc.ReadOnly) {throw 'Expected read-only input'}
            $doc.Repaginate()
            $doc.ExportAsFixedFormat($pdf,17,$false,0)
        } finally {$doc.Close([ref]$discard)}
    }
} finally {
    if ($owned -and !$app.Visible -and !$app.Documents.Count) {$app.Quit([ref]$discard)}
}
