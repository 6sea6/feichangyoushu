$ErrorActionPreference='Stop'
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..'))
$app=Join-Path $root 'dev-runtime\feichang-math.exe'
function Invoke-ReleaseStep([string]$Name,[string[]]$Arguments){
 $p=Start-Process -FilePath $app -ArgumentList ($Arguments|ForEach-Object{'"'+$_+'"'}) -Wait -PassThru -WindowStyle Hidden -RedirectStandardOutput "$PSScriptRoot\$Name.log" -RedirectStandardError "$PSScriptRoot\$Name-error.log"
 if($p.ExitCode -ne 0){throw "Release check failed: $Name"}
}
$package=Join-Path $root '题库数据包\七年级第二学期测试-7份175题-v6.zip'
Invoke-ReleaseStep 'release-build' @('course','build','--manifest',"$PSScriptRoot\release-manifest.json",'--assets',"$root\制作\测试-20261030\assets.json",'--output',$package,'--revision','6','--require-figure-complexity','--require-panel-grid','--report',"$PSScriptRoot\release-build.json")
Invoke-ReleaseStep 'release-validate' @('course','validate',$package,'--report',"$PSScriptRoot\release-validate.json")
$data=Join-Path $PSScriptRoot 'isolated-workspace'
if(Test-Path -LiteralPath $data){throw 'Independent validation workspace must be new'}
Invoke-ReleaseStep 'import-before' @('course','import',"$root\题库数据包\七年级第二学期测试-7份175题-v5.zip",'--data-dir',$data,'--report',"$PSScriptRoot\import-before.json")
Invoke-ReleaseStep 'import-after' @('course','import',$package,'--data-dir',$data,'--report',"$PSScriptRoot\import-after.json")
Invoke-ReleaseStep 'repeat-import' @('course','import',$package,'--data-dir',$data,'--report',"$PSScriptRoot\repeat-import.json")
Invoke-ReleaseStep 'roundtrip' @('course','export-library','--data-dir',$data,'--output',"$PSScriptRoot\roundtrip.zip",'--report',"$PSScriptRoot\roundtrip.json")
