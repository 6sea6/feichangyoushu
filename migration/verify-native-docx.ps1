param(
    [Parameter(Mandatory)][string]$InputFile,
    [Parameter(Mandatory)][string]$OutputDirectory
)
$ErrorActionPreference = 'Stop'
$source = (Resolve-Path -LiteralPath $InputFile).Path
$destination = [System.IO.Path]::GetFullPath($OutputDirectory)
if (Test-Path -LiteralPath $destination) { throw '验收输出目录必须不存在。' }
New-Item -ItemType Directory -Path $destination | Out-Null
$beforeHash = (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash
$application = $null
$document = $null
$copy = $null
$initialDocuments = -1
$alerts = $null
try {
    $application = New-Object -ComObject Word.Application
    $applicationInfo = @{
        name=[string]$application.Name
        path=[string]$application.Path
        version=[string]$application.Version
        build=[string]$application.Build
    }
    $initialDocuments = $application.Documents.Count
    $alerts = $application.DisplayAlerts
    $application.DisplayAlerts = 0
    $document = $application.Documents.Open($source, $false, $true)
    $equations = $document.OMaths.Count
    if ($equations -lt 1) { throw '未发现原生可编辑数学对象。' }
    $pageCount = $document.ComputeStatistics(2)
    $nativePdf = Join-Path $destination 'native-render.pdf'
    $document.ExportAsFixedFormat($nativePdf, 17)
    $copyPath = Join-Path $destination 'editable-equation-proof.docx'
    Copy-Item -LiteralPath $source -Destination $copyPath
    $copy = $application.Documents.Open($copyPath, $false, $false)
    $firstEquation = $copy.OMaths.Item(1)
    $formulaBefore = $firstEquation.Range.Text
    $edited = $false
    for ($index = 1; $index -le $firstEquation.Range.Characters.Count; $index++) {
        $character = $firstEquation.Range.Characters.Item($index)
        if ($character.Text -match '^[0-9]$') {
            $character.Text = 'z'
            $edited = $true
            break
        }
    }
    if (-not $edited) { throw '样本首个数学对象中无可编辑数字。' }
    $formulaAfter = $copy.OMaths.Item(1).Range.Text
    $afterEquations = $copy.OMaths.Count
    if ($formulaBefore -eq $formulaAfter -or $equations -ne $afterEquations) {
        throw '公式编辑未保持原生数学对象结构。'
    }
    $copy.Save()
    $copy.Close(0)
    $copy = $null
    $document.Close(0)
    $document = $null
    $afterHash = (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash
    if ($beforeHash -ne $afterHash) { throw '只读原文件发生变化。' }
    $applicationPath = $applicationInfo.path
    [ordered]@{
        status = 'succeeded'
        source = $source
        source_sha256_before = $beforeHash
        source_sha256_after = $afterHash
        application_name = $applicationInfo.name
        application_path = $applicationPath
        application_version = $applicationInfo.version
        application_build = $applicationInfo.build
        actual_host = $(if ($applicationPath -match '(?i)wps') { 'WPS Office' } elseif ($applicationPath) { 'Microsoft Word (path requires review)' } else { 'unknown' })
        page_count = $pageCount
        equation_count_before = $equations
        equation_count_after = $afterEquations
        first_equation_before = $formulaBefore
        first_equation_after = $formulaAfter
        edit_copy = $copyPath
        native_pdf = $nativePdf
        visual_review = 'pending'
    } | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $destination 'native-evidence.json') -Encoding utf8
} catch {
    [ordered]@{status='failed';error=$_.Exception.Message;stack=$_.ScriptStackTrace} | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $destination 'native-failure.json') -Encoding utf8
    throw
} finally {
    if ($copy) { try { $copy.Close(0) } catch {} }
    if ($document) { try { $document.Close(0) } catch {} }
    if ($application) {
        if ($null -ne $alerts) { try { $application.DisplayAlerts = $alerts } catch {} }
        if ($initialDocuments -eq 0) { try { $application.Quit() } catch {} }
        [void][System.Runtime.InteropServices.Marshal]::FinalReleaseComObject($application)
    }
}
