$ErrorActionPreference='Stop'
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..'))
$app=Join-Path $root 'dev-runtime\feichang-math.exe'
function Invoke-Step([string]$Name,[string[]]$Arguments){
 $p=Start-Process -FilePath $app -ArgumentList ($Arguments|ForEach-Object{'"'+$_+'"'}) -Wait -PassThru -WindowStyle Hidden -RedirectStandardOutput "$PSScriptRoot\$Name.log" -RedirectStandardError "$PSScriptRoot\$Name-error.log"
 if($p.ExitCode -ne 0){throw "Check failed: $Name"}
}
$package=Join-Path $root '题库数据包\七年级第二学期测试-7份175题-v7.zip'
Invoke-Step 'release-build' @('course','build','--manifest',"$PSScriptRoot\release-manifest.json",'--assets',"$root\制作\测试-20261030\assets.json",'--output',$package,'--revision','7','--require-figure-complexity','--require-panel-grid','--report',"$PSScriptRoot\release-build.json")
Invoke-Step 'release-validate' @('course','validate',$package,'--report',"$PSScriptRoot\release-validate.json")
Invoke-Step 'verify-build' @('course','build','--manifest',"$PSScriptRoot\verified-manifest.json",'--assets',"$root\制作\测试-20261030\assets.json",'--output',"$PSScriptRoot\verified.zip",'--revision','7','--require-figure-complexity','--require-panel-grid','--report',"$PSScriptRoot\verify-build.json")
Invoke-Step 'verify-preview' @('course','preview',"$PSScriptRoot\verified.zip",'--output',"$PSScriptRoot\verified",'--formats','docx','pdf','--report',"$PSScriptRoot\verified-result.json")
$data=Join-Path $PSScriptRoot 'isolated-workspace'
if(Test-Path -LiteralPath $data){throw 'Independent validation workspace must be new'}
Invoke-Step 'import-before' @('course','import',"$root\题库数据包\七年级第二学期测试-7份175题-v6.zip",'--data-dir',$data,'--report',"$PSScriptRoot\import-before.json")
Invoke-Step 'import-after' @('course','import',$package,'--data-dir',$data,'--report',"$PSScriptRoot\import-after.json")
Invoke-Step 'repeat-import' @('course','import',$package,'--data-dir',$data,'--report',"$PSScriptRoot\repeat-import.json")
Invoke-Step 'roundtrip' @('course','export-library','--data-dir',$data,'--output',"$PSScriptRoot\roundtrip.zip",'--report',"$PSScriptRoot\roundtrip.json")
Invoke-Step 'roundtrip-validate' @('course','validate',"$PSScriptRoot\roundtrip.zip",'--report',"$PSScriptRoot\roundtrip-validate.json")
