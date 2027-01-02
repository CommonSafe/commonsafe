param(
    [Parameter(Mandatory)][string]$Executable,
    [Parameter(Mandatory)][string]$Fixture,
    [switch]$Duplicates
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public class BrowseFocus {
    [DllImport("user32", EntryPoint="SendMessageW")] public static extern IntPtr SendMessage(IntPtr hwnd,uint message,IntPtr wParam,IntPtr lParam);
    [DllImport("user32")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd,out int pid);
}
'@
$file = (Resolve-Path $Fixture).Path
$probe = Join-Path (Split-Path (Resolve-Path $Executable).Path) 'check-password.exe'
function Get-NativeName($control) {
    $name = & $probe $control.Current.NativeWindowHandle name
    if ($LASTEXITCODE) { throw 'Native UI Automation name lookup failed' }
    $name
}
$app = Start-Process (Resolve-Path $Executable).Path -PassThru
$scope = [Windows.Automation.TreeScope]::Descendants
function Find-Control($parent, $property, $value) {
    $condition = [Windows.Automation.PropertyCondition]::new($property, $value)
    $parent.FindFirst($scope, $condition)
}
function ByName($parent, $name) { Find-Control -parent $parent -Property ([Windows.Automation.AutomationElement]::NameProperty) -Value $name }
function ById($parent, $id) { Find-Control -parent $parent -Property ([Windows.Automation.AutomationElement]::AutomationIdProperty) -Value ([string]$id) }
function Wait-State($check, $message) {
    $until = [datetime]::UtcNow.AddSeconds(10)
    do {
        $v = & $check
        if ($v) { return $v }
        Start-Sleep -Milliseconds 100
    } while ([datetime]::UtcNow -lt $until)
    throw $message
}
try {
    $main = Wait-State { $app.Refresh(); if ($app.MainWindowHandle.ToInt64()) {
        [Windows.Automation.AutomationElement]::FromHandle($app.MainWindowHandle)
    }} 'Main window missing'
    $shell = New-Object -ComObject WScript.Shell
    function Send-Key($key) {
        $owner = 0
        [void][BrowseFocus]::GetWindowThreadProcessId([BrowseFocus]::GetForegroundWindow(), [ref]$owner)
        if ($owner -ne $app.Id) { throw 'Commonsafe does not own foreground keyboard input' }
        $shell.SendKeys($key)
        Start-Sleep -Milliseconds 180
    }
    if (!$shell.AppActivate($app.Id)) { throw 'Could not activate test instance' }
    Start-Sleep -Milliseconds 300
    Send-Key '%o'
    [void](Wait-State { ByName $main 'Open a vault' } 'Saved-name manager missing')
    Send-Key '{ENTER}'
    [void](Wait-State { ByName $main 'Open' } 'Open dialog missing')
    Send-Key $file
    Send-Key '{ENTER}'
    [void](Wait-State { ByName $main 'Unlock vault' } 'Unlock dialog missing')
    Send-Key 'commonsafe-test'
    Send-Key '{ENTER}'
    [void](Wait-State { ByName $main 'Vault unlocked' } 'Unlock failed')
    Send-Key 'absent'
    [void](Wait-State { ByName $main 'No matching titles' } 'Keyboard search failed')
    Send-Key '{HOME}+{END}'
    Send-Key '{BACKSPACE}'
    [void](Wait-State { ByName $main 'Vault unlocked' } 'Clear search failed')
    Send-Key '{TAB}'
    $tree = ById $main 1006
    $password = ById $main 1009
    $reveal = ById $main 1010
    if (!$tree.Current.HasKeyboardFocus) { throw 'Tab did not move from search to the results tree' }
    Send-Key '{HOME}'
    Send-Key '{RIGHT}'
    function Get-PasswordLength {
        [BrowseFocus]::SendMessage($password.Current.NativeWindowHandle, 0x000E, 0, 0).ToInt64()
    }
    [void](Wait-State {
        $reveal.Current.IsEnabled -and !$password.Current.IsEnabled -and (Get-PasswordLength) -eq 0 -and
            (Get-NativeName $reveal) -eq 'Reveal password'
    } 'Selecting an entry did not leave its password concealed')
    Send-Key '%v'
    [void](Wait-State {
        $password.Current.IsEnabled -and (Get-PasswordLength) -gt 0 -and
            (Get-NativeName $reveal) -eq 'Hide revealed password'
    } 'Alt+V did not reveal the selected entry')
    Send-Key '%v'
    [void](Wait-State {
        !$password.Current.IsEnabled -and (Get-PasswordLength) -eq 0 -and
            (Get-NativeName $reveal) -eq 'Reveal password'
    } 'Alt+V did not conceal the selected entry')
    Send-Key '%v'
    [void](Wait-State { $password.Current.IsEnabled -and (Get-PasswordLength) -gt 0 } 'Could not reveal again before locking')
    Send-Key '%l'
    [void](Wait-State {
        (ByName $main 'Vault locked') -and !$password.Current.IsEnabled -and
            !$reveal.Current.IsEnabled -and (Get-PasswordLength) -eq 0
    } 'Keyboard lock left password details active')
    $kind = if ($Duplicates) { 'duplicate' } else { 'normal' }
    "PASS keyboard $kind fixture unlock, search, select, Alt+V reveal and conceal, lock while revealed"
} catch { Write-Output $_.ScriptStackTrace; throw } finally {
    if (!$app.HasExited) { [void]$app.CloseMainWindow(); if (!$app.WaitForExit(2000)) { $app.Kill() } }
    $app.Dispose()
}
