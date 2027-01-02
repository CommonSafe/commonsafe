using namespace System.Windows.Automation
#requires -Version 7.0
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:GITHUB_EVENT_NAME -ne 'workflow_dispatch' -or
    $env:PICKER_RUNNER -ne 'github-hosted' -or $env:RUNNER_OS -ne 'Windows' -or
    $env:GITHUB_JOB -ne 'windows-ordinary-registration') {
    throw 'Hosted ordinary registration dispatch only'
}

# Ordinary hosted acceptance against a fixed repository fictional file only.
# Use normal native controls of the launched process; no capture, desktop search or global input.
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class OrdinaryNamesTest {
    [StructLayout(LayoutKind.Sequential)]
    private struct Rect { public int Left, Top, Right, Bottom; }
    [DllImport("user32")]
    private static extern bool GetWindowRect(IntPtr hwnd,out Rect rect);
    [DllImport("user32")]
    private static extern bool GetClientRect(IntPtr hwnd,out Rect rect);
    [DllImport("user32")]
    private static extern bool SetWindowPos(IntPtr hwnd,IntPtr after,int x,int y,int width,int height,uint flags);
    public static bool ResizeClient(IntPtr hwnd,int width,int height) {
        // The hosted MapDialogRect call across processes failed. Estimate
        // its dialog-unit scale from the fixed 76 x 17 Close button, then use
        // actual window/client extents. The pane assertions prove the result.
        var close = GetDlgItem(hwnd,2);
        if (close == IntPtr.Zero || !GetWindowRect(close,out Rect button) ||
            !GetWindowRect(hwnd,out Rect frame) || !GetClientRect(hwnd,out Rect client)) return false;
        int buttonWidth = button.Right-button.Left;
        int buttonHeight = button.Bottom-button.Top;
        if (buttonWidth <= 0 || buttonHeight <= 0) return false;
        int clientWidth = (int)Math.Round(width*buttonWidth/76.0);
        int clientHeight = (int)Math.Round(height*buttonHeight/17.0);
        int frameWidth = frame.Right-frame.Left-client.Right+client.Left;
        int frameHeight = frame.Bottom-frame.Top-client.Bottom+client.Top;
        return SetWindowPos(hwnd,IntPtr.Zero,0,0,clientWidth+frameWidth,clientHeight+frameHeight,0x16);
    }
    [DllImport("user32", CharSet=CharSet.Unicode)]
    public static extern IntPtr SendMessage(IntPtr hwnd, uint msg, IntPtr w, string text);
    [DllImport("user32",EntryPoint="SendMessageW")]
    public static extern IntPtr Query(IntPtr hwnd,uint msg,IntPtr w,IntPtr l);
    [DllImport("user32")]
    public static extern IntPtr GetNextDlgTabItem(IntPtr parent,IntPtr control,bool previous);
    [DllImport("user32",EntryPoint="SendMessageW",CharSet=CharSet.Unicode)]
    private static extern IntPtr ReadText(IntPtr hwnd,uint msg,IntPtr size,System.Text.StringBuilder text);
    public static string Text(IntPtr hwnd) {
        var buffer = new System.Text.StringBuilder(Query(hwnd,14,IntPtr.Zero,IntPtr.Zero).ToInt32()+1);
        ReadText(hwnd,13,(IntPtr)buffer.Capacity,buffer);
        return buffer.ToString();
    }
    [DllImport("user32")]
    public static extern bool PostMessage(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32")]
    public static extern IntPtr GetWindow(IntPtr hwnd, uint cmd);
    [DllImport("user32")]
    public static extern bool IsChild(IntPtr parent, IntPtr child);
    [DllImport("user32")]
    public static extern IntPtr GetDlgItem(IntPtr parent, int id);
    [DllImport("user32")]
    public static extern int GetDlgCtrlID(IntPtr hwnd);
    [DllImport("user32")]
    public static extern bool IsWindowEnabled(IntPtr hwnd);
    [DllImport("user32")]
    public static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32", CharSet=CharSet.Unicode)]
    private static extern int GetClassName(IntPtr hwnd, System.Text.StringBuilder name, int capacity);
    public static string NativeClass(IntPtr hwnd) {
        var name = new System.Text.StringBuilder(64);
        return GetClassName(hwnd,name,name.Capacity) == 0 ? "" : name.ToString();
    }
}
"@

$executable = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../build/windows/Release/Commonsafe.exe')).Path
$fixture = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../fixtures/compatibility-v1/4.1-aes-argon2id.kdbx')).Path
$hash = (Get-FileHash -LiteralPath $fixture -Algorithm SHA256).Hash
$label = 'CS82-ordinary-' + [guid]::NewGuid().ToString('N').Substring(0,8)
$catalog = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'CommonSafe/VaultDisplayNames.v1'
if (Test-Path -LiteralPath $catalog) { throw 'Expected fresh hosted registration state' }
$publicCorpusKey = 'commonsafe-corpus'
$originalCorpusTitle = 'Caf' + [char]0x00e9 + ' & ' + [char]0x96ea

function Assert-Unchanged {
    if ((Get-FileHash -LiteralPath $fixture -Algorithm SHA256).Hash -ne $hash) {
        throw 'Synthetic fixture changed'
    }
}
function Wait-Condition($Check, $Description) {
    $until = [datetime]::UtcNow.AddSeconds(15)
    do {
        if ($app.HasExited) { throw "App exited during $Description" }
        $result = & $Check
        if ($result) { return $result }
        Start-Sleep -Milliseconds 100
    } while ([datetime]::UtcNow -lt $until)
    throw "Timed out waiting for $Description"
}
function Get-AppRoot {
    $app.Refresh()
    if (-not $app.MainWindowHandle.ToInt64()) { return }
    $root = [AutomationElement]::FromHandle($app.MainWindowHandle)
    if ($root.Current.ProcessId -eq $app.Id -and $root.Current.Name -ceq 'Commonsafe') { $root }
}
function Find-OwnedElement($Parent, $Property, $Value) {
    if (-not $Parent) { return }
    $element = $Parent.FindFirst([TreeScope]::Descendants,[PropertyCondition]::new($Property,$Value))
    if ($element -and $element.Current.ProcessId -ne $app.Id) { throw 'Unexpected UI process' }
    return $element
}
function Find-ControlId($Parent, $Id) {
    Find-OwnedElement -Parent $Parent -Property ([AutomationElement]::AutomationIdProperty) -Value ([string]$Id)
}
function Wait-Dialog($Title, $Owner = $null) {
    Wait-Condition -Description $Title -Check {
        $root = Get-AppRoot
        $parent = if ($Owner) { $Owner } else { $root }
        if (-not $parent -or -not $root) { return }
        $dialog = Find-OwnedElement -Parent $root -Property ([AutomationElement]::NameProperty) -Value $Title
        if (-not $dialog -and $Owner) {
            $dialog = Find-OwnedElement -Parent $Owner -Property ([AutomationElement]::NameProperty) -Value $Title
        }
        if ($dialog -and $dialog.Current.ClassName -eq '#32770' -and
            [OrdinaryNamesTest]::GetWindow($dialog.Current.NativeWindowHandle,4) -eq $parent.Current.NativeWindowHandle) {
            $dialog
        }
    }
}
function Wait-Control($Parent, $Id, $Class) {
    $title = $Parent.Current.Name
    Wait-Condition -Description "enabled $Class $Id in $title" -Check {
        # Direct native children avoid matching a nested Shell view control with the same ID.
        $direct = [OrdinaryNamesTest]::GetDlgItem($Parent.Current.NativeWindowHandle,$Id)
        $item = if ($direct -and [OrdinaryNamesTest]::NativeClass($direct) -ceq $Class) {
            [AutomationElement]::FromHandle($direct)
        } else { Find-ControlId -Parent $Parent -Id $Id }
        if ($item -and $item.Current.ProcessId -ne $app.Id) { throw 'Unexpected UI process' }
        if (-not $item) { return }
        $hwnd = $item.Current.NativeWindowHandle
        if ($hwnd -and [OrdinaryNamesTest]::IsChild($Parent.Current.NativeWindowHandle,$hwnd) -and
            [OrdinaryNamesTest]::GetDlgCtrlID($hwnd) -eq $Id -and
            [OrdinaryNamesTest]::NativeClass($hwnd) -ceq $Class -and
            [OrdinaryNamesTest]::IsWindowEnabled($hwnd) -and
            [OrdinaryNamesTest]::IsWindowVisible($hwnd)) { $item }
    }
}
function Invoke-ControlButton($Parent, $Id) {
    $button = Wait-Control -Parent $Parent -Id $Id -Class 'Button'
    if (-not [OrdinaryNamesTest]::PostMessage($button.Current.NativeWindowHandle,0x00F5,0,0)) {
        throw "Could not click control $Id"
    }
}
function Invoke-Edit($Element, $Value) {
    if (-not $Element -or $Element.Current.ProcessId -ne $app.Id -or -not $Element.Current.IsEnabled -or
        [OrdinaryNamesTest]::NativeClass($Element.Current.NativeWindowHandle) -cne 'Edit' -or
        [OrdinaryNamesTest]::SendMessage($Element.Current.NativeWindowHandle,12,0,$Value) -eq [IntPtr]::Zero) {
        throw 'Native fictional input unavailable'
    }
}
function Get-NameList($Manager) {
    (Wait-Control -Parent $Manager -Id 1112 -Class 'ListBox').Current.NativeWindowHandle
}
function Get-NameCount($Manager) {
    [OrdinaryNamesTest]::SendMessage((Get-NameList -Manager $Manager),0x018B,0,$null).ToInt32()
}
function Select-Name($Manager) {
    $list = Get-NameList -Manager $Manager
    if ((Get-NameCount -Manager $Manager) -ne 1 -or
        [OrdinaryNamesTest]::SendMessage($list,0x0188,0,$null).ToInt32() -ne -1 -or
        [OrdinaryNamesTest]::SendMessage($list,0x018F,-1,$label).ToInt32() -ne 0) {
        throw 'Expected one unselected name'
    }
    if (-not [OrdinaryNamesTest]::PostMessage($list,0x0100,0x24,1) -or
        -not [OrdinaryNamesTest]::PostMessage($list,0x0101,0x24,0xC0000001)) { throw 'Name selection failed' }
    [void](Wait-Condition -Description 'explicit selection' -Check {
        [OrdinaryNamesTest]::SendMessage($list,0x0188,0,$null).ToInt32() -eq 0
    })
}
function Wait-Status($Text) {
    [void](Wait-Condition -Description $Text -Check {
        $root = Get-AppRoot
        $status = Find-ControlId -Parent $root -Id 1001
        $status -and $status.Current.Name -ceq $Text
    })
}
function Open-Manager {
    $root = Wait-Condition -Description 'ordinary main window' -Check { Get-AppRoot }
    Invoke-ControlButton -Parent $root -Id 1002
    Wait-Dialog -Title 'Open a vault'
}
function Invoke-AddName($Manager) {
    $edit = Wait-Control -Parent $Manager -Id 1113 -Class 'Edit'
    Invoke-Edit -Element $edit -Value $label
    Invoke-ControlButton -Parent $Manager -Id 1114
}
function Invoke-Picker($Cancel = $false, $Path = $fixture, $ExpectedEntries = $true) {
    $picker = Wait-Dialog -Title 'Open'
    if ($Cancel) {
        Invoke-ControlButton -Parent $picker -Id 2
        Wait-Status -Text 'Selection cancelled. No saved names changed.'
        return
    }
    $edit = Wait-Condition -Description 'native filename edit' -Check {
        $control = Find-ControlId -Parent $picker -Id 'FileNameControlHost'
        if (-not $control) { $control = Find-ControlId -Parent $picker -Id 1148 }
        if ($control -and $control.Current.ClassName -eq 'Edit') { $control }
        elseif ($control) {
            Find-OwnedElement -Parent $control -Property ([AutomationElement]::ClassNameProperty) -Value 'Edit'
        }
    }
    Invoke-Edit -Element $edit -Value $Path
    Write-Output 'Native filename supplied; waiting for Open'
    Invoke-ControlButton -Parent $picker -Id 1
    $unlock = Wait-Dialog -Title 'Unlock vault'
    Write-Output 'Ordinary unlock dialog reached'
    $password = Wait-Control -Parent $unlock -Id 1003 -Class 'Edit'
    Invoke-Edit -Element $password -Value $publicCorpusKey
    Invoke-ControlButton -Parent $unlock -Id 1
    $expectedStatus = if ($ExpectedEntries) { 'Vault unlocked' } else { 'No entries' }
    Wait-Status -Text $expectedStatus
    $root = Get-AppRoot
    $lockButton = Wait-Control -Parent $root -Id 1002 -Class 'Button'
    if ($lockButton.Current.Name.Replace('&','') -cne 'Lock vault') { throw 'Vault did not unlock' }
    $tree = Find-ControlId -Parent $root -Id 1006
    if (-not $tree -or -not $tree.Current.IsEnabled) { throw 'Actual ordinary entry tree was unavailable' }
    $count = [OrdinaryNamesTest]::SendMessage($tree.Current.NativeWindowHandle,0x1105,0,$null).ToInt64()
    if (($ExpectedEntries -and $count -le 0) -or (-not $ExpectedEntries -and $count -ne 0)) {
        throw 'Unexpected ordinary fixture entry count'
    }
    Assert-Unchanged
}
function Invoke-Lock {
    Invoke-ControlButton -Parent (Get-AppRoot) -Id 1002
    Wait-Status -Text 'Vault locked'
}
function Invoke-Close {
    Invoke-ControlButton -Parent (Get-AppRoot) -Id 2
    if (-not $app.WaitForExit(10000) -or $app.ExitCode -ne 0) { throw 'Normal app close failed' }
}

foreach ($phase in 'register','reopen','forgotten') {
    $app = Start-Process -FilePath $executable -WindowStyle Normal -PassThru
    try {
        [void](Wait-Condition -Description 'ordinary main window' -Check { Get-AppRoot })
        $manager = Open-Manager
        if ($phase -eq 'register') {
            if ((Get-NameCount -Manager $manager) -ne 0) { throw 'Unexpected saved names' }
            Invoke-AddName -Manager $manager
            Invoke-Picker -Cancel $true
            $manager = Open-Manager
            if ((Get-NameCount -Manager $manager) -ne 0 -or (Test-Path -LiteralPath $catalog)) {
                throw 'Cancel saved a registration'
            }
            Write-Output 'PASS ordinary native picker cancellation, no metadata'
            Invoke-AddName -Manager $manager
            Invoke-Picker
            Invoke-Lock
            $manager = Open-Manager
            if ((Get-NameCount -Manager $manager) -ne 1) { throw 'Expected persisted name' }
            Invoke-ControlButton -Parent $manager -Id 2
            Write-Output 'PASS ordinary native read-only unlock and name registration'
        } elseif ($phase -eq 'reopen') {
            Select-Name -Manager $manager
            Write-Output 'Persisted name explicitly selected after relaunch'
            Invoke-ControlButton -Parent $manager -Id 1115
            Invoke-Picker
            Invoke-Lock
            $manager = Open-Manager
            Select-Name -Manager $manager
            Invoke-ControlButton -Parent $manager -Id 1116
            $confirm = Wait-Dialog -Title 'Forget vault name' -Owner $manager
            Invoke-ControlButton -Parent $confirm -Id 6
            [void](Wait-Condition -Description 'metadata forgotten' -Check { (Get-NameCount -Manager $manager) -eq 0 })
            Invoke-ControlButton -Parent $manager -Id 2
            Write-Output 'PASS ordinary relaunch, explicit reselect, lock and confirmed Forget'
        } else {
            if ((Get-NameCount -Manager $manager) -ne 0) { throw 'Forgotten name survived relaunch' }
            Invoke-ControlButton -Parent $manager -Id 2
            Write-Output 'PASS forgotten metadata stays removed after relaunch'
        }
        Invoke-Close
    } finally {
        if (-not $app.HasExited) { $app.Kill(); [void]$app.WaitForExit(5000) }
        $app.Dispose()
        Assert-Unchanged
    }
}
Write-Output "PASS source fixture unchanged SHA-256 $hash"

function Invoke-CreateName($Manager) {
    $edit = Wait-Control -Parent $Manager -Id 1113 -Class 'Edit'
    Invoke-Edit -Element $edit -Value $label
    Invoke-ControlButton -Parent $Manager -Id 1118
}
function Write-FolderPickerDiagnostic($Folder) {
    # IFileDialog's FOS_PICKFOLDERS control identity is different from GetOpenFileName.
    $observed = @($folder.FindAll([TreeScope]::Descendants,[PropertyCondition]::new(
        [AutomationElement]::ClassNameProperty,'Edit')) | Where-Object { $_.Current.ProcessId -eq $app.Id })
    foreach ($item in $observed) {
        Write-Output ("Folder picker edit ID={0}, control={1}, visible={2}, folder-label={3}" -f
            $item.Current.AutomationId,[OrdinaryNamesTest]::GetDlgCtrlID($item.Current.NativeWindowHandle),
            [OrdinaryNamesTest]::IsWindowVisible($item.Current.NativeWindowHandle),
            ($item.Current.Name -in 'Folder:','Folder','File name:','File name'))
    }
}
function Find-FolderPickerEdit($Folder) {
        foreach ($identity in 'FileNameControlHost','1148','1152') {
            $control = Find-ControlId -Parent $folder -Id $identity
            if ($control -and $control.Current.ClassName -eq 'Edit') { return $control }
            if ($control) {
                $child = Find-OwnedElement -Parent $control -Property ([AutomationElement]::ClassNameProperty) -Value 'Edit'
                if ($child) { return $child }
            }
        }
        $edits = $folder.FindAll([TreeScope]::Descendants,[PropertyCondition]::new(
            [AutomationElement]::ClassNameProperty,'Edit'))
        foreach ($candidate in $edits) {
            if ($candidate.Current.ProcessId -ne $app.Id) { continue }
            $name = $candidate.Current.Name
            if ($name -in 'Folder:','Folder','File name:','File name') { return $candidate }
        }
}
function Invoke-CreateFolder($Directory, $Cancel = $false) {
    $folder = Wait-Dialog -Title 'Choose local folder for new vault'
    if ($Cancel) {
        Invoke-ControlButton -Parent $folder -Id 2
        Wait-Status -Text 'Selection cancelled. No saved names changed.'
        return
    }
    Write-FolderPickerDiagnostic -Folder $folder
    $edit = Wait-Condition -Description 'native directory edit' -Check { Find-FolderPickerEdit -Folder $folder }
    Invoke-Edit -Element $edit -Value $Directory
    Invoke-ControlButton -Parent $folder -Id 1
}
function Invoke-CreatePassword($Mismatch = $false) {
    $prompt = Wait-Dialog -Title 'Create new local vault'
    $password = Wait-Control -Parent $prompt -Id 1003 -Class 'Edit'
    $confirmation = Wait-Control -Parent $prompt -Id 1119 -Class 'Edit'
    Invoke-Edit -Element $password -Value $publicCorpusKey
    if ($Mismatch) {
        Invoke-Edit -Element $confirmation -Value 'wrong fictional confirmation'
        Invoke-ControlButton -Parent $prompt -Id 1
        [void](Wait-Condition -Description 'confirmation rejected' -Check {
            $notice = Find-ControlId -Parent $prompt -Id 1120
            $notice -and $notice.Current.Name -ceq 'Enter the same nonempty master password twice.'
        })
        Invoke-Edit -Element $password -Value $publicCorpusKey
    }
    Invoke-Edit -Element $confirmation -Value $publicCorpusKey
    Invoke-ControlButton -Parent $prompt -Id 1
}

$label = 'CS82-created-' + [guid]::NewGuid().ToString('N').Substring(0,8)
$creationDirectory = Join-Path $env:RUNNER_TEMP ('commonsafe-creation-' + [guid]::NewGuid().ToString('N'))
$createdFile = Join-Path $creationDirectory ($label + '.kdbx')
[void](New-Item -Path $creationDirectory -ItemType Directory -ErrorAction Stop)
$app = Start-Process -FilePath $executable -WindowStyle Normal -PassThru
try {
    [void](Wait-Condition -Description 'ordinary main window' -Check { Get-AppRoot })
    $manager = Open-Manager
    if ((Get-NameCount -Manager $manager) -ne 0) { throw 'Expected empty names before creation' }
    Invoke-CreateName -Manager $manager
    Invoke-CreateFolder -Directory $creationDirectory -Cancel $true
    if ((Get-ChildItem -LiteralPath $creationDirectory -Force).Count -ne 0) { throw 'Cancelled creation left a file' }
    $manager = Open-Manager
    if ((Get-NameCount -Manager $manager) -ne 0) { throw 'Cancel registered a name' }
    Write-Output 'PASS ordinary creation folder cancellation, no file or registration'
    Invoke-CreateName -Manager $manager
    Invoke-CreateFolder -Directory $creationDirectory
    Invoke-CreatePassword -Mismatch $true
    Wait-Status -Text 'New local vault created. Choose its file by name to unlock.'
    if (-not (Test-Path -LiteralPath $createdFile -PathType Leaf)) { throw 'Ordinary new vault was not published' }
    $createdBytes = [IO.File]::ReadAllBytes($createdFile)
    if (($createdBytes | Select-Object -First 12) -join ',' -cne '3,217,162,154,103,251,75,181,1,0,4,0') {
        throw 'New vault does not have KDBX 4.1 header'
    }
    $createdHash = (Get-FileHash -LiteralPath $createdFile -Algorithm SHA256).Hash
    $manager = Open-Manager
    if ((Get-NameCount -Manager $manager) -ne 1) { throw 'Expected one new name' }
    Write-Output 'PASS ordinary creation confirmed and encrypted file published'
    Invoke-CreateName -Manager $manager
    Invoke-CreateFolder -Directory $creationDirectory
    Invoke-CreatePassword
    Wait-Status -Text 'A vault with that filename already exists. It was not changed.'
    if ((Get-FileHash -LiteralPath $createdFile -Algorithm SHA256).Hash -ne $createdHash -or
        (Get-ChildItem -LiteralPath $creationDirectory -Force).Count -ne 1) { throw 'Collision altered file or left staging' }
    $manager = Open-Manager
    if ((Get-NameCount -Manager $manager) -ne 1) { throw 'Collision registered another name' }
    Invoke-ControlButton -Parent $manager -Id 2
    Write-Output 'PASS ordinary creation collision preserved file and name'
    Invoke-Close
} finally {
    if (-not $app.HasExited) { $app.Kill(); [void]$app.WaitForExit(5000) }
    $app.Dispose()
}
$app = Start-Process -FilePath $executable -WindowStyle Normal -PassThru
try {
    [void](Wait-Condition -Description 'ordinary main window' -Check { Get-AppRoot })
    $manager = Open-Manager
    Select-Name -Manager $manager
    Invoke-ControlButton -Parent $manager -Id 1115
    Invoke-Picker -Path $createdFile -ExpectedEntries $false
    Invoke-Lock
    $manager = Open-Manager
    Select-Name -Manager $manager
    Invoke-ControlButton -Parent $manager -Id 1116
    $confirm = Wait-Dialog -Title 'Forget vault name' -Owner $manager
    Invoke-ControlButton -Parent $confirm -Id 6
    [void](Wait-Condition -Description 'created name forgotten' -Check { (Get-NameCount -Manager $manager) -eq 0 })
    Invoke-ControlButton -Parent $manager -Id 2
    Invoke-Close
    if ((Get-FileHash -LiteralPath $createdFile -Algorithm SHA256).Hash -ne $createdHash) { throw 'Created file changed' }
    Write-Output 'PASS ordinary creation relaunch, explicit unlock empty vault, lock and Forget unchanged'
} finally {
    if (-not $app.HasExited) { $app.Kill(); [void]$app.WaitForExit(5000) }
    $app.Dispose()
}
Assert-Unchanged

# Ordinary read-first copy editing, using the actual main dialog and its existing lock boundary.
function Select-OrdinaryEntry($Title,$SkipEditTabContract = $false) {
    $root = Get-AppRoot
    Invoke-Edit -Element (Wait-Control -Parent $root -Id 1005 -Class 'Edit') -Value $Title
    $tree = Wait-Control -Parent $root -Id 1006 -Class 'SysTreeView32'
    $handle = $tree.Current.NativeWindowHandle
    $expectedCount = if ($Title -ceq $originalCorpusTitle) { 3 } else { 2 }
    [void](Wait-Condition -Description "expected fictional tree count $expectedCount" -Check {
        [OrdinaryNamesTest]::Query($handle,0x1105,0,0).ToInt32() -eq $expectedCount
    })
    $group = [OrdinaryNamesTest]::Query($handle,0x110A,0,0)
    $row = [OrdinaryNamesTest]::Query($handle,0x110A,4,$group)
    $found = $false
    while ($row.ToInt64()) {
        [void][OrdinaryNamesTest]::Query($handle,0x110B,9,$row)
        if ([OrdinaryNamesTest]::Query($handle,0x110A,9,0) -ne $row) { throw 'Ordinary entry selection failed' }
        $user = Wait-Control -Parent $root -Id 1007 -Class 'Edit'
        if ([OrdinaryNamesTest]::Text($user.Current.NativeWindowHandle) -ceq ' first <user> ') {
            $found = $true
            break
        }
        $row = [OrdinaryNamesTest]::Query($handle,0x110A,1,$row)
    }
    if (-not $found) { throw 'Expected fictional entry identity not found among duplicate titles' }
    $heading = Wait-Control -Parent $root -Id 1100 -Class 'Static'
    # Native caption syntax doubles literal ampersands, while UI Automation must expose the original title.
    if ([OrdinaryNamesTest]::Text($heading.Current.NativeWindowHandle) -cne $Title.Replace('&','&&')) {
        throw 'Native entry title caption does not match the selected entry'
    }
    if ($heading.Current.Name -cne $Title) { throw 'Read-only entry title was not presented accessibly' }
    $edit = Wait-Control -Parent $root -Id 1121 -Class 'Button'
    if (-not $SkipEditTabContract -and
        [OrdinaryNamesTest]::GetNextDlgTabItem($root.Current.NativeWindowHandle,$handle,$false) -ne
        $edit.Current.NativeWindowHandle) { throw 'Edit copy action missing from native tab order' }
}
function Invoke-CopyDraft($Title,$Name,$Folder,$FixtureKey) {
    $root = Get-AppRoot
    Invoke-ControlButton -Parent $root -Id 1121
    Invoke-Edit -Element (Wait-Control -Parent $root -Id 1125 -Class 'Edit') -Value $Title
    Invoke-Edit -Element (Wait-Control -Parent $root -Id 1127 -Class 'Edit') -Value $Folder
    Invoke-Edit -Element (Wait-Control -Parent $root -Id 1129 -Class 'Edit') -Value $Name
    Invoke-Edit -Element (Wait-Control -Parent $root -Id 1131 -Class 'Edit') -Value $FixtureKey
}
$label = 'CS82-edited-' + [guid]::NewGuid().ToString('N').Substring(0,8)
$editFolder = Join-Path $env:RUNNER_TEMP ('commonsafe-edit-' + [guid]::NewGuid().ToString('N'))
[void](New-Item -ItemType Directory -Path $editFolder)
$editedFile = Join-Path $editFolder ($label + '.kdbx')
$app = Start-Process -FilePath $executable -WindowStyle Normal -PassThru
try {
    [void](Wait-Condition -Description 'ordinary main window' -Check { Get-AppRoot })
    $manager = Open-Manager
    if ((Get-NameCount -Manager $manager) -ne 0) { throw 'Expected empty names before copy editing' }
    Invoke-ControlButton -Parent $manager -Id 1
    Invoke-Picker
    Select-OrdinaryEntry -Title $originalCorpusTitle
    Invoke-CopyDraft -Title 'Discarded change' -Name $label -Folder $editFolder -FixtureKey $publicCorpusKey
    Invoke-ControlButton -Parent (Get-AppRoot) -Id 1133
    Wait-Status -Text 'Edit cancelled. Original unchanged.'
    if ((Get-ChildItem -LiteralPath $editFolder -Force).Count -ne 0) { throw 'Cancelled edit left a file' }
    Assert-Unchanged
    Write-Output 'PASS ordinary native edit cancel leaves original and destination unchanged'
    Invoke-CopyDraft -Title 'Oversized destination' -Name ('a' * 65) -Folder $editFolder -FixtureKey $publicCorpusKey
    Invoke-ControlButton -Parent (Get-AppRoot) -Id 1132
    Wait-Status -Text 'Copy input is missing or exceeds the supported limit. No copy saved.'
    if ((Get-ChildItem -LiteralPath $editFolder -Force).Count -ne 0) { throw 'Oversized name published a truncated copy' }
    Invoke-CopyDraft -Title 'Oversized replacement' -Name $label -Folder $editFolder -FixtureKey $publicCorpusKey
    $root = Get-AppRoot
    $value = Wait-Control -Parent $root -Id 1125 -Class 'Edit'
    Invoke-Edit -Element $value -Value ('a' * 1025)
    Invoke-ControlButton -Parent $root -Id 1132
    Wait-Status -Text 'Enter a local folder, valid name, field value and master password.'
    Invoke-ControlButton -Parent $root -Id 1133
    Wait-Status -Text 'Edit cancelled. Original unchanged.'
    if ((Get-ChildItem -LiteralPath $editFolder -Force).Count -ne 0) { throw 'Oversized value published a truncated copy' }
    Invoke-CopyDraft -Title 'Native limit notification' -Name ('b' * 64) -Folder $editFolder -FixtureKey $publicCorpusKey
    $root = Get-AppRoot
    $nameControl = Wait-Control -Parent $root -Id 1129 -Class 'Edit'
    $nameHandle = $nameControl.Current.NativeWindowHandle
    [void][OrdinaryNamesTest]::Query($nameHandle,0x00B1,64,64) # EM_SETSEL, full native input
    [void][OrdinaryNamesTest]::Query($nameHandle,0x0102,99,1) # WM_CHAR: explicit excess keystroke
    Wait-Status -Text 'Copy input exceeds the supported limit. No copy saved.'
    if ((Get-ChildItem -LiteralPath $editFolder -Force).Count -ne 0) { throw 'Native overflow published a copy' }
    Assert-Unchanged
    Write-Output 'PASS ordinary native overlength destination, replacement and native input limit refuse publication'
    Invoke-CopyDraft -Title 'Locked draft' -Name $label -Folder $editFolder -FixtureKey $publicCorpusKey
    Invoke-Lock
    if ((Get-ChildItem -LiteralPath $editFolder -Force).Count -ne 0) { throw 'Lock published a draft' }
    $root = Get-AppRoot
    foreach ($id in 1125,1131) {
        $control = [OrdinaryNamesTest]::GetDlgItem($root.Current.NativeWindowHandle,$id)
        if ([OrdinaryNamesTest]::IsWindowVisible($control) -or [OrdinaryNamesTest]::Text($control)) {
            throw 'Lock did not clear and hide draft controls'
        }
    }
    $manager = Open-Manager
    Invoke-ControlButton -Parent $manager -Id 1
    Invoke-Picker
    Select-OrdinaryEntry -Title $originalCorpusTitle
    Invoke-CopyDraft -Title 'Wrong master key' -Name $label -Folder $editFolder -FixtureKey ([guid]::NewGuid().ToString())
    Invoke-ControlButton -Parent (Get-AppRoot) -Id 1132
    Wait-Status -Text 'Could not save copy. Original unchanged.'
    if ((Get-ChildItem -LiteralPath $editFolder -Force).Count -ne 0) { throw 'Wrong master key published output' }
    Assert-Unchanged
    $manager = Open-Manager
    Invoke-ControlButton -Parent $manager -Id 1
    Invoke-Picker
    Select-OrdinaryEntry -Title $originalCorpusTitle
    Write-Output 'PASS actual ordinary edit lock clears draft, wrong key refuses publication, valid reopen permits retry'
    Invoke-CopyDraft -Title 'Garden updated' -Name $label -Folder $editFolder -FixtureKey $publicCorpusKey
    Invoke-ControlButton -Parent (Get-AppRoot) -Id 1132
    Wait-Status -Text 'Encrypted copy saved. Reopen its name to verify.'
    if (-not (Test-Path -LiteralPath $editedFile -PathType Leaf)) { throw 'Encrypted edited copy not published' }
    $copyHash = (Get-FileHash -LiteralPath $editedFile -Algorithm SHA256).Hash
    if ($copyHash -eq $hash -or (Get-ChildItem -LiteralPath $editFolder -Force).Count -ne 1) {
        throw 'Edited copy not independently encrypted or left staging'
    }
    Assert-Unchanged
    $manager = Open-Manager
    Select-Name -Manager $manager
    Invoke-ControlButton -Parent $manager -Id 1115
    Invoke-Picker -Path $editedFile
    Select-OrdinaryEntry -Title 'Garden updated'
    Invoke-Lock
    Write-Output 'PASS ordinary native separate-copy save, registration, reopen and edited title'
    $manager = Open-Manager
    Invoke-ControlButton -Parent $manager -Id 1
    Invoke-Picker
    Select-OrdinaryEntry -Title $originalCorpusTitle
    Invoke-CopyDraft -Title 'Do not replace' -Name $label -Folder $editFolder -FixtureKey $publicCorpusKey
    Invoke-ControlButton -Parent (Get-AppRoot) -Id 1132
    Wait-Status -Text 'A copy with that name exists. No files changed.'
    if ((Get-FileHash -LiteralPath $editedFile -Algorithm SHA256).Hash -ne $copyHash -or
        (Get-ChildItem -LiteralPath $editFolder -Force).Count -ne 1) { throw 'Edit collision modified output' }
    Assert-Unchanged
    $manager = Open-Manager
    Select-Name -Manager $manager
    Invoke-ControlButton -Parent $manager -Id 1116
    $confirm = Wait-Dialog -Title 'Forget vault name' -Owner $manager
    Invoke-ControlButton -Parent $confirm -Id 6
    [void](Wait-Condition -Description 'copy name forgotten' -Check { (Get-NameCount -Manager $manager) -eq 0 })
    Invoke-ControlButton -Parent $manager -Id 2
    if ((Get-FileHash -LiteralPath $editedFile -Algorithm SHA256).Hash -ne $copyHash) { throw 'Copy changed after Forget' }
    Write-Output 'PASS ordinary edit collision, verified source unchanged, confirmed Forget leaves copy unchanged'
    # Queue Close directly behind Save. Lock remains immediate, but the window
    # must survive until the actual result can be accurately reported.
    $closeFolder = Join-Path $env:RUNNER_TEMP ('commonsafe-close-' + [guid]::NewGuid().ToString('N'))
    [void](New-Item -ItemType Directory -Path $closeFolder -ErrorAction Stop)
    $manager = Open-Manager
    Invoke-ControlButton -Parent $manager -Id 1
    Invoke-Picker
    Select-OrdinaryEntry -Title $originalCorpusTitle
    Invoke-CopyDraft -Title 'Close during save' -Name $label -Folder $closeFolder -FixtureKey $publicCorpusKey
    $root = Get-AppRoot
    $window = $root.Current.NativeWindowHandle
    Invoke-ControlButton -Parent $root -Id 1132
    if (-not [OrdinaryNamesTest]::PostMessage($window,0x0010,0,0)) { throw 'Could not request close' }
    $savedMessage = 'Encrypted copy saved. Add its existing file when ready.'
    $outcome = Wait-Condition -Description 'locked copy result after Close' -Check {
        $status = Find-ControlId -Parent (Get-AppRoot) -Id 1001
        if ($status -and $status.Current.Name -cin @('Copy cancelled. Original unchanged.', $savedMessage)) {
            $status.Current.Name
        }
    }
    $published = Test-Path -LiteralPath (Join-Path $closeFolder ($label + '.kdbx')) -PathType Leaf
    if ($published -ne ($outcome -ceq $savedMessage) -or
        @(Get-ChildItem -LiteralPath $closeFolder -Force).Count -ne [int]$published) {
        throw 'Close result disagreed with actual publication'
    }
    Assert-Unchanged
    Invoke-Close
    if ((Get-FileHash -LiteralPath $editedFile -Algorithm SHA256).Hash -ne $copyHash) {
        throw 'Verified copy changed after Forget and normal close'
    }
    Write-Output 'PASS actual native close locks and reports the ordinary copy outcome before dismissal'
} finally {
    if (-not $app.HasExited) { $app.Kill(); [void]$app.WaitForExit(5000) }
    $app.Dispose()
}
Assert-Unchanged

# Add the first entry to the actual newly-created ordinary vault, not a synthetic writer.
function Invoke-AddDraft($Title,$Name,$Folder,$FixtureKey,$Username = 'fictional-user') {
    $root = Get-AppRoot
    Invoke-ControlButton -Parent $root -Id 1135
    Invoke-Edit -Element (Wait-Control -Parent $root -Id 1125 -Class 'Edit') -Value $Title
    Invoke-Edit -Element (Wait-Control -Parent $root -Id 1137 -Class 'Edit') -Value $Username
    Invoke-Edit -Element (Wait-Control -Parent $root -Id 1139 -Class 'Edit') -Value 'https://example.invalid'
    Invoke-Edit -Element (Wait-Control -Parent $root -Id 1141 -Class 'Edit') -Value ([guid]::NewGuid().ToString())
    Invoke-Edit -Element (Wait-Control -Parent $root -Id 1127 -Class 'Edit') -Value $Folder
    Invoke-Edit -Element (Wait-Control -Parent $root -Id 1129 -Class 'Edit') -Value $Name
    Invoke-Edit -Element (Wait-Control -Parent $root -Id 1131 -Class 'Edit') -Value $FixtureKey
}
function Open-EmptyOrdinaryVault {
    $manager = Open-Manager
    Invoke-ControlButton -Parent $manager -Id 1
    Invoke-Picker -Path $createdFile -ExpectedEntries $false
}
$label = 'CS83-populated-' + [guid]::NewGuid().ToString('N').Substring(0,8)
$populated = Join-Path $creationDirectory ($label + '.kdbx')
$app = Start-Process -FilePath $executable -WindowStyle Normal -PassThru
try {
    Open-EmptyOrdinaryVault
    Invoke-AddDraft -Title 'Discarded' -Name $label -Folder $creationDirectory -FixtureKey $publicCorpusKey
    Invoke-ControlButton -Parent (Get-AppRoot) -Id 1133
    Wait-Status -Text 'Add cancelled. Original unchanged.'
    Invoke-AddDraft -Title 'Oversized entry field' -Name $label -Folder $creationDirectory -FixtureKey $publicCorpusKey
    $root = Get-AppRoot
    $field = Wait-Control -Parent $root -Id 1141 -Class 'Edit'
    Invoke-Edit -Element $field -Value ('a' * 1025)
    Invoke-ControlButton -Parent $root -Id 1132
    Wait-Status -Text 'One of the new entry fields exceeds the supported size.'
    Invoke-ControlButton -Parent $root -Id 1133
    Wait-Status -Text 'Add cancelled. Original unchanged.'
    if (Test-Path -LiteralPath $populated) { throw 'Oversized entry field published a truncated copy' }
    Invoke-AddDraft -Title 'Locked' -Name $label -Folder $creationDirectory -FixtureKey $publicCorpusKey
    Invoke-Lock
    $root = Get-AppRoot
    foreach ($id in 1125,1131,1137,1139,1141) {
        $control = [OrdinaryNamesTest]::GetDlgItem($root.Current.NativeWindowHandle,$id)
        if ([OrdinaryNamesTest]::IsWindowVisible($control) -or [OrdinaryNamesTest]::Text($control)) {
            throw 'Lock did not clear and hide add fields'
        }
    }
    Open-EmptyOrdinaryVault
    Invoke-AddDraft -Title 'Wrong key' -Name $label -Folder $creationDirectory -FixtureKey ([guid]::NewGuid().ToString())
    Invoke-ControlButton -Parent (Get-AppRoot) -Id 1132
    Wait-Status -Text 'Could not save copy. Original unchanged.'
    if ((Test-Path -LiteralPath $populated) -or (Get-ChildItem -LiteralPath $creationDirectory -Force).Count -ne 1) {
        throw 'Cancelled, locked, or wrong-key add left a file'
    }
    # Queue Close directly behind Save. The locked window must report the outcome
    # even if publication wins before cancellation reaches the worker.
    $closeFolder = Join-Path $env:RUNNER_TEMP ('commonsafe-close-' + [guid]::NewGuid().ToString('N'))
    [void](New-Item -ItemType Directory -Path $closeFolder -ErrorAction Stop)
    Open-EmptyOrdinaryVault
    Invoke-AddDraft -Title 'Close during save' -Name $label -Folder $closeFolder -FixtureKey $publicCorpusKey
    $root = Get-AppRoot
    $window = $root.Current.NativeWindowHandle
    Invoke-ControlButton -Parent $root -Id 1132
    if (-not [OrdinaryNamesTest]::PostMessage($window,0x0010,0,0)) { throw 'Could not request close' }
    $savedMessage = 'Encrypted copy saved. Add its existing file when ready.'
    $outcome = Wait-Condition -Description 'locked Add Entry result after Close' -Check {
        $status = Find-ControlId -Parent (Get-AppRoot) -Id 1001
        if ($status -and $status.Current.Name -cin @('Copy cancelled. Original unchanged.', $savedMessage)) {
            $status.Current.Name
        }
    }
    $published = Test-Path -LiteralPath (Join-Path $closeFolder ($label + '.kdbx')) -PathType Leaf
    if ($published -ne ($outcome -ceq $savedMessage) -or
        @(Get-ChildItem -LiteralPath $closeFolder -Force).Count -ne [int]$published -or
        (Get-FileHash -LiteralPath $createdFile -Algorithm SHA256).Hash -ne $createdHash) {
        throw 'Close result disagreed with publication or left unexpected files'
    }
    Invoke-Close
    $app.Dispose()
    $app = Start-Process -FilePath $executable -WindowStyle Normal -PassThru
    Open-EmptyOrdinaryVault
    Invoke-AddDraft -Title 'First fictional entry' -Name $label -Folder $creationDirectory -FixtureKey $publicCorpusKey
    Invoke-ControlButton -Parent (Get-AppRoot) -Id 1132
    Wait-Status -Text 'Encrypted copy saved. Reopen its name to verify.'
    $populatedHash = (Get-FileHash -LiteralPath $populated -Algorithm SHA256).Hash
    Open-EmptyOrdinaryVault
    Invoke-AddDraft -Title 'Must not replace' -Name $label -Folder $creationDirectory -FixtureKey $publicCorpusKey
    Invoke-ControlButton -Parent (Get-AppRoot) -Id 1132
    Wait-Status -Text 'A copy with that name exists. No files changed.'
    $manager = Open-Manager
    Select-Name -Manager $manager
    Invoke-ControlButton -Parent $manager -Id 1115
    Invoke-Picker -Path $populated
    $root = Get-AppRoot
    Invoke-Edit -Element (Wait-Control -Parent $root -Id 1005 -Class 'Edit') -Value 'First fictional entry'
    $tree = Wait-Control -Parent $root -Id 1006 -Class 'SysTreeView32'
    $handle = $tree.Current.NativeWindowHandle
    [void](Wait-Condition -Description 'first ordinary entry persisted' -Check {
        [OrdinaryNamesTest]::Query($handle,0x1105,0,0).ToInt32() -eq 2
    })
    $group = [OrdinaryNamesTest]::Query($handle,0x110A,0,0)
    $row = [OrdinaryNamesTest]::Query($handle,0x110A,4,$group)
    [void][OrdinaryNamesTest]::Query($handle,0x110B,9,$row)
    $user = Wait-Control -Parent $root -Id 1007 -Class 'Edit'
    if ([OrdinaryNamesTest]::Text($user.Current.NativeWindowHandle) -cne 'fictional-user') {
        throw 'First ordinary entry fields did not persist'
    }
    $extendedLabel = 'CS83-extended-' + [guid]::NewGuid().ToString('N').Substring(0,8)
    $extended = Join-Path $creationDirectory ($extendedLabel + '.kdbx')
    Invoke-AddDraft -Title 'Second fictional entry' -Name $extendedLabel -Folder $creationDirectory `
        -FixtureKey $publicCorpusKey -Username 'second-fictional-user'
    Invoke-ControlButton -Parent (Get-AppRoot) -Id 1132
    Wait-Status -Text 'Encrypted copy saved. Reopen its name to verify.'
    $manager = Open-Manager
    Invoke-ControlButton -Parent $manager -Id 1
    Invoke-Picker -Path $extended
    $root = Get-AppRoot
    foreach ($title in 'First fictional entry','Second fictional entry') {
        Invoke-Edit -Element (Wait-Control -Parent $root -Id 1005 -Class 'Edit') -Value $title
        $tree = Wait-Control -Parent $root -Id 1006 -Class 'SysTreeView32'
        $handle = $tree.Current.NativeWindowHandle
        [void](Wait-Condition -Description 'both entries survive extending populated source' -Check {
            [OrdinaryNamesTest]::Query($handle,0x1105,0,0).ToInt32() -eq 2
        })
        $group = [OrdinaryNamesTest]::Query($handle,0x110A,0,0)
        $row = [OrdinaryNamesTest]::Query($handle,0x110A,4,$group)
        [void][OrdinaryNamesTest]::Query($handle,0x110B,9,$row)
        $user = Wait-Control -Parent $root -Id 1007 -Class 'Edit'
        $expectedUser = if ($title -ceq 'First fictional entry') { 'fictional-user' } else { 'second-fictional-user' }
        if ([OrdinaryNamesTest]::Text($user.Current.NativeWindowHandle) -cne $expectedUser) {
            throw 'Existing or newly added entry fields were lost'
        }
    }
    Invoke-Lock
    if ((Get-FileHash -LiteralPath $createdFile -Algorithm SHA256).Hash -ne $createdHash -or
        (Get-FileHash -LiteralPath $populated -Algorithm SHA256).Hash -ne $populatedHash -or
        (Get-ChildItem -LiteralPath $creationDirectory -Force).Count -ne 3) {
        throw 'Add changed original or replaced copy or left staging'
    }
    Write-Output 'PASS actual ordinary populated copy accepts a second entry while preserving first entry and original'
    Invoke-Close
    Write-Output 'PASS actual ordinary first entry add, cancel, lock, wrong key, collision, separate-copy reopen and original unchanged'
} finally {
    if (-not $app.HasExited) { $app.Kill(); [void]$app.WaitForExit(5000) }
    $app.Dispose()
}
Assert-Unchanged

# Real narrow workspace navigation; only the test-owned native ordinary window is resized.
function Test-PaneControlVisibility($Root,$Visible,$Hidden) {
    foreach ($id in $Visible) {
        $control = [OrdinaryNamesTest]::GetDlgItem($Root.Current.NativeWindowHandle,$id)
        if (-not $control -or -not [OrdinaryNamesTest]::IsWindowVisible($control)) {
            return $false
        }
    }
    foreach ($id in $Hidden) {
        $control = [OrdinaryNamesTest]::GetDlgItem($Root.Current.NativeWindowHandle,$id)
        if (-not $control -or [OrdinaryNamesTest]::IsWindowVisible($control)) {
            return $false
        }
    }
    return $true
}
function Invoke-OwnedResize($Root,$Width,$Height) {
    if ($Root.Current.ProcessId -ne $app.Id -or
        -not [OrdinaryNamesTest]::ResizeClient($Root.Current.NativeWindowHandle,$Width,$Height)) {
        throw 'Could not resize the test-owned native window'
    }
}
$app = Start-Process -FilePath $executable -WindowStyle Normal -PassThru
try {
    $manager = Open-Manager
    Invoke-ControlButton -Parent $manager -Id 1
    Invoke-Picker
    $root = Get-AppRoot
    Invoke-OwnedResize -Root $root -Width 340 -Height 340
    [void](Wait-Condition -Description 'narrow entries pane, lock and close visible' -Check {
        Test-PaneControlVisibility -Root $root -Visible @(1002,2,1005,1006,1135,1142) -Hidden @(1102,1007,1010,1121)
    })
    Select-OrdinaryEntry -Title $originalCorpusTitle -SkipEditTabContract $true
    [void](Wait-Condition -Description 'actual narrow read-first detail' -Check {
        Test-PaneControlVisibility -Root $root -Visible @(1002,2,1007,1008,1009,1010,1011,1121,1142) -Hidden @(1006,1135,1102)
    })
    $tree = [OrdinaryNamesTest]::GetDlgItem($root.Current.NativeWindowHandle,1006)
    $selected = [OrdinaryNamesTest]::Query($tree,0x110A,9,0)
    if (-not $selected.ToInt64()) { throw 'Selected entry identity unavailable' }
    Invoke-ControlButton -Parent $root -Id 1010
    $concealed = [OrdinaryNamesTest]::GetDlgItem($root.Current.NativeWindowHandle,1009)
    [void](Wait-Condition -Description 'explicit fictional password reveal' -Check {
        [OrdinaryNamesTest]::Query($concealed,0x000E,0,0).ToInt32() -gt 0
    })
    Invoke-ControlButton -Parent $root -Id 1142
    [void](Wait-Condition -Description 'back to entries concealed details' -Check {
        Test-PaneControlVisibility -Root $root -Visible @(1002,2,1006,1135,1142) -Hidden @(1009,1010,1121)
    })
    if ([OrdinaryNamesTest]::Query($concealed,0x000E,0,0).ToInt32() -ne 0) { throw 'Hidden password not concealed' }
    if ([OrdinaryNamesTest]::Query($tree,0x110A,9,0) -ne $selected) { throw 'Back lost the selected row' }
    Invoke-ControlButton -Parent $root -Id 1142
    [void](Wait-Condition -Description 'groups pane with lock and close' -Check {
        Test-PaneControlVisibility -Root $root -Visible @(1002,2,1102,1142) -Hidden @(1006,1007,1010)
    })
    Invoke-ControlButton -Parent $root -Id 1142
    [void](Wait-Condition -Description 'entries restored' -Check {
        Test-PaneControlVisibility -Root $root -Visible @(1002,2,1006,1142) -Hidden @(1102,1007)
    })
    $search = [OrdinaryNamesTest]::GetDlgItem($root.Current.NativeWindowHandle,1005)
    if ([OrdinaryNamesTest]::Text($search) -cne $originalCorpusTitle -or
        [OrdinaryNamesTest]::Query($tree,0x110A,9,0) -ne $selected) { throw 'Group navigation lost search or selection' }
    if (-not [OrdinaryNamesTest]::PostMessage($tree,0x0100,0x0D,1) -or
        -not [OrdinaryNamesTest]::PostMessage($tree,0x0101,0x0D,0xC0000001)) { throw 'Native Enter failed' }
    [void](Wait-Condition -Description 'Enter reads selected entry' -Check {
        Test-PaneControlVisibility -Root $root -Visible @(1007,1121,1142) -Hidden @(1006,1102,1135)
    })
    Invoke-OwnedResize -Root $root -Width 600 -Height 340
    [void](Wait-Condition -Description 'wide native groups, list and detail' -Check {
        Test-PaneControlVisibility -Root $root -Visible @(1002,2,1102,1006,1007,1010,1121,1135) -Hidden @(1142)
    })
    Invoke-OwnedResize -Root $root -Width 340 -Height 340
    [void](Wait-Condition -Description 'detail survives a second collapse' -Check {
        Test-PaneControlVisibility -Root $root -Visible @(1002,2,1007,1010,1142) -Hidden @(1006,1102)
    })
    if ([OrdinaryNamesTest]::Text($search) -cne $originalCorpusTitle -or
        [OrdinaryNamesTest]::Query($tree,0x110A,9,0) -ne $selected) { throw 'Resize lost search or selection' }
    $resizeFolder = Join-Path $env:RUNNER_TEMP ('commonsafe-resize-' + [guid]::NewGuid().ToString('N'))
    [void](New-Item -ItemType Directory -Path $resizeFolder)
    Invoke-CopyDraft -Title 'Preserve fictional draft' -Name 'Resize-copy' -Folder $resizeFolder -FixtureKey $publicCorpusKey
    foreach ($width in 600,340) {
        Invoke-OwnedResize -Root $root -Width $width -Height 340
        [void](Wait-Condition -Description 'resized protected edit form and lock retained' -Check {
            Test-PaneControlVisibility -Root $root -Visible @(1002,2,1125,1132,1133) -Hidden @(1006,1102,1142)
        })
        $draft = [OrdinaryNamesTest]::GetDlgItem($root.Current.NativeWindowHandle,1125)
        $lock = [OrdinaryNamesTest]::GetDlgItem($root.Current.NativeWindowHandle,1002)
        if ([OrdinaryNamesTest]::Text($draft) -cne 'Preserve fictional draft' -or
            [OrdinaryNamesTest]::IsWindowEnabled($search) -or -not [OrdinaryNamesTest]::IsWindowEnabled($lock)) {
            throw 'Resize lost unsaved edit or exposed competing navigation'
        }
    }
    Invoke-ControlButton -Parent $root -Id 1133
    Wait-Status -Text 'Edit cancelled. Original unchanged.'
    [void](Wait-Condition -Description 'cancel restored narrow details' -Check {
        Test-PaneControlVisibility -Root $root -Visible @(1002,2,1007,1121,1142) -Hidden @(1006,1102,1125,1132,1133)
    })
    if ((Get-ChildItem -LiteralPath $resizeFolder -Force).Count -ne 0 -or
        [OrdinaryNamesTest]::Query($tree,0x110A,9,0) -ne $selected) { throw 'Draft cancel changed selection or published a file' }
    Write-Output 'PASS actual native draft survives two resizes; explicit cancel returns to original details'
    Invoke-Lock
    $lockedHeading = [OrdinaryNamesTest]::GetDlgItem($root.Current.NativeWindowHandle,1100)
    if ([OrdinaryNamesTest]::Text($lockedHeading) -cne 'Entry details') {
        throw 'Locked workspace retained selected title'
    }
    Invoke-Close
    Write-Output 'PASS actual ordinary narrow pane navigation, selection, search, concealment, Enter reads, resize and lock'
} finally {
    if (-not $app.HasExited) { $app.Kill(); [void]$app.WaitForExit(5000) }
    $app.Dispose()
    Assert-Unchanged
}
