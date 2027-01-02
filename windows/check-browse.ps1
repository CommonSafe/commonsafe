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
function Await-State($check, $message) {
    $until = [datetime]::UtcNow.AddSeconds(10)
    do {
        $v = & $check
        if ($v) { return $v }
        Start-Sleep -Milliseconds 100
    } while ([datetime]::UtcNow -lt $until)
    throw $message
}
function Set-Edit($control,$text) {
    if (!$control.Current.NativeWindowHandle) { throw 'Missing native edit handle' }
    [void][BrowseFocus]::SendMessage($control.Current.NativeWindowHandle, 12, 0, $text)
}
function Invoke-DialogCommand($dialog,$id) {
    [void][BrowseFocus]::PostMessage($dialog.Current.NativeWindowHandle, 0x111, $id, 0)
}
function Control-Text($control) { [BrowseFocus]::Text($control.Current.NativeWindowHandle) }
function Native-Name($control) {
    $name = & $probe $control.Current.NativeWindowHandle name
    if ($LASTEXITCODE) { throw 'Native UI Automation name lookup failed' }
    $name
}
function Invoke-Button($button) {
    & $probe $button.Current.NativeWindowHandle invoke
    if ($LASTEXITCODE) { throw 'Native UI Automation Invoke failed' }
}
function Check-DuplicateEntries($main, $search, $tree) {
    $username = ById $main 1007
    $url = ById $main 1008
    $password = ById $main 1009
    $reveal = ById $main 1010
    if (!$username -or !$url -or !$password -or !$reveal) { throw 'Entry detail controls missing' }
    foreach ($label in @(@($username, 'Username'), @($url, 'URL'), @($password, 'Password'))) {
        if ((Native-Name $label[0]) -ne $label[1]) { throw "Missing accessible label: $($label[1])" }
    }
    function Test-ClearDetails {
        !(Control-Text $username) -and !(Control-Text $url) -and !(Control-Text $password) -and
            !$username.Current.IsEnabled -and !$url.Current.IsEnabled -and
            !$password.Current.IsEnabled -and !$reveal.Current.IsEnabled
    }
    function Test-Concealed {
        !(Control-Text $password) -and !$password.Current.IsEnabled -and $reveal.Current.IsEnabled -and
            (Native-Name $reveal) -eq 'Reveal password' -and
            [BrowseFocus]::Query($password.Current.NativeWindowHandle, 0xC6, 0, 0) -eq [IntPtr]::Zero
    }
    function Check-TabOrder($controls) {
        for ($i = 1; $i -lt $controls.Length; ++$i) {
            $next = [BrowseFocus]::GetNextDlgTabItem($main.Current.NativeWindowHandle,
                $controls[$i - 1].Current.NativeWindowHandle, $false)
            if ($next.ToInt64() -ne $controls[$i].Current.NativeWindowHandle) {
                throw 'Unexpected details tab order'
            }
        }
    }
    function Show-Password($expected) {
        Invoke-Button $reveal
        [void](Await-State {
            $password.Current.IsEnabled -and (Control-Text $password) -ceq $expected -and
                (Native-Name $reveal) -eq 'Hide revealed password'
        } 'Reveal did not show the selected duplicate password')
        if (!([BrowseFocus]::GetWindowLong($password.Current.NativeWindowHandle, -16) -band 0x800)) {
            throw 'Revealed password is editable'
        }
    }
    $treeHandle = $tree.Current.NativeWindowHandle
    function Tree-Item($relation, $item) { [BrowseFocus]::Query($treeHandle, 0x110A, $relation, $item) }
    function Select-TreeItem($item) {
        [void][BrowseFocus]::Query($treeHandle, 0x110B, 9, $item)
        if ((Tree-Item 9 0) -ne $item) { throw 'Tree selection failed' }
    }
    Set-Edit $search 'sHaReD lOgIn'
    [void](Await-State { (Count-Rows) -eq 3 } 'Expected a group with two duplicate results')
    $group = Tree-Item 0 0
    $first = Tree-Item 4 $group
    $second = Tree-Item 1 $first
    if (!$first.ToInt64() -or !$second.ToInt64() -or (Tree-Item 1 $second).ToInt64()) {
        throw 'Expected identical titles under the same group'
    }
    Select-TreeItem $group
    if (!(Test-ClearDetails)) { throw 'Group selection exposed details' }

    $expected = @{
        'first-user' = @('https://first.example', 'synthetic-first')
        'second-user' = @('https://second.example', 'synthetic-second')
    }
    foreach ($row in @($first, $second)) {
        Select-TreeItem $row
        $user = Control-Text $username
        if (!$expected.ContainsKey($user)) { throw 'Duplicate row resolved to an unexpected or repeated username' }
        $fields = $expected[$user]
        $expected.Remove($user)
        if ((Control-Text $url) -cne $fields[0]) { throw 'URL did not match the selected duplicate' }
        if (!(Test-Concealed)) { throw 'Changing selection left a password visible' }
        Show-Password $fields[1]
        if ($row -eq $first) {
            $detailsOrder = @($search, $tree)
            $copyEdit = ById $main 1121
            if ($copyEdit -and $copyEdit.Current.IsEnabled) { $detailsOrder += $copyEdit }
            $detailsOrder += @($username, $url, $reveal, $password, (ById $main 1011), (ById $main 1002))
            Check-TabOrder $detailsOrder
            Invoke-Button $reveal
            [void](Await-State { Test-Concealed } 'Conceal did not clear and disable the password field')
            Check-TabOrder @($reveal, (ById $main 1011), (ById $main 1002))
            Show-Password $fields[1]
        }
    }

    Select-TreeItem $group
    if (!(Test-ClearDetails)) { throw 'Moving from a revealed entry to the group exposed details' }
    Select-TreeItem $second
    $lastPassword = if ((Control-Text $username) -ceq 'first-user') { 'synthetic-first' } else { 'synthetic-second' }
    Show-Password $lastPassword
    Set-Edit $search 'absent'
    [void](Await-State { (ByName $main 'No matching titles') -and (Test-ClearDetails) } 'Filtering left entry details visible')
    Set-Edit $search ''
    [void](Await-State { (Count-Rows) -eq 3 } 'Clearing search did not restore duplicate rows')
    Select-TreeItem (Tree-Item 4 (Tree-Item 0 0))
    $expectedPassword = if ((Control-Text $username) -ceq 'first-user') { 'synthetic-first' } else { 'synthetic-second' }
    Show-Password $expectedPassword
    Invoke-Button (ById $main 1002)
    [void](Await-State { (ByName $main 'Vault locked') -and (Test-ClearDetails) } 'Lock left entry details visible')
    if ((Count-Rows) -ne 0 -or $search.Current.IsEnabled) { throw 'Lock left the result tree or search active' }
    'PASS: identical native rows resolve distinct username, URL and password; reveal, conceal, selection change, filtering and lock while visible'
}
try {
    $main = Await-State { $app.Refresh(); if ($app.MainWindowHandle.ToInt64()) {
        [Windows.Automation.AutomationElement]::FromHandle($app.MainWindowHandle)
    }} 'Main window missing'
    foreach ($attempt in @('cancel','wrong','correct')) {
        $open = Await-State { $b = ById $main 1002; if ($b.Current.IsEnabled) { $b } } 'Open button unavailable'
        [void][BrowseFocus]::PostMessage($main.Current.NativeWindowHandle, 0x111, 1002, $open.Current.NativeWindowHandle)
        Write-Output "Testing $attempt"
        $manager = Await-State { ByName $main 'Open a vault' } 'Saved-name manager missing'
        [void](Await-State { ByName $manager 'Open file once...' } 'Open once action missing')
        Invoke-DialogCommand $manager 1
        $picker = Await-State { ByName $main 'Open' } 'File picker missing'
        $edit = Await-State { Find-Control -parent $picker -Property ([Windows.Automation.AutomationElement]::ClassNameProperty) -Value 'Edit' } 'Filename edit missing'
        Set-Edit $edit $file
        Invoke-DialogCommand $picker 1
        $dialog = Await-State { ByName $main 'Unlock vault' } 'Password dialog missing'
        $pw = Await-State { ById $dialog 1003 } 'Password field missing'
        if (![BrowseFocus]::Query($pw.Current.NativeWindowHandle,0xD2,0,0).ToInt64()) { throw 'Password masking is off' }
        if ($attempt -eq 'cancel') { Invoke-DialogCommand $dialog 2; continue }
        if ($attempt -eq 'wrong') {
            Set-Edit $pw 'incorrect'
            Invoke-DialogCommand $dialog 1
            [void](Await-State { ByName $main 'Unlock failed. Check the vault file and master password.' } 'Missing failure feedback')
            continue
        }
        Set-Edit $pw 'commonsafe-test'
        & $probe $pw.Current.NativeWindowHandle
        if ($LASTEXITCODE) { throw 'Native UI Automation password check failed' }
        Invoke-DialogCommand $dialog 1
    }
    $search = Await-State { $s = ById $main 1005; if ($s.Current.IsEnabled) { $s } } 'Search did not receive focus'
    $tree = ById $main 1006
    function Count-Rows { [BrowseFocus]::Query($tree.Current.NativeWindowHandle,0x1105,0,0).ToInt64() }
    if ($Duplicates) {
        Check-DuplicateEntries -main $main -search $search -tree $tree
        if ((Get-FileHash $file).Hash -ne $hash) { throw 'Duplicate fixture changed' }
        'PASS: duplicate fixture SHA-256 unchanged'
        return
    }
    Set-Edit $search 'iNtEr'
    [void](Await-State { (Count-Rows) -eq 2 } 'Expected search result missing')
    Set-Edit $search 'iNtErxyz'
    [void](Await-State { ByName $main 'No matching titles' } 'Expected empty search result')
    Set-Edit $search ''
    [void](Await-State { (Count-Rows) -eq 2 } 'Clearing query did not restore entry')
    $next = [BrowseFocus]::GetNextDlgTabItem($main.Current.NativeWindowHandle,$search.Current.NativeWindowHandle,$false)
    if ($next.ToInt64() -ne $tree.Current.NativeWindowHandle) { throw 'Results tree missing from tab order' }
    # Exercise the minimize notification without changing the user's Windows session.
    [void][BrowseFocus]::PostMessage($main.Current.NativeWindowHandle, 0x0005, 1, 0)
    [void](Await-State { ByName $main 'Vault locked' } 'Minimize notification did not lock the vault')
    if ((Count-Rows) -ne 0 -or (ById $main 1005).Current.IsEnabled) { throw 'Locked UI exposes browse controls' }
    if ((Get-FileHash $file).Hash -ne $hash) { throw 'Fixture changed' }
    'PASS: cancel, wrong password, masked password field, unlock, search, clear, search-to-tree tab order, relock, unchanged fixture'
} catch { Write-Output $_.ScriptStackTrace; throw } finally {
    if (!$app.HasExited) { [void]$app.CloseMainWindow(); if (!$app.WaitForExit(2000)) { $app.Kill() } }
    $app.Dispose()
}
