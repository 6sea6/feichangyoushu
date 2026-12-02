param([Parameter(Mandatory)][string]$Source, [Parameter(Mandatory)][string]$Target)
$ErrorActionPreference='Stop'
# Invoked only on an isolated local copy, by the 32-bit automation host.
$known=@(Get-Process wps -ErrorAction SilentlyContinue | ForEach-Object Id)
$app=New-Object -ComObject KWPS.Application
$owned=$false
$doc=$null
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
    $confirm=$false
    $readonly=$true
    $recent=$false
    $doc=$app.Documents.Open([ref]$Source,[ref]$confirm,[ref]$readonly,[ref]$recent)
    if (!$doc.ReadOnly) {throw 'Expected read-only input'}
    $doc.Repaginate()
    $doc.ExportAsFixedFormat([IO.Path]::ChangeExtension($Source,'pdf'),17,$false,0)
    $doc.SaveAs([string]$Target,16)
} finally {
    $discard=0
    if ($doc) {$doc.Close([ref]$discard)}
    if ($owned -and !$app.Visible -and !$app.Documents.Count) {$app.Quit([ref]$discard)}
}
