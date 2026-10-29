$ErrorActionPreference='Stop'
$projectRoot=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
. (Join-Path $projectRoot 'migration/gnu-workspace.ps1')
$beforeLocation=(Get-Location).Path
$names=@('PATH','CARGO_TARGET_DIR','RUSTUP_TOOLCHAIN','TAURI_CONFIG','CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER','MATH_BANK_LINK_ROOT','MATH_BANK_LINK_ALIAS','MATH_BANK_GNU_LINKER')
$before=@{}
foreach($name in $names){$before[$name]=[Environment]::GetEnvironmentVariable($name,'Process')}
$beforeMappings=@(& subst.exe)
$observed=@{}
try {
    Invoke-GnuWorkspace -ProjectRoot $projectRoot -Action {
        if(-not(Test-Path -LiteralPath $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER)){throw 'Missing linker adapter.'}
        if((Get-Location).Drive.Name -ne $env:MATH_BANK_LINK_ALIAS.TrimEnd(':')){throw 'Not using the mapped workspace.'}
        $observed.Inside=$true
        $env:TAURI_CONFIG='synthetic-test-configuration'
        throw 'intentional-cleanup-probe'
    }
    throw 'Expected the action failure to propagate.'
}catch{
    if($_.Exception.Message -ne 'intentional-cleanup-probe'){throw}
}
if(-not $observed.Inside){throw 'The action did not execute.'}
if((Get-Location).Path -ne $beforeLocation){throw 'Working directory was not restored.'}
foreach($name in $names){if([Environment]::GetEnvironmentVariable($name,'Process') -cne $before[$name]){throw ('Environment not restored: '+$name)}}
if((@(& subst.exe) -join "`n") -cne ($beforeMappings -join "`n")){throw 'Temporary drive mapping was not cleaned up.'}
Write-Output 'PASS shared GNU setup restores location, environment and mappings after a failed action; caller state remains observable.'
