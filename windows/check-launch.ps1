param([Parameter(Mandatory)][string]$Executable)
$ErrorActionPreference = 'Stop'
$app = Start-Process -FilePath (Resolve-Path $Executable).Path -PassThru
try {
    $deadline = [DateTime]::UtcNow.AddSeconds(15)
    do {
        $app.Refresh()
        if ($app.HasExited) { throw "Exited before the main window appeared." }
        if ($app.MainWindowHandle -ne 0 -and $app.MainWindowTitle -eq 'Commonsafe') { break }
        Start-Sleep -Milliseconds 100
    } while ([DateTime]::UtcNow -lt $deadline)
    if ($app.MainWindowTitle -ne 'Commonsafe') { throw "Main window did not appear." }
    if (-not $app.CloseMainWindow()) { throw "Main window did not accept Close." }
    if (-not $app.WaitForExit(5000)) { throw "App did not close." }
    if ($app.ExitCode -ne 0) { throw "App exited with code $($app.ExitCode)." }
} finally {
    if (-not $app.HasExited) { $app.Kill() }
    $app.Dispose()
}
