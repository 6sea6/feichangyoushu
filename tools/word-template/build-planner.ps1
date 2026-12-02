$ErrorActionPreference='Stop'
$project=(Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
. (Join-Path $project 'migration/gnu-workspace.ps1')
Invoke-GnuWorkspace -ProjectRoot $project -Action {
    cargo build --locked --offline -p math-bank-render --example template_page_fit
    if ($LASTEXITCODE) {throw 'Could not build the template page-fit adapter'}
}
