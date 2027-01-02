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
using System.Text;
public class BrowseFocus {
    [DllImport("user32", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessage(IntPtr hwnd, uint msg, IntPtr w, string text);
    [DllImport("user32")] public static extern bool PostMessage(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32")] public static extern IntPtr GetNextDlgTabItem(IntPtr dialog,IntPtr current,bool previous);
    [DllImport("user32",EntryPoint="SendMessageW")] public static extern IntPtr Query(IntPtr hwnd,uint msg,IntPtr w,IntPtr l);
    [DllImport("user32",EntryPoint="GetWindowLongW")] public static extern int GetWindowLong(IntPtr hwnd,int index);
    [DllImport("user32",EntryPoint="SendMessageW",CharSet=CharSet.Unicode)] private static extern IntPtr ReadText(IntPtr hwnd,uint msg,IntPtr size,StringBuilder text);
    public static string Text(IntPtr hwnd) {
        var buffer = new StringBuilder(Query(hwnd, 14, IntPtr.Zero, IntPtr.Zero).ToInt32() + 1);
        ReadText(hwnd, 13, (IntPtr)buffer.Capacity, buffer);
        return buffer.ToString();
    }
}
'@
$file = (Resolve-Path $Fixture).Path
$hash = (Get-FileHash $file).Hash
$probe = Join-Path (Split-Path (Resolve-Path $Executable).Path) 'check-password.exe'
$app = Start-Process (Resolve-Path $Executable).Path -PassThru
$scope = [Windows.Automation.TreeScope]::Descendants
function Find-Control($parent, $property, $value) {
    $condition = [Windows.Automation.PropertyCondition]::new($property, $value)
    $parent.FindFirst($scope, $condition)
}
function ById($parent, $id) { Find-Control -parent $parent -Property ([Windows.Automation.AutomationElement]::AutomationIdProperty) -Value ([string]$id) }
function ByName($parent, $name) { Find-Control -parent $parent -Property ([Windows.Automation.AutomationElement]::NameProperty) -Value $name }
function Wait-State($check, $message) {
    $until = [datetime]::UtcNow.AddSeconds(10)
    do {
        $v = & $check
        if ($v) { return $v }
        Start-Sleep -Milliseconds 100
    } while ([datetime]::UtcNow -lt $until)
    throw $message
}
function Set-Edit {
    [CmdletBinding(SupportsShouldProcess)]
    param($control, $text)
    if (-not $PSCmdlet.ShouldProcess('owned test edit control', 'Set test text')) { throw 'Test edit was not performed' }
    if (-not $control.Current.NativeWindowHandle) { throw 'Missing native edit handle' }
    [void][BrowseFocus]::SendMessage($control.Current.NativeWindowHandle, 12, 0, $text)
}
function Invoke-DialogCommand($dialog,$id) {
    [void][BrowseFocus]::PostMessage($dialog.Current.NativeWindowHandle, 0x111, $id, 0)
}
function Get-ControlText($control) { [BrowseFocus]::Text($control.Current.NativeWindowHandle) }
function Get-NativeName($control) {
    $name = & $probe $control.Current.NativeWindowHandle name
    if ($LASTEXITCODE) { throw 'Native UI Automation name lookup failed' }
    $name
}
function Invoke-Button($button) {
    & $probe $button.Current.NativeWindowHandle invoke
    if ($LASTEXITCODE) { throw 'Native UI Automation Invoke failed' }
}
function Test-ClearDetail($details) {
    -not (Get-ControlText $details.username) -and -not (Get-ControlText $details.url) -and
        -not (Get-ControlText $details.password) -and -not $details.username.Current.IsEnabled -and
        -not $details.url.Current.IsEnabled -and -not $details.password.Current.IsEnabled -and
        -not $details.reveal.Current.IsEnabled
}
function Test-Concealed($details) {
    -not (Get-ControlText $details.password) -and -not $details.password.Current.IsEnabled -and
        $details.reveal.Current.IsEnabled -and (Get-NativeName $details.reveal) -eq 'Reveal password' -and
        [BrowseFocus]::Query($details.password.Current.NativeWindowHandle, 0xC6, 0, 0) -eq [IntPtr]::Zero
}
function Test-TabOrder($main, $controls) {
    for ($i = 1; $i -lt $controls.Length; ++$i) {
        $next = [BrowseFocus]::GetNextDlgTabItem($main.Current.NativeWindowHandle,
            $controls[$i - 1].Current.NativeWindowHandle, $false)
        if ($next.ToInt64() -ne $controls[$i].Current.NativeWindowHandle) {
            throw 'Unexpected details tab order'
        }
    }
}
function Show-Password($details, $expected) {
    Invoke-Button $details.reveal
    [void](Wait-State {
        $details.password.Current.IsEnabled -and (Get-ControlText $details.password) -ceq $expected -and
            (Get-NativeName $details.reveal) -eq 'Hide revealed password'
    } 'Reveal did not show the selected duplicate password')
    if (-not ([BrowseFocus]::GetWindowLong($details.password.Current.NativeWindowHandle, -16) -band 0x800)) {
        throw 'Revealed password is editable'
    }
}
function Get-TreeItem($treeHandle, $relation, $item) {
    [BrowseFocus]::Query($treeHandle, 0x110A, $relation, $item)
}
function Select-TreeItem($treeHandle, $item) {
    [void][BrowseFocus]::Query($treeHandle, 0x110B, 9, $item)
    if ((Get-TreeItem -treeHandle $treeHandle -relation 9 -item 0) -ne $item) { throw 'Tree selection failed' }
}
function Test-RevealTabOrder($main, $search, $tree, $details, $entryFixture) {
    $detailsOrder = @($search, $tree)
    $copyEdit = ById $main 1121
    if ($copyEdit -and $copyEdit.Current.IsEnabled) { $detailsOrder += $copyEdit }
    $detailsOrder += @($details.username, $details.url, $details.reveal, $details.password,
        (ById $main 1011), (ById $main 1002))
    Test-TabOrder $main $detailsOrder
    Invoke-Button $details.reveal
    [void](Wait-State { Test-Concealed $details } 'Conceal did not clear and disable the password field')
    Test-TabOrder $main @($details.reveal, (ById $main 1011), (ById $main 1002))
    Show-Password $details $entryFixture[1]
}
function Test-DuplicateRowSelection($main, $search, $tree, $treeHandle, $details, $first, $second) {
    $expected = @{
        'first-user' = @('https://first.example', 'synthetic-first')
        'second-user' = @('https://second.example', 'synthetic-second')
    }
    foreach ($row in @($first, $second)) {
        Select-TreeItem $treeHandle $row
        $user = Get-ControlText $details.username
        if (-not $expected.ContainsKey($user)) { throw 'Duplicate row resolved to an unexpected or repeated username' }
        $fields = $expected[$user]
        $expected.Remove($user)
        if ((Get-ControlText $details.url) -cne $fields[0]) { throw 'URL did not match the selected duplicate' }
        if (-not (Test-Concealed $details)) { throw 'Changing selection left a password visible' }
        Show-Password $details $fields[1]
        if ($row -eq $first) {
            Test-RevealTabOrder -main $main -search $search -tree $tree -details $details -entryFixture $fields
        }
    }
}
function Test-FilteredAndLockedDetail($main, $search, $treeHandle, $details, $group, $second) {
    Select-TreeItem $treeHandle $group
    if (-not (Test-ClearDetail $details)) { throw 'Moving from a revealed entry to the group exposed details' }
    Select-TreeItem $treeHandle $second
    $lastPassword = if ((Get-ControlText $details.username) -ceq 'first-user') { 'synthetic-first' } else { 'synthetic-second' }
    Show-Password $details $lastPassword
    Set-Edit $search 'absent'
    [void](Wait-State { (ByName $main 'No matching titles') -and (Test-ClearDetail $details) } 'Filtering left entry details visible')
    Set-Edit $search ''
    [void](Wait-State { (Measure-Row) -eq 3 } 'Clearing search did not restore duplicate rows')
    Select-TreeItem $treeHandle (Get-TreeItem -treeHandle $treeHandle -relation 4 -item (Get-TreeItem -treeHandle $treeHandle -relation 0 -item 0))
    $expectedPassword = if ((Get-ControlText $details.username) -ceq 'first-user') { 'synthetic-first' } else { 'synthetic-second' }
    Show-Password $details $expectedPassword
    Invoke-Button (ById $main 1002)
    [void](Wait-State { (ByName $main 'Vault locked') -and (Test-ClearDetail $details) } 'Lock left entry details visible')
    if ((Measure-Row) -ne 0 -or $search.Current.IsEnabled) { throw 'Lock left the result tree or search active' }
}
function Test-DuplicateEntry($main, $search, $tree) {
    $details = @{
        username = (ById $main 1007)
        url = (ById $main 1008)
        password = (ById $main 1009)
        reveal = (ById $main 1010)
    }
    if (-not $details.username -or -not $details.url -or -not $details.password -or -not $details.reveal) {
        throw 'Entry detail controls missing'
    }
    foreach ($label in @(@($details.username, 'Username'), @($details.url, 'URL'), @($details.password, 'Password'))) {
        if ((Get-NativeName $label[0]) -ne $label[1]) { throw "Missing accessible label: $($label[1])" }
    }
    $treeHandle = $tree.Current.NativeWindowHandle
    Set-Edit $search 'sHaReD lOgIn'
    [void](Wait-State { (Measure-Row) -eq 3 } 'Expected a group with two duplicate results')
    $group = Get-TreeItem -treeHandle $treeHandle -relation 0 -item 0
    $first = Get-TreeItem -treeHandle $treeHandle -relation 4 -item $group
    $second = Get-TreeItem -treeHandle $treeHandle -relation 1 -item $first
    if (-not $first.ToInt64() -or -not $second.ToInt64() -or (Get-TreeItem -treeHandle $treeHandle -relation 1 -item $second).ToInt64()) {
        throw 'Expected identical titles under the same group'
    }
    Select-TreeItem $treeHandle $group
    if (-not (Test-ClearDetail $details)) { throw 'Group selection exposed details' }
    Test-DuplicateRowSelection -main $main -search $search -tree $tree -treeHandle $treeHandle -details $details -first $first -second $second
    Test-FilteredAndLockedDetail -main $main -search $search -treeHandle $treeHandle -details $details -group $group -second $second
    'PASS: identical native rows resolve distinct username, URL and password; reveal, conceal, selection change, filtering and lock while visible'
}

try {
    $main = Wait-State { $app.Refresh(); if ($app.MainWindowHandle.ToInt64()) {
        [Windows.Automation.AutomationElement]::FromHandle($app.MainWindowHandle)
    }} 'Main window missing'
    foreach ($attempt in @('cancel','wrong','correct')) {
        $open = Wait-State { $b = ById $main 1002; if ($b.Current.IsEnabled) { $b } } 'Open button unavailable'
        [void][BrowseFocus]::PostMessage($main.Current.NativeWindowHandle, 0x111, 1002, $open.Current.NativeWindowHandle)
        Write-Output "Testing $attempt"
        $manager = Wait-State { ByName $main 'Open a vault' } 'Saved-name manager missing'
        [void](Wait-State { ByName $manager 'Open file once...' } 'Open once action missing')
        Invoke-DialogCommand $manager 1
        $picker = Wait-State { ByName $main 'Open' } 'File picker missing'
        $edit = Wait-State { Find-Control -parent $picker -Property ([Windows.Automation.AutomationElement]::ClassNameProperty) -Value 'Edit' } 'Filename edit missing'
        Set-Edit $edit $file
        Invoke-DialogCommand $picker 1
        $dialog = Wait-State { ByName $main 'Unlock vault' } 'Password dialog missing'
        $pw = Wait-State { ById $dialog 1003 } 'Password field missing'
        if (![BrowseFocus]::Query($pw.Current.NativeWindowHandle,0xD2,0,0).ToInt64()) { throw 'Password masking is off' }
        if ($attempt -eq 'cancel') { Invoke-DialogCommand $dialog 2; continue }
        if ($attempt -eq 'wrong') {
            Set-Edit $pw 'incorrect'
            Invoke-DialogCommand $dialog 1
            [void](Wait-State { ByName $main 'Unlock failed. Check the vault file and master password.' } 'Missing failure feedback')
            continue
        }
        Set-Edit $pw 'commonsafe-test'
        & $probe $pw.Current.NativeWindowHandle
        if ($LASTEXITCODE) { throw 'Native UI Automation password check failed' }
        Invoke-DialogCommand $dialog 1
    }
    $search = Wait-State { $s = ById $main 1005; if ($s.Current.IsEnabled) { $s } } 'Search did not receive focus'
    $tree = ById $main 1006
    function Measure-Row { [BrowseFocus]::Query($tree.Current.NativeWindowHandle,0x1105,0,0).ToInt64() }
    if ($Duplicates) {
        Test-DuplicateEntry -main $main -search $search -tree $tree
        if ((Get-FileHash $file).Hash -ne $hash) { throw 'Duplicate fixture changed' }
        'PASS: duplicate fixture SHA-256 unchanged'
        return
    }
    Set-Edit $search 'iNtEr'
    [void](Wait-State { (Measure-Row) -eq 2 } 'Expected search result missing')
    Set-Edit $search 'iNtErxyz'
    [void](Wait-State { ByName $main 'No matching titles' } 'Expected empty search result')
    Set-Edit $search ''
    [void](Wait-State { (Measure-Row) -eq 2 } 'Clearing query did not restore entry')
    $next = [BrowseFocus]::GetNextDlgTabItem($main.Current.NativeWindowHandle,$search.Current.NativeWindowHandle,$false)
    if ($next.ToInt64() -ne $tree.Current.NativeWindowHandle) { throw 'Results tree missing from tab order' }
    # Exercise the minimize notification without changing the user's Windows session.
    [void][BrowseFocus]::PostMessage($main.Current.NativeWindowHandle, 0x0005, 1, 0)
    [void](Wait-State { ByName $main 'Vault locked' } 'Minimize notification did not lock the vault')
    if ((Measure-Row) -ne 0 -or (ById $main 1005).Current.IsEnabled) { throw 'Locked UI exposes browse controls' }
    if ((Get-FileHash $file).Hash -ne $hash) { throw 'Fixture changed' }
    'PASS: cancel, wrong password, masked password field, unlock, search, clear, search-to-tree tab order, relock, unchanged fixture'
} catch { Write-Output $_.ScriptStackTrace; throw } finally {
    if (-not $app.HasExited) { [void]$app.CloseMainWindow(); if (-not $app.WaitForExit(2000)) { $app.Kill() } }
    $app.Dispose()
}
