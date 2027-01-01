# Exercise the checker in a disposable Git index. Never run the example scripts.
#requires -Version 7.0
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false

function Test-AnalyzerExit {
    param([int]$Expected, [string]$Diagnostic, [switch]$Full)
    $options = @(if (-not $Full) { '-CiOnly' })
    $output = & pwsh -NoProfile -NonInteractive -File $checker @options 2>&1
    if ($LASTEXITCODE -ne $Expected -or -not ($output -match $Diagnostic)) {
        throw "Expected exit $Expected and $Diagnostic, got exit $LASTEXITCODE and $output"
    }
}

if ($env:GIT_DIR -or $env:GIT_WORK_TREE -or $env:GIT_INDEX_FILE) {
    throw 'Run outside a Git hook with default Git paths.'
}
$root = New-Item -ItemType Directory -Path (Join-Path -Path ([IO.Path]::GetTempPath()) -ChildPath ([guid]::NewGuid()))
try {
    $ci = New-Item -ItemType Directory -Path (Join-Path $root 'ci')
    $checker = Join-Path $ci 'check-powershell.ps1'
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'check-powershell.ps1') -Destination $checker
    $example = Join-Path $ci 'sample helper.ps1'
    Set-Content -LiteralPath $example -Value 'Get-ChildItem -Path .'
    Set-Content -LiteralPath (Join-Path $root 'outside.ps1') -Value 'gci -Path .'
    git -C $root init -q
    if ($LASTEXITCODE) { throw 'Cannot initialize test repository.' }
    git -C $root add -f -- 'ci/sample helper.ps1'
    if ($LASTEXITCODE) { throw 'Cannot index test script.' }

    Test-AnalyzerExit -Expected 0 -Diagnostic 'Checked 2 files, 0 findings'
    Test-AnalyzerExit -Expected 1 -Diagnostic 'outside.ps1.*PSAvoidUsingCmdletAliases' -Full
    Set-Content -LiteralPath $example -Value 'gci -Path .'
    Test-AnalyzerExit -Expected 1 -Diagnostic 'sample helper.ps1.*PSAvoidUsingCmdletAliases'
    Set-Content -LiteralPath $example -Value @(
        'function Get-Label($One,$Two,$Three) { "$One $Two $Three" }'
        'Get-Label one two three'
    )
    Test-AnalyzerExit -Expected 1 -Diagnostic 'Information PSAvoidUsingPositionalParameters'
    Remove-Item -LiteralPath $example
    Test-AnalyzerExit -Expected 2 -Diagnostic 'Cannot analyze ci/sample helper.ps1'
    Write-Output '5 PowerShell checker cases passed.'
} finally {
    Remove-Item -LiteralPath $root.FullName -Recurse -Force
}
