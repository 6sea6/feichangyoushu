param(
    [ValidateSet('Verify','Download')][string]$Mode = 'Verify',
    [switch]$VerifySignature
)
$ErrorActionPreference = 'Stop'
$manifest = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'webview2-installer.json') -Raw -Encoding UTF8 | ConvertFrom-Json
$directory = Join-Path $PSScriptRoot 'vendor\webview2'
$installer = $manifest.files | Where-Object { $_.name -eq 'MicrosoftEdgeWebView2RuntimeInstallerX64.exe' }
$target = Join-Path $directory $installer.name
$signatureChecked = $false
if ($Mode -eq 'Download' -and -not (Test-Path -LiteralPath $target)) {
    if ($installer.bytes -gt 400MB) { throw 'Pinned installer exceeds the download budget.' }
    $uri = [Uri]$manifest.resolved_download_url
    if ($uri.Scheme -ne 'https' -or $uri.Host -ne 'msedge.sf.dl.delivery.mp.microsoft.com') {
        throw 'Pinned installer must come directly from the Microsoft HTTPS delivery host.'
    }
    [IO.Directory]::CreateDirectory($directory) | Out-Null
    $temporary = Join-Path $directory ([Guid]::NewGuid().ToString('N') + '.partial')
    $client = $null
    $response = $null
    $inputStream = $null
    $outputStream = $null
    try {
        Add-Type -AssemblyName System.Net.Http
        $handler = New-Object System.Net.Http.HttpClientHandler
        $handler.AllowAutoRedirect = $false
        $client = New-Object System.Net.Http.HttpClient($handler)
        $client.Timeout = [TimeSpan]::FromSeconds(300)
        $response = $client.GetAsync($uri, [Net.Http.HttpCompletionOption]::ResponseHeadersRead).GetAwaiter().GetResult()
        $response.EnsureSuccessStatusCode() | Out-Null
        if ($response.Content.Headers.ContentLength -and $response.Content.Headers.ContentLength -ne $installer.bytes) {
            throw 'Pinned download length changed.'
        }
        $inputStream = $response.Content.ReadAsStreamAsync().GetAwaiter().GetResult()
        $outputStream = [IO.File]::Open($temporary, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::None)
        $buffer = New-Object byte[] 65536
        $total = [long]0
        while (($count = $inputStream.Read($buffer, 0, $buffer.Length)) -gt 0) {
            $total += $count
            if ($total -gt $installer.bytes) { throw 'Pinned download expanded beyond the byte limit.' }
            $outputStream.Write($buffer, 0, $count)
        }
        $outputStream.Dispose()
        $outputStream = $null
        if ($total -ne $installer.bytes -or (Get-FileHash -LiteralPath $temporary -Algorithm SHA256).Hash.ToLowerInvariant() -ne $installer.sha256) {
            throw 'Pinned installer size or SHA256 does not match. Do not replace the manifest automatically.'
        }
        $signature = Get-AuthenticodeSignature -LiteralPath $temporary
        if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Thumbprint -ne $manifest.signature_at_acquisition.thumbprint) {
            throw 'Pinned Microsoft signer is not valid on this build machine.'
        }
        $signatureChecked = $true
        [IO.File]::Move($temporary, $target)
    } finally {
        if ($outputStream) { $outputStream.Dispose() }
        if ($inputStream) { $inputStream.Dispose() }
        if ($response) { $response.Dispose() }
        if ($client) { $client.Dispose() }
        if (Test-Path -LiteralPath $temporary) { Remove-Item -LiteralPath $temporary }
    }
}
foreach ($entry in $manifest.files) {
    if ($entry.name -ne [IO.Path]::GetFileName($entry.name)) { throw 'Manifest filenames must be flat.' }
    $path = Join-Path $directory $entry.name
    $file = Get-Item -LiteralPath $path
    if ($file.Length -ne $entry.bytes -or (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant() -ne $entry.sha256) {
        throw ('Pinned resource changed: ' + $entry.name)
    }
}
if ((Get-Item -LiteralPath $target).VersionInfo.FileVersion -ne $manifest.file_version) { throw 'Installer file version changed.' }
if ($VerifySignature) {
    $signature = Get-AuthenticodeSignature -LiteralPath $target
    if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Thumbprint -ne $manifest.signature_at_acquisition.thumbprint) {
        throw 'Pinned Microsoft signer verification failed.'
    }
    $signatureChecked = $true
}
[pscustomobject]@{
    status = 'verified'
    files = @($manifest.files).Count
    bytes = [long]($manifest.files | Measure-Object -Property bytes -Sum).Sum
    installer_sha256 = $installer.sha256
    file_version = $manifest.file_version
    embedded_runtime_version = $manifest.embedded_runtime_version
    signature_checked_this_run = $signatureChecked
    executed = $false
    bundled = $false
} | ConvertTo-Json
