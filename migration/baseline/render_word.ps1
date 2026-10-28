param(
    [Parameter(Mandatory = $true)][string]$DocumentPath,
    [Parameter(Mandatory = $true)][string]$OutputDirectory
)
$ErrorActionPreference = 'Stop'
$baselineInputPath = (Resolve-Path -LiteralPath $DocumentPath).Path
$baselineOutputRoot = [System.IO.Path]::GetFullPath($OutputDirectory)
if (Test-Path -LiteralPath $baselineOutputRoot) { throw 'OutputDirectory must be new.' }
$baselineSourceHash = (Get-FileHash -LiteralPath $baselineInputPath -Algorithm SHA256).Hash
New-Item -ItemType Directory -Path $baselineOutputRoot | Out-Null
$baselineApp = $null
$baselineDoc = $null
$baselineRange = $null
$baselineFind = $null
$baselineExistingDocuments = 0
try {
    $baselineApp = New-Object -ComObject Word.Application
    $baselineExistingDocuments = $baselineApp.Documents.Count
    $baselinePreviousAlerts = $baselineApp.DisplayAlerts
    $baselinePreviousSecurity = $baselineApp.AutomationSecurity
    if ($baselineExistingDocuments -eq 0) { $baselineApp.Visible = $false }
    $baselineApp.DisplayAlerts = 0
    $baselineApp.AutomationSecurity = 3
    $baselineDoc = $baselineApp.Documents.Open($baselineInputPath, $false, $true, $false)
    $baselineMathCountBefore = $baselineDoc.OMaths.Count
    if ($baselineMathCountBefore -le 0) { throw 'Native Word did not load editable equations.' }
    $baselinePageCount = $baselineDoc.ComputeStatistics(2)
    $baselinePdfPath = Join-Path $baselineOutputRoot 'word-native.pdf'
    $baselineDoc.ExportAsFixedFormat($baselinePdfPath, 17)
    $baselineRange = $baselineDoc.OMaths.Item(1).Range.Duplicate
    $baselineOriginalEquation = $baselineRange.Text
    $baselineEditableRange = $null
    for ($baselineCharacterIndex = 1; $baselineCharacterIndex -le $baselineRange.Characters.Count; $baselineCharacterIndex++) {
        $baselineCandidateRange = $baselineRange.Characters.Item($baselineCharacterIndex)
        if ($baselineCandidateRange.Text -match '^[A-Za-z0-9]$') {
            $baselineEditableRange = $baselineCandidateRange
            break
        }
    }
    if ($null -eq $baselineEditableRange) { throw ('No editable letter or digit in first native equation: ' + $baselineOriginalEquation) }
    $baselineOriginalToken = $baselineEditableRange.Text
    $baselineEditableRange.Text = 'z'
    $baselineMathCountAfter = $baselineDoc.OMaths.Count
    if ($baselineMathCountAfter -ne $baselineMathCountBefore) { throw 'Editing variable changed native equation count.' }
    $baselineEditedEquation = $baselineDoc.OMaths.Item(1).Range.Text
    if ($baselineEditedEquation -eq $baselineOriginalEquation -or -not $baselineEditedEquation.Contains('z')) {
        throw 'Native formula edit did not take effect.'
    }
    $baselineCopyPath = Join-Path $baselineOutputRoot 'editable-equation-proof.docx'
    $baselineDoc.SaveAs2($baselineCopyPath, 16)
    $baselineEvidence = [ordered]@{
        application = $baselineApp.Name
        application_path = $baselineApp.Path
        actual_host = $(if ($baselineApp.Path -match '(?i)wps') { 'WPS Office' } else { $baselineApp.Name })
        version = $baselineApp.Version
        build = $baselineApp.Build
        source_sha256_before = $baselineSourceHash
        source_sha256_after = (Get-FileHash -LiteralPath $baselineInputPath -Algorithm SHA256).Hash
        source_opened_read_only = $true
        page_count = $baselinePageCount
        native_equation_count_before = $baselineMathCountBefore
        native_equation_count_after = $baselineMathCountAfter
        first_equation_before = $baselineOriginalEquation
        first_equation_after = $baselineEditedEquation
        replaced_token = $baselineOriginalToken
        native_pdf = $baselinePdfPath
        edit_proof_copy = $baselineCopyPath
        wps_tested = ($baselineApp.Path -match '(?i)wps')
        microsoft_word_tested = ($baselineApp.Path -notmatch '(?i)wps' -and $baselineApp.Name -eq 'Microsoft Word')
        scope = 'Word native load, PDF export, and first equation letter or digit to z edit saved to separate copy; no user file modified.'
    }
    if ($baselineEvidence.source_sha256_before -ne $baselineEvidence.source_sha256_after) {
        throw 'Source DOCX bytes changed.'
    }
    $baselineEvidence | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $baselineOutputRoot 'word-evidence.json') -Encoding utf8
    Write-Output $baselinePdfPath
} finally {
    if ($null -ne $baselineDoc) {
        try { $baselineDoc.Close(0) } catch {}
        try { [void][System.Runtime.InteropServices.Marshal]::FinalReleaseComObject($baselineDoc) } catch {}
    }
    foreach ($baselineComReference in @($baselineFind, $baselineRange)) {
        if ($null -ne $baselineComReference) {
            try { [void][System.Runtime.InteropServices.Marshal]::FinalReleaseComObject($baselineComReference) } catch {}
        }
    }
    if ($null -ne $baselineApp) {
        if ($baselineExistingDocuments -eq 0) {
            try { $baselineApp.Quit(0) } catch {}
        } else {
            try { $baselineApp.DisplayAlerts = $baselinePreviousAlerts } catch {}
            try { $baselineApp.AutomationSecurity = $baselinePreviousSecurity } catch {}
        }
        try { [void][System.Runtime.InteropServices.Marshal]::FinalReleaseComObject($baselineApp) } catch {}
    }
}
