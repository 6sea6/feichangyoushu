param([string]$Stage='after')
$ErrorActionPreference='Stop'
$qaRoot=$PSScriptRoot
$qaApp=Join-Path (Split-Path (Split-Path $qaRoot -Parent) -Parent) 'dev-runtime\feichang-math.exe'
function Invoke-Course([string[]]$Arguments){
 $p=Start-Process -FilePath $qaApp -ArgumentList ($Arguments|ForEach-Object{'"'+$_+'"'}) -WindowStyle Hidden -Wait -PassThru -RedirectStandardOutput "$qaRoot\$Stage-$($Arguments[1]).log" -RedirectStandardError "$qaRoot\$Stage-$($Arguments[1])-error.log"
 if($p.ExitCode -ne 0){throw ('Course failed: '+($Arguments -join ' '))}
}
$assets=[IO.Path]::GetFullPath((Join-Path $qaRoot '..\..\制作\测试-20261030\assets.json'))
Invoke-Course @('course','build','--manifest',"$qaRoot\$Stage-manifest.json",'--assets',$assets,'--output',"$qaRoot\$Stage.zip",'--revision','6','--require-figure-complexity','--require-panel-grid','--report',"$qaRoot\$Stage-build.json")
Invoke-Course @('course','preview',"$qaRoot\$Stage.zip",'--output',"$qaRoot\$Stage",'--formats','docx','pdf','--report',"$qaRoot\$Stage-result.json")
