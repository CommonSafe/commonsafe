# Run in a fresh PowerShell 7 process. Include all default severities and suppressed diagnostics.
#requires -Version 7.0
param([switch]$CiOnly)

$ErrorActionPreference = 'Stop'
try {
    $analyzer = Import-Module -Name PSScriptAnalyzer -RequiredVersion 1.25.0 -PassThru
    $scope = if ($CiOnly) { 'ci/' } else { '' }
    Push-Location -LiteralPath (Join-Path -Path $PSScriptRoot -ChildPath '..')
    try {
        # Include new scripts before staging. Fail closed on Git-quoted special paths.
        $files = @(git -c core.quotePath=false ls-files --cached --others --exclude-standard -- `
            ":(icase)${scope}*.ps1" ":(icase)${scope}*.psm1" ":(icase)${scope}*.psd1")
        if ($LASTEXITCODE -ne 0 -or -not $files.Count) { throw 'PowerShell inventory failed or empty.' }

        Write-Output "PSScriptAnalyzer $($analyzer.Version) checking ./${scope} recursively"
        $count = 0
        foreach ($file in $files) {
            if ($file.StartsWith('"') -or -not (Test-Path -LiteralPath $file -PathType Leaf)) {
                throw "Cannot analyze $file"
            }
            $results = Invoke-ScriptAnalyzer -Path $file -IncludeSuppressed -IncludeRule '*'
            foreach ($result in $results) {
                Write-Output ("${file}:$($result.Line):$($result.Column) $($result.Severity) $($result.RuleName) $($result.Message)")
                $count++
            }
        }
        Write-Output "Checked $($files.Count) files, $count findings."
    } finally {
        Pop-Location
    }
} catch {
    [Console]::Error.WriteLine($_.Exception.Message)
    exit 2
}
if ($count) { exit 1 }
exit 0
