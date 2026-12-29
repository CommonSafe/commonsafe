# Local-only ordinary Windows validation prototype. Current CI does not call this.
$ErrorActionPreference = 'Stop'
function Invoke-CheckedStep {
    param([string]$Label, [string]$Program, [string[]]$Arguments)
    $timer = [Diagnostics.Stopwatch]::StartNew()
    Write-Output "Running: $Label"
    & $Program @Arguments
    $result = $LASTEXITCODE
    $timer.Stop()
    if ($result -ne 0) { throw "$Label exited $result." }
    Write-Output ("Passed: {0} ({1:N2}s)" -f $Label, $timer.Elapsed.TotalSeconds)
}
Push-Location (Join-Path $PSScriptRoot '..')
try {
    Invoke-CheckedStep 'Strict Rust lint' 'rustup' @('run','1.100.0','cargo','clippy','--locked','--all-targets','--all-features','--','-D','warnings')
    Invoke-CheckedStep 'Strict Rust production lint' 'rustup' @('run','1.100.0','cargo','clippy','--locked','--all-features','--lib','--bins','--','-D','clippy::multiple_unsafe_ops_per_block','-D','warnings')
    Invoke-CheckedStep 'Configure x64 Release' 'cmake' @('-S','windows','-B','build/windows-qualification','-G','Visual Studio 17 2022','-A','x64')
    Invoke-CheckedStep 'Build x64 Release' 'cmake' @('--build','build/windows-qualification','--config','Release')
    Invoke-CheckedStep 'Release CTest' 'ctest' @('--test-dir','build/windows-qualification','-C','Release','--output-on-failure')
    $output = Join-Path $PWD 'build\windows-qualification\Release'
    $hashes = foreach ($name in @('Commonsafe.exe','commonsafe_core.dll')) {
        $artifact = Get-Item -LiteralPath (Join-Path $output $name)
        if ($artifact.PSIsContainer -or $artifact.Length -le 0) { throw "Missing or empty output: $name" }
        $hash = Get-FileHash -Algorithm SHA256 -LiteralPath $artifact.FullName
        "$($hash.Hash)  $name"
    }
    $hashes | Set-Content -Encoding ascii -LiteralPath (Join-Path $output 'SHA256SUMS.txt')
    Write-Output 'Ordinary Windows qualification checks passed on this host. Independent dependency audit and interactive launch smoke are not executed by this local prototype.'
} finally { Pop-Location }
