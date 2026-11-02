[CmdletBinding()]
param(
    [Parameter(Position=0)][string]$DocumentPath,
    [string]$OutputDirectory,
    [ValidateRange(10,600)][int]$TimeoutSeconds=120,
    [switch]$Overwrite,
    [switch]$Check
)
$ErrorActionPreference='Stop'
function Get-SourceHash([string]$Path){
    $stream=[IO.File]::Open($Path,[IO.FileMode]::Open,[IO.FileAccess]::Read,([IO.FileShare]::ReadWrite -bor [IO.FileShare]::Delete));$hash=[Security.Cryptography.SHA256]::Create()
    try{return ([BitConverter]::ToString($hash.ComputeHash($stream))).Replace('-','')}finally{$stream.Dispose();$hash.Dispose()}
}
$projectRoot=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$host32=Join-Path $env:WINDIR 'SysWOW64/WindowsPowerShell/v1.0/powershell.exe'
if(-not(Test-Path -LiteralPath $host32 -PathType Leaf)){throw 'This renderer requires 32-bit Windows PowerShell and the installed WPS COM server.'}
$inputPath=$null;$sourceHash=$null;$target=$null
if(-not $Check){
    if([string]::IsNullOrWhiteSpace($DocumentPath)){throw 'Use -DocumentPath <file.docx>, or -Check to inspect the renderer.'}
    $inputPath=(Resolve-Path -LiteralPath $DocumentPath).ProviderPath
    if([IO.Path]::GetExtension($inputPath) -ine '.docx'){throw 'Only DOCX input is supported.'}
    $sourceHash=Get-SourceHash $inputPath
    if([string]::IsNullOrWhiteSpace($OutputDirectory)){
        $OutputDirectory=Join-Path $projectRoot ('.build/word-pdf/'+[IO.Path]::GetFileNameWithoutExtension($inputPath)+'-'+$sourceHash.Substring(0,12).ToLowerInvariant())
    }
}elseif([string]::IsNullOrWhiteSpace($OutputDirectory)){$OutputDirectory=Join-Path $projectRoot '.build/word-pdf/check'}
$outputRoot=[IO.Path]::GetFullPath($OutputDirectory)
[void][IO.Directory]::CreateDirectory($outputRoot)
if(-not $Check){
    $target=Join-Path $outputRoot ([IO.Path]::GetFileNameWithoutExtension($inputPath)+'.pdf')
    $evidence=[IO.Path]::ChangeExtension($target,'.render.json')
    if(-not $Overwrite -and ((Test-Path -LiteralPath $target) -or (Test-Path -LiteralPath $evidence))){throw 'Output already exists. Choose a new directory or explicitly use -Overwrite.'}
}
$jobRoot=Join-Path $outputRoot ('.word-pdf-'+[guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory($jobRoot)
$configPath=Join-Path $jobRoot 'request.json'
@{document=$inputPath;pdf=(Join-Path $jobRoot 'converted.pdf');check=[bool]$Check;job=$jobRoot}|
    ConvertTo-Json|Set-Content -LiteralPath $configPath -Encoding UTF8
$workerScript=Join-Path $PSScriptRoot 'word-pdf/worker.ps1'
$arguments=@('-NoProfile','-NonInteractive','-STA','-ExecutionPolicy','Bypass','-File',('"'+$workerScript+'"'),'-ConfigPath',('"'+$configPath+'"'))
$worker=Start-Process -FilePath $host32 -ArgumentList $arguments -WindowStyle Hidden -PassThru
$watch=[Diagnostics.Stopwatch]::StartNew()
while(-not $worker.HasExited -and $watch.Elapsed.TotalSeconds -lt $TimeoutSeconds){Start-Sleep -Milliseconds 200;$worker.Refresh()}
if(-not $worker.HasExited){
    Stop-Process -Id $worker.Id -ErrorAction SilentlyContinue
    $stopped=@()
    $progressPath=Join-Path $jobRoot 'progress.json'
    if(Test-Path -LiteralPath $progressPath){
        $progress=Get-Content -LiteralPath $progressPath -Raw -Encoding UTF8|ConvertFrom-Json
        foreach($owned in $progress.owned_processes){
            $current=Get-CimInstance Win32_Process -Filter ('ProcessId='+[int]$owned.id) -ErrorAction SilentlyContinue
            $process=Get-Process -Id $owned.id -ErrorAction SilentlyContinue
            $started=if($owned.started_utc -is [DateTime]){$owned.started_utc.ToUniversalTime()}else{[DateTime]::Parse($owned.started_utc,[Globalization.CultureInfo]::InvariantCulture,[Globalization.DateTimeStyles]::RoundtripKind).ToUniversalTime()}
            if($current -and $process -and $current.ExecutablePath -ieq $owned.exe -and $current.CommandLine -match '(?i)/Automation' -and $process.MainWindowHandle -eq [IntPtr]::Zero -and $process.StartTime.ToUniversalTime().Ticks -eq $started.Ticks){Stop-Process -Id $owned.id -ErrorAction SilentlyContinue;$stopped+=@($owned.id)}
        }
    }
    @{status='timeout';stopped_private_processes=$stopped;timeout_seconds=$TimeoutSeconds}|ConvertTo-Json|Set-Content -LiteralPath (Join-Path $jobRoot 'timeout.json') -Encoding UTF8
    $worker.Dispose()
    throw "Word/PDF conversion timed out after $TimeoutSeconds seconds. Diagnostic files: $jobRoot"
}
$worker.Dispose()
$resultPath=Join-Path $jobRoot 'result.json'
if(-not(Test-Path -LiteralPath $resultPath)){throw "Renderer failed without a result. Diagnostic files: $jobRoot"}
$result=Get-Content -LiteralPath $resultPath -Raw -Encoding UTF8|ConvertFrom-Json
if($result.status -ne 'success'){throw ($result.error+" Diagnostic files: $jobRoot")}
if($Check){
    $result|ConvertTo-Json -Depth 8|Set-Content -LiteralPath (Join-Path $outputRoot 'renderer-check.json') -Encoding UTF8
    $result|ConvertTo-Json -Depth 8
}else{
    if($sourceHash -ne (Get-SourceHash $inputPath)){throw "Input DOCX changed during conversion. Diagnostic files: $jobRoot"}
    $temporary=Join-Path $jobRoot 'converted.pdf'
    $stream=[IO.File]::OpenRead($temporary)
    try{$header=New-Object byte[] 5;[void]$stream.Read($header,0,5);if([Text.Encoding]::ASCII.GetString($header) -ne '%PDF-' -or $stream.Length -lt 1000){throw 'Renderer returned an invalid PDF.'}}finally{$stream.Dispose()}
    Move-Item -LiteralPath $temporary -Destination $target -Force:$Overwrite
    $result|Add-Member -NotePropertyName saved_pdf -NotePropertyValue $target
    $result|ConvertTo-Json -Depth 8|Set-Content -LiteralPath $evidence -Encoding UTF8
    $result|ConvertTo-Json -Depth 8
}
# Clean only this invocation's own, checked job directory; keep failures above.
$resolvedJob=[IO.Path]::GetFullPath($jobRoot)
if([IO.Path]::GetDirectoryName($resolvedJob) -eq $outputRoot.TrimEnd('\','/') -and [IO.Path]::GetFileName($resolvedJob).StartsWith('.word-pdf-')){
    try{Remove-Item -LiteralPath $resolvedJob -Recurse -Force}catch{Write-Warning "Conversion completed; diagnostic folder retained: $resolvedJob"}
}
