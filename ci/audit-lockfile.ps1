$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$inputLock = Get-Content -Raw (Join-Path $repo 'Cargo.lock')
$keepass = [regex]::new('(?m)^name = "keepass"\r?\nversion = "0\.17\.0"\r?\n(?=dependencies)')
if ($keepass.Matches($inputLock).Count -ne 1) {
    throw 'Review the vendored KeePass source and audit mapping before changing its version.'
}
# Audit the vendored code against advisories for the verified upstream release.
$provenance = @'
name = "keepass"
version = "0.17.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "8025344cf174f72cccbac2a99640a8d1e82cf46922d57e06a45a32e49edfed16"

'@
$auditLock = [System.IO.Path]::GetTempFileName()
try {
    Set-Content -Path $auditLock -Value ($keepass.Replace($inputLock, $provenance, 1)) -Encoding utf8
    cargo +1.100.0 audit --file $auditLock
    if ($LASTEXITCODE) { throw "Cargo advisory audit exited with status $LASTEXITCODE" }
} finally {
    Remove-Item -LiteralPath $auditLock -ErrorAction SilentlyContinue
}
