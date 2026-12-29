param([Parameter(Mandatory)][string]$Executable)

$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path -LiteralPath $Executable).Path
if ((Split-Path -Leaf $exe) -ne 'check-ntfs-fixture.exe') { throw 'Expected the isolated NTFS fixture executable' }
$run = Join-Path (Split-Path -Parent $exe) ("ntfs-evidence-" + [Guid]::NewGuid().ToString('N'))
New-Item -Path $run -ItemType Directory | Out-Null
$base = [Environment]::GetFolderPath('LocalApplicationData')
if ([string]::IsNullOrEmpty($base)) { throw 'LocalApplicationData is unavailable' }
$script:sequence = 0

function Start-Fixture([string]$Action, [string]$Token, [switch]$ReadLine) {
    $script:sequence++
    $stem = Join-Path $run ('{0}-{1}' -f $script:sequence, $Action)
    if ($Action -notmatch '^[a-z-]+$' -or $Token -match '["\s]') {
        throw 'Unexpected fixture process arguments'
    }
    $info = New-Object System.Diagnostics.ProcessStartInfo
    $info.FileName = $exe
    $info.Arguments = '"{0}" "{1}"' -f $Action, $Token
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $proc = [Diagnostics.Process]::Start($info)
    if ($ReadLine) { $stdout = $proc.StandardOutput.ReadLineAsync() }
    else { $stdout = $proc.StandardOutput.ReadToEndAsync() }
    [pscustomobject]@{
        Process = $proc
        Stdout = $stdout
        Stderr = $proc.StandardError.ReadToEndAsync()
        Out = "$stem.out"
        Err = "$stem.err"
    }
}

function Finish-Fixture($Job, [int]$Milliseconds) {
    try {
        if (!$Job.Process.WaitForExit($Milliseconds)) {
            $Job.Process.Kill()
            throw 'Fixture process timed out'
        }
        $stdout = $Job.Stdout.GetAwaiter().GetResult()
        $stderr = $Job.Stderr.GetAwaiter().GetResult()
        Set-Content -LiteralPath $Job.Out -Value $stdout -NoNewline
        Set-Content -LiteralPath $Job.Err -Value $stderr -NoNewline
        [pscustomobject]@{ Code = $Job.Process.ExitCode; Stdout = $stdout; Stderr = $stderr }
    } finally {
        $Job.Process.Dispose()
    }
}

function Invoke-Fixture([string]$Action, [string]$Token, [int]$Expected = 0, [string]$Message = '') {
    $result = Finish-Fixture (Start-Fixture $Action $Token) 30000
    if ($result.Code -ne $Expected -or ($Message -and $result.Stderr -notlike "*$Message*")) {
        throw "$Action exited $($result.Code), expected $Expected. $($result.Stderr)"
    }
    $result.Stdout
}

function New-Workspace {
    $token = [Guid]::NewGuid().ToString('N')
    $path = Join-Path $base "CommonSafe-NTFS-Fixture-$token"
    if ((Invoke-Fixture init $token).Trim() -ne $path) { throw 'Unexpected isolated fixture path' }
    Invoke-Fixture first $token | Out-Null
    [pscustomobject]@{ Token = $token; Path = $path; First = (Join-Path $path 'commit-1.record') }
}

function First-Hash($Workspace) {
    (Get-FileHash -LiteralPath $Workspace.First -Algorithm SHA256).Hash
}

$main = New-Workspace
$original = First-Hash $main
Invoke-Fixture verify-first $main.Token | Out-Null
Invoke-Fixture stale $main.Token 1 'Stale fixture generation' | Out-Null
Invoke-Fixture cancel $main.Token 1 'Test save cancelled before publication' | Out-Null
Invoke-Fixture interrupt-before $main.Token 71 | Out-Null
Invoke-Fixture verify-first $main.Token | Out-Null
if ((First-Hash $main) -ne $original) { throw 'Original changed before publication' }
Invoke-Fixture interrupt-after $main.Token 72 | Out-Null
Invoke-Fixture verify-second $main.Token | Out-Null
if ((First-Hash $main) -ne $original) { throw 'Original changed after publication' }
'PASS restart, cancellation, stale generation and interrupted publication preserve the previous snapshot'

$normal = New-Workspace
Invoke-Fixture second $normal.Token | Out-Null
Invoke-Fixture verify-second $normal.Token | Out-Null
$lease = Start-Fixture hold-lease $normal.Token -ReadLine
try {
    if (!$lease.Stdout.Wait(3000) -or $lease.Stdout.GetAwaiter().GetResult() -ne 'READY' -or $lease.Process.HasExited) {
        throw 'Fixture child did not acquire the private file lease'
    }
    Invoke-Fixture verify-second $normal.Token 1 'Open fixture handle' | Out-Null
} finally {
    $finished = Finish-Fixture $lease 8000
    if ($finished.Code -ne 0) { throw "Fixture lease holder failed. $($finished.Stderr)" }
}
Invoke-Fixture verify-second $normal.Token | Out-Null
'PASS an active child lease excludes another process; acknowledged save reopens after restart'

$collision = New-Workspace
$original = First-Hash $collision
Invoke-Fixture collision $collision.Token 1 'Publish fixture without replacement' | Out-Null
$marker = Get-Content -LiteralPath (Join-Path $collision.Path 'commit-2.record') -Raw
if ($marker -ne 'synthetic collision marker' -or (First-Hash $collision) -ne $original) {
    throw 'Existing generation or collision marker was replaced'
}
'PASS no-overwrite publication leaves both the prior commit and the existing destination intact'

$extra = New-Workspace
$linked = New-Workspace
New-Item -ItemType HardLink -Path (Join-Path $extra.Path 'synthetic-hardlink') -Target $linked.First | Out-Null
Invoke-Fixture verify-first $linked.Token 1 'Fixture refuses hard-linked files' | Out-Null
'PASS multi-link files are rejected'

$changed = New-Workspace
$acl = Get-Acl -LiteralPath $changed.First
$held = Join-Path $extra.Path 'synthetic-prior-identity'
[IO.File]::Move($changed.First, $held)
[IO.File]::Copy($held, $changed.First, $false)
Set-Acl -LiteralPath $changed.First -AclObject $acl
if ((First-Hash $changed) -ne (Get-FileHash -LiteralPath $held -Algorithm SHA256).Hash) {
    throw 'Identity test did not preserve file bytes'
}
Invoke-Fixture verify-first $changed.Token 1 'Fixture commit integrity or identity differs' | Out-Null
'PASS an identical-byte replacement with a different NTFS file identity is rejected'

$damaged = New-Workspace
$stream = [IO.File]::Open($damaged.First, [IO.FileMode]::Open, [IO.FileAccess]::ReadWrite)
try {
    [void]$stream.Seek(-1, [IO.SeekOrigin]::End)
    $old = $stream.ReadByte()
    [void]$stream.Seek(-1, [IO.SeekOrigin]::End)
    $stream.WriteByte([byte]($old -bxor 1))
    $stream.Flush()
} finally {
    $stream.Dispose()
}
Invoke-Fixture verify-first $damaged.Token 1 'Fixture commit integrity or identity differs' | Out-Null

$gap = New-Workspace
Invoke-Fixture second $gap.Token | Out-Null
[IO.File]::Move($gap.First, (Join-Path $extra.Path 'synthetic-missing-generation'))
Invoke-Fixture verify-second $gap.Token 1 'Fixture history has a missing generation' | Out-Null
'PASS a corrupted record and a missing older generation are rejected'

$broadened = New-Workspace
$acl = Get-Acl -LiteralPath $broadened.First
$everyone = [Security.Principal.SecurityIdentifier]::new('S-1-1-0')
$readRule = [Security.AccessControl.FileSystemAccessRule]::new(
    $everyone, [Security.AccessControl.FileSystemRights]::Read, [Security.AccessControl.AccessControlType]::Allow)
$acl.AddAccessRule($readRule)
Set-Acl -LiteralPath $broadened.First -AclObject $acl
Invoke-Fixture verify-first $broadened.Token 1 'Fixture DACL is not owner-only' | Out-Null
'PASS a broadened DACL on a generated snapshot is rejected'

$junction = [Guid]::NewGuid().ToString('N')
$link = Join-Path $base "CommonSafe-NTFS-Fixture-$junction"
New-Item -ItemType Junction -Path $link -Target $main.Path | Out-Null
Invoke-Fixture verify-second $junction 1 'Fixture refuses reparse points' | Out-Null
Invoke-Fixture verify-first '\\example.invalid\not-accessed' 1 'Fixture requires a 32-character lowercase hex token' | Out-Null
'PASS a synthetic junction and an external path token are rejected'
