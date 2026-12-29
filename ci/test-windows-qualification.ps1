# Test the local-only orchestration with fictional commands and artifacts.
$ErrorActionPreference = 'Stop'
$source = Join-Path $PSScriptRoot 'check-windows-qualification.ps1'
if (-not (Test-Path -LiteralPath $source -PathType Leaf)) { throw 'Expected Windows qualification entrypoint is missing.' }
$root = Join-Path ([IO.Path]::GetTempPath()) ('orchestration-test-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path (Join-Path $root 'ci') | Out-Null
Copy-Item -LiteralPath $source -Destination (Join-Path $root 'ci\check-windows-qualification.ps1')
$global:trace = [Collections.Generic.List[string]]::new()
$global:failFirst = $true
function global:rustup {
    $global:trace.Add('rustup')
    if ($global:failFirst) { $global:LASTEXITCODE=17 } else { $global:LASTEXITCODE=0 }
}
function global:cmake {
    if ($args[0] -eq '--build') {
        $global:trace.Add('build')
        $out = Join-Path $PWD 'build\windows-qualification\Release'
        New-Item -ItemType Directory -Path $out -Force | Out-Null
        Set-Content -LiteralPath (Join-Path $out 'Commonsafe.exe') -Value 'fictional executable'
        Set-Content -LiteralPath (Join-Path $out 'commonsafe_core.dll') -Value 'fictional library'
    } else { $global:trace.Add('configure') }
    $global:LASTEXITCODE=0
}
function global:ctest { $global:trace.Add('ctest'); $global:LASTEXITCODE=0 }
$entry = Join-Path $root 'ci\check-windows-qualification.ps1'
$rejected = $false
try { & $entry } catch { $rejected = $true }
if (-not $rejected -or ($trace -join ',') -ne 'rustup') { throw 'A failing lint command must stop the ordinary lane.' }
$trace.Clear(); $global:failFirst = $false
& $entry
if (($trace -join ',') -ne 'rustup,rustup,configure,build,ctest') { throw 'Expected exact ordinary check order.' }
$manifest = Join-Path $root 'build\windows-qualification\Release\SHA256SUMS.txt'
if ((Get-Content -LiteralPath $manifest).Count -ne 2) { throw 'Expected two artifact hash entries.' }
Write-Output '2 orchestration checks passed (fictional only).'
