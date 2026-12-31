param(
    [Parameter(Mandatory)]
    [ValidateSet('Configure', 'Build', 'Test', 'Hash')]
    [string]$Stage
)

$ErrorActionPreference = 'Stop'
Push-Location -LiteralPath (Join-Path -Path $PSScriptRoot -ChildPath '..')
try {
    switch ($Stage) {
        'Configure' {
            cmake -S windows -B build/windows -G "Visual Studio 17 2022" -A x64
            exit $LASTEXITCODE
        }
        'Build' {
            cmake --build build/windows --config Release
            exit $LASTEXITCODE
        }
        'Test' {
            ctest --test-dir build/windows -C Release --output-on-failure
            exit $LASTEXITCODE
        }
        'Hash' {
            Push-Location -LiteralPath 'build/windows/Release'
            try {
                Get-FileHash -Algorithm SHA256 -Path Commonsafe.exe,commonsafe_core.dll |
                    ForEach-Object { "$($_.Hash)  $(Split-Path -Leaf -Path $_.Path)" } |
                    Set-Content -Encoding ascii -Path SHA256SUMS.txt
            } finally {
                Pop-Location
            }
        }
    }
} finally {
    Pop-Location
}
exit 0
