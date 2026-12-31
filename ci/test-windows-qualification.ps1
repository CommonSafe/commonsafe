# Exercise orchestration without running native tools or touching real artifacts.
$ErrorActionPreference = 'Stop'

function Confirm-Condition {
    param([bool]$Passed, [string]$Because)
    if (-not $Passed) { throw $Because }
}

$probe = @{
    Calls = [Collections.Generic.List[object]]::new()
    NativeExit = 0
}
function Invoke-FictionalNativeExit {
    & ([Environment]::ProcessPath) -NoLogo -NoProfile -NonInteractive -Command "exit $($probe.NativeExit)"
}
function cmake {
    $probe.Calls.Add(@{ Tool = 'cmake'; Arguments = $args; Location = $PWD.Path })
    Invoke-FictionalNativeExit
}
function ctest {
    $probe.Calls.Add(@{ Tool = 'ctest'; Arguments = $args; Location = $PWD.Path })
    Invoke-FictionalNativeExit
}

$root = Join-Path -Path ([IO.Path]::GetTempPath()) -ChildPath ('commonsafe-qualification-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $root | Out-Null
try {
    $scriptDir = Join-Path -Path $root -ChildPath 'ci'
    New-Item -ItemType Directory -Path $scriptDir | Out-Null
    $entry = Join-Path -Path $scriptDir -ChildPath 'check-windows-qualification.ps1'
    Copy-Item -LiteralPath (Join-Path -Path $PSScriptRoot -ChildPath 'check-windows-qualification.ps1') -Destination $entry
    $expected = @{
        Configure = @{ Tool = 'cmake'; Arguments = @('-S', 'windows', '-B', 'build/windows', '-G', 'Visual Studio 17 2022', '-A', 'x64') }
        Build = @{ Tool = 'cmake'; Arguments = @('--build', 'build/windows', '--config', 'Release') }
        Test = @{ Tool = 'ctest'; Arguments = @('--test-dir', 'build/windows', '-C', 'Release', '--output-on-failure') }
    }
    $originalLocation = $PWD.Path
    foreach ($stage in @('Configure', 'Build', 'Test')) {
        foreach ($nativeExit in @(0, 37)) {
            $probe.Calls.Clear()
            $probe.NativeExit = $nativeExit
            & $entry -Stage $stage
            Confirm-Condition -Passed ($LASTEXITCODE -eq $nativeExit) -Because "$stage must propagate exit $nativeExit."
            Confirm-Condition -Passed ($probe.Calls.Count -eq 1) -Because "$stage must call exactly one native tool."
            $call = $probe.Calls[0]
            $expectedCall = $expected[$stage]
            Confirm-Condition -Passed ($call.Tool -ceq $expectedCall.Tool) -Because "$stage invoked the wrong tool."
            Confirm-Condition -Passed (($call.Arguments -join '|') -ceq ($expectedCall.Arguments -join '|')) -Because "$stage changed the native arguments."
            Confirm-Condition -Passed ((Resolve-Path -LiteralPath $call.Location).Path -ceq (Resolve-Path -LiteralPath $root).Path) -Because "$stage ran outside the fixture root."
            Confirm-Condition -Passed ($PWD.Path -ceq $originalLocation) -Because "$stage changed the caller's directory."
        }
    }

    $output = Join-Path -Path $root -ChildPath 'build/windows/Release'
    New-Item -ItemType Directory -Path $output -Force | Out-Null
    $hashes = foreach ($artifact in @('Commonsafe.exe', 'commonsafe_core.dll')) {
        $path = Join-Path -Path $output -ChildPath $artifact
        $bytes = [Text.Encoding]::ASCII.GetBytes("Fictional data for $artifact")
        [IO.File]::WriteAllBytes($path, $bytes)
        $digest = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes))
        "$digest  $artifact"
    }
    $probe.Calls.Clear()
    & $entry -Stage Hash
    Confirm-Condition -Passed ($LASTEXITCODE -eq 0) -Because 'Hash must return success for two readable artifacts.'
    Confirm-Condition -Passed ($probe.Calls.Count -eq 0) -Because 'Hash must not build or run tests.'
    $manifest = Get-Content -LiteralPath (Join-Path -Path $output -ChildPath 'SHA256SUMS.txt')
    Confirm-Condition -Passed (($manifest -join "`n") -ceq ($hashes -join "`n")) -Because 'Hash output format or order changed.'

    Remove-Item -LiteralPath (Join-Path -Path $output -ChildPath 'commonsafe_core.dll')
    $missingRefused = $false
    try { & $entry -Stage Hash } catch { $missingRefused = $true }
    Confirm-Condition -Passed $missingRefused -Because 'Hash must fail when an expected artifact is missing.'
    Confirm-Condition -Passed ($PWD.Path -ceq $originalLocation) -Because 'Hash failure changed the caller directory.'
    Write-Output '8 orchestration cases passed with fictional tools and artifacts.'
} finally {
    Remove-Item -LiteralPath $root -Recurse -Force
}
