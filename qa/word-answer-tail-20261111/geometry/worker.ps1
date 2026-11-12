param([Parameter(Mandatory=$true)][string]$ConfigPath)
$ErrorActionPreference='Stop'
$config=Get-Content -LiteralPath $ConfigPath -Raw -Encoding UTF8|ConvertFrom-Json
$app=$null;$docs=$null;$doc=$null;$owned=$false;$processes=@()
$result=[ordered]@{status='error';actual_engine='WPS Office';prog_id='KWPS.Application';worker_bitness=([IntPtr]::Size*8)}
function Get-SourceHash([string]$Path){
    $stream=[IO.File]::Open($Path,[IO.FileMode]::Open,[IO.FileAccess]::Read,([IO.FileShare]::ReadWrite -bor [IO.FileShare]::Delete));$hash=[Security.Cryptography.SHA256]::Create()
    try{return ([BitConverter]::ToString($hash.ComputeHash($stream))).Replace('-','')}finally{$stream.Dispose();$hash.Dispose()}
}
function Write-ProgressFile($stage){
    @{stage=$stage;owned_processes=$script:processes}|ConvertTo-Json -Depth 5|Set-Content -LiteralPath (Join-Path $config.job 'progress.json') -Encoding UTF8
}
try{
    if([IntPtr]::Size -ne 4){throw 'The WPS COM worker must run in 32-bit PowerShell.'}
    $base=[Microsoft.Win32.RegistryKey]::OpenBaseKey([Microsoft.Win32.RegistryHive]::ClassesRoot,[Microsoft.Win32.RegistryView]::Registry32)
    try{
        $key=$base.OpenSubKey('KWPS.Application/CLSID'.Replace('/','\'))
        if(-not $key){throw 'KWPS.Application is not registered in the 32-bit COM registry.'}
        $class=$key.GetValue('');$key.Dispose();$key=$base.OpenSubKey('CLSID\'+$class+'\LocalServer32')
        if(-not $key){throw 'The registered WPS automation server is missing.'}
        $server=$key.GetValue('');$key.Dispose()
    }finally{$base.Dispose()}
    $match=[regex]::Match($server,'^\s*"([^"]+\.exe)"|^\s*(.+?\.exe)(?:\s|$)',[Text.RegularExpressions.RegexOptions]::IgnoreCase)
    if(-not $match.Success){throw 'Cannot resolve the WPS automation executable.'}
    $exe=if($match.Groups[1].Success){$match.Groups[1].Value}else{$match.Groups[2].Value}
    if(-not(Test-Path -LiteralPath $exe -PathType Leaf)){throw 'The registered WPS executable does not exist.'}
    $before=@(Get-Process -Name wps -ErrorAction SilentlyContinue|ForEach-Object {$_.Id})
    Write-ProgressFile 'creating-hidden-application'
    $app=New-Object -ComObject KWPS.Application
    $docs=$app.Documents
    if($app.Visible -or $docs.Count -ne 0){throw 'WPS returned a visible or nonempty application. Refusing to alter an existing session.'}
    $candidates=@(Get-CimInstance Win32_Process -Filter "Name='wps.exe'"|Where-Object {$_.ProcessId -notin $before -and $_.ExecutablePath -ieq $exe -and $_.CommandLine -match '(?i)/Automation'})
    foreach($candidate in $candidates){$p=Get-Process -Id $candidate.ProcessId;$processes+=@{id=$p.Id;exe=$exe;started_utc=$p.StartTime.ToUniversalTime().ToString('o')}}
    if($processes.Count -eq 0){throw 'Cannot establish ownership of a new hidden WPS automation process.'}
    $owned=$true
    $actualPath=[IO.Path]::GetFullPath([string]$app.Path).TrimEnd('\','/')
    if($actualPath -ine [IO.Path]::GetDirectoryName([IO.Path]::GetFullPath($exe))){throw 'Automation host does not match the registered WPS executable.'}
    $app.Visible=$false;$app.DisplayAlerts=0;$app.AutomationSecurity=3
    if([int]$app.AutomationSecurity -ne 3){throw 'Cannot disable macros in the private rendering application.'}
    $result.application_reported_name=[string]$app.Name
    $result.application_path=$actualPath
    $result.version=[string]$app.Version
    $result.executable_version=(Get-Item -LiteralPath $exe).VersionInfo.FileVersion
    $result.visible_before=[bool]$app.Visible
    $result.initial_document_count=[int]$docs.Count
    $result.owned_processes=$processes
    Write-ProgressFile 'application-ready'
    if(-not $config.check){
        $source=[string]$config.document
        $result.input_docx=$source;$result.source_sha256_before=Get-SourceHash $source
        $confirm=$false;$readOnly=$true;$recent=$false
        $doc=$docs.Open([ref]$source,[ref]$confirm,[ref]$readOnly,[ref]$recent)
        if(-not $doc.ReadOnly){throw 'WPS did not open the source read-only.'}
        $result.source_opened_read_only=$true
        Write-ProgressFile 'repaginating'
        $doc.Repaginate()
        $result.pages=[int]$doc.ComputeStatistics(2)
        $result.equations=[int]$doc.OMaths.Count
        $result.inline_images=[int]$doc.InlineShapes.Count
        if($result.pages -lt 1){throw 'WPS did not return a valid document page count.'}
        $paragraphGeometry=@()
        for($pi=1;$pi -le $doc.Paragraphs.Count;$pi++){
            $paragraph=$doc.Paragraphs.Item($pi);$range=$paragraph.Range
            $point=$doc.Range($range.Start,$range.Start)
            $paragraphGeometry+=@{index=$pi;text=[string]$range.Text;page=[int]$point.Information(3);top_pt=[double]$point.Information(6);line_pt=[double]$paragraph.Format.LineSpacing;line_rule=[int]$paragraph.Format.LineSpacingRule}
            foreach($item in @($point,$range,$paragraph)){[void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($item)}
        }
        $result.paragraph_geometry=$paragraphGeometry
        Write-ProgressFile 'exporting-pdf'
        $pdfPath=[string]$config.pdf
        # PDF, keep the result closed, optimize for printing.
        $doc.ExportAsFixedFormat($pdfPath,17,$false,0)
        $noSave=0;$doc.Close([ref]$noSave);[void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($doc);$doc=$null
        $result.source_sha256_after=Get-SourceHash $source
        if($result.source_sha256_before -ne $result.source_sha256_after){throw 'The source DOCX bytes changed.'}
        if(-not(Test-Path -LiteralPath $config.pdf -PathType Leaf)){throw 'WPS did not create the PDF.'}
    }
    $result.visible_after=[bool]$app.Visible
    if($result.visible_after){throw 'The rendering application unexpectedly became visible.'}
    $result.status='success'
}catch{$result.error=$_.Exception.Message;$result.error_stack=$_.ScriptStackTrace}
finally{
    if($null-ne$doc){try{$noSave=0;$doc.Close([ref]$noSave)}catch{};try{[void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($doc)}catch{}}
    if($owned -and $null-ne$app){
        try{if($docs.Count -eq 0 -and -not $app.Visible){$noSave=0;$app.Quit([ref]$noSave);$result.application_quit=$true}else{$result.application_quit=$false;$result.cleanup_note='Other documents appeared; leaving that session intact.'}}catch{$result.cleanup_note=$_.Exception.Message;$result.status='error';$result.error='Cannot close the private rendering application: '+$_.Exception.Message}
    }
    foreach($o in @($docs,$app)){if($null-ne$o){try{[void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($o)}catch{}}}
    [GC]::Collect();[GC]::WaitForPendingFinalizers()
    if($result.application_quit){
        Start-Sleep -Milliseconds 250
        $result.stopped_private_processes=@()
        foreach($known in $processes){
            $current=Get-CimInstance Win32_Process -Filter ('ProcessId='+[int]$known.id) -ErrorAction SilentlyContinue
            $p=Get-Process -Id $known.id -ErrorAction SilentlyContinue
            if($current -and $p -and $current.ExecutablePath -ieq $known.exe -and $current.CommandLine -match '(?i)/Automation' -and $p.MainWindowHandle -eq [IntPtr]::Zero -and $p.StartTime.ToUniversalTime().ToString('o') -eq $known.started_utc){Stop-Process -Id $known.id -ErrorAction SilentlyContinue;$result.stopped_private_processes+=@($known.id)}
        }
    }
    $result.completed_utc=[DateTime]::UtcNow.ToString('o')
    $result|ConvertTo-Json -Depth 8|Set-Content -LiteralPath (Join-Path $config.job 'result.json') -Encoding UTF8
}
if($result.status -ne 'success'){exit 1}
