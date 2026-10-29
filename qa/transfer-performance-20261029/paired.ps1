param([string]$Baseline='c4d9f31a755805b78ce3b43b0bec6812fab8f9c3')
$ErrorActionPreference='Stop'
$auditRoot=$PSScriptRoot
$projectRoot=[IO.Path]::GetFullPath((Join-Path $auditRoot '../..'))
$scratch=Join-Path $projectRoot ('.build/transfer-paired-'+[Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $scratch | Out-Null
& git -C $projectRoot archive --format=tar -o (Join-Path $scratch 'baseline.tar') $Baseline Cargo.toml Cargo.lock crates/core
if($LASTEXITCODE -ne 0){throw 'Could not capture the baseline source.'}
& tar.exe -xf (Join-Path $scratch 'baseline.tar') -C $scratch
if($LASTEXITCODE -ne 0){throw 'Could not extract the baseline source.'}
# The isolated snapshot only builds core. Dependency versions still come from
# the captured lockfile; any lockfile pruning happens only inside this snapshot.
$manifest=Join-Path $scratch 'Cargo.toml'
$toml=[IO.File]::ReadAllText($manifest).Replace('members = ["crates/core", "crates/render", "crates/desktop"]','members = ["crates/core"]')
[IO.File]::WriteAllText($manifest,$toml)
# Use a distinct package identity so Cargo cannot reuse the current crate's
# artifacts when git archive restores older source modification times.
$coreManifest=Join-Path $scratch 'crates/core/Cargo.toml'
$coreToml=[IO.File]::ReadAllText($coreManifest).Replace('name = "math-bank-core"','name = "math-bank-core-baseline"')
[IO.File]::WriteAllText($coreManifest,($coreToml+"`n[lib]`nname = `"math_bank_core`"`n"))
Copy-Item -LiteralPath (Join-Path $projectRoot 'crates/core/examples/transfer_benchmark.rs') -Destination (Join-Path $scratch 'crates/core/examples/transfer_benchmark.rs')
$drive=@('R','Q','S','T','U','V','W','X','Y','Z')|Where-Object{[Environment]::GetLogicalDrives() -notcontains ($_+':\')}|Select-Object -First 1
if(-not $drive){throw 'No free build drive.'}
$alias=$drive+':'
& subst.exe $alias $projectRoot
if($LASTEXITCODE -ne 0){throw 'Build mapping failed.'}
Push-Location ($alias+'\')
try{
    $env:CARGO_TARGET_DIR=$alias+'\.build\cargo-gnu'
    $env:RUSTUP_TOOLCHAIN='1.94.0-x86_64-pc-windows-gnu'
    $env:MATH_BANK_LINK_ROOT=$projectRoot
    $env:MATH_BANK_LINK_ALIAS=$alias
    $env:MATH_BANK_GNU_LINKER=(Get-Command x86_64-w64-mingw32-gcc.exe).Source
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=$alias+'\.build\gnu-linker.exe'
    & cargo build --locked --offline -p math-bank-core --example transfer_benchmark
    if($LASTEXITCODE -ne 0){throw 'Current benchmark build failed.'}
    Copy-Item -LiteralPath (Join-Path $env:CARGO_TARGET_DIR 'debug/examples/transfer_benchmark.exe') -Destination (Join-Path $scratch 'after.exe')
    $mappedManifest=$manifest.Replace($projectRoot,$alias+'\').Replace('\\','\')
    & cargo build --offline --manifest-path $mappedManifest -p math-bank-core-baseline --example transfer_benchmark
    if($LASTEXITCODE -ne 0){throw 'Baseline benchmark build failed.'}
    Copy-Item -LiteralPath (Join-Path $env:CARGO_TARGET_DIR 'debug/examples/transfer_benchmark.exe') -Destination (Join-Path $scratch 'before.exe')
    $beforeHash=(Get-FileHash (Join-Path $scratch 'before.exe')).Hash
    $afterHash=(Get-FileHash (Join-Path $scratch 'after.exe')).Hash
    if($beforeHash -eq $afterHash){throw 'Baseline and current executable unexpectedly match.'}
    Write-Host ('Baseline '+$Baseline+' executable '+$beforeHash)
    Write-Host ('Current executable '+$afterHash)
    for($sample=0;$sample -lt 3;$sample++){
        $order=if($sample%2 -eq 0){@('before','after')}else{@('after','before')}
        foreach($phase in $order){
            $output=Join-Path $auditRoot ('paired-'+$phase+'-'+$sample+'.json')
            Write-Host ($phase+' sample '+$sample)
            & (Join-Path $scratch ($phase+'.exe')) $output 1600
            if($LASTEXITCODE -ne 0){throw 'Paired benchmark failed.'}
        }
    }
}finally{Pop-Location;& subst.exe $alias /D}
