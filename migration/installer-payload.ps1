function Get-NsisPayloadIdentity([string]$Executable) {
    $bytes = [IO.File]::ReadAllBytes($Executable)
    $needle = '__TAURI_BUNDLE_TYPE_VAR_UNK'
    $replacement = [Text.Encoding]::ASCII.GetBytes('__TAURI_BUNDLE_TYPE_VAR_NSS')
    $text = [Text.Encoding]::ASCII.GetString($bytes)
    $position = $text.IndexOf($needle,[StringComparison]::Ordinal)
    if ($position -lt 0 -or $text.IndexOf($needle,$position + $needle.Length,[StringComparison]::Ordinal) -ge 0) {
        throw 'Expected one unsigned-source Tauri bundle marker.'
    }
    $algorithm = [Security.Cryptography.SHA256]::Create()
    try {
        $sourceHash = [BitConverter]::ToString($algorithm.ComputeHash($bytes)).Replace('-','').ToLowerInvariant()
        [Array]::Copy($replacement,0,$bytes,$position,$replacement.Length)
        $payloadHash = [BitConverter]::ToString($algorithm.ComputeHash($bytes)).Replace('-','').ToLowerInvariant()
    } finally { $algorithm.Dispose() }
    return [pscustomobject]@{
        source_executable_sha256 = $sourceHash
        nsis_payload_sha256 = $payloadHash
        bytes = $bytes.Length
        marker_offset_zero_based = $position
        changed_offsets_zero_based = @(($position + 24),($position + 25),($position + 26))
        original_marker = $needle
        payload_marker = '__TAURI_BUNDLE_TYPE_VAR_NSS'
        method = 'In-memory exact official Tauri 2.10.1 unsigned NSIS patch; original file not written'
    }
}
