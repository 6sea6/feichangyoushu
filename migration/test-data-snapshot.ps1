function Get-TestDataSnapshot([string]$Root) {
    $rootPath = [IO.Path]::GetFullPath($Root).TrimEnd('\')
    if (-not [IO.Path]::IsPathRooted($Root)) { throw 'Test data root must be absolute.' }
    $rootItem = Get-Item -LiteralPath $rootPath -Force
    if (-not $rootItem.PSIsContainer -or ($rootItem.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Unsafe test data root.' }
    $entries = @(Get-ChildItem -LiteralPath $rootPath -Force -Recurse)
    if (@($entries | Where-Object { $_.Attributes -band [IO.FileAttributes]::ReparsePoint }).Count) { throw 'Reparse point in test data.' }
    foreach ($file in $entries | Where-Object { -not $_.PSIsContainer } | Sort-Object FullName) {
        [pscustomobject][ordered]@{
            path = $file.FullName.Substring($rootPath.Length + 1)
            bytes = $file.Length
            sha256 = (Get-FileHash -LiteralPath $file.FullName).Hash.ToLowerInvariant()
        }
    }
}

function Assert-TestDataSnapshot([string]$Root, [object[]]$Expected) {
    $actual = @(Get-TestDataSnapshot $Root)
    if (($actual | ConvertTo-Json -Depth 4 -Compress) -cne ($Expected | ConvertTo-Json -Depth 4 -Compress)) {
        throw 'Installer operation changed retained test data, including possible SQLite WAL/SHM files.'
    }
}
