#Requires -Version 7
# Keeps the disk space this project's development takes in bounds
# (docs/development.md, "Disk space").
#
#   ./scripts/clean-workspace.ps1                  report only, changes nothing
#   ./scripts/clean-workspace.ps1 -Apply           clean
#   ./scripts/clean-workspace.ps1 -InstallSchedule clean every day at 04:30 (Windows Task Scheduler)
#   ./scripts/clean-workspace.ps1 -RemoveSchedule
#   ./scripts/clean-workspace.ps1 -CompactWsl      give the space freed inside WSL back to Windows:
#                                                  shuts WSL down; needs an administrator terminal
#
# It only removes things that can be made again:
#   1. Worktrees whose pull request is merged: nothing uncommitted, HEAD is
#      exactly the commit that was merged, not used for -IdleHours, and no
#      ignored files other than build output. The branch stays.
#   2. Cargo's build folders (target/debug, target/release, ...) over -MaxTargetGB
#      and not used for 2 hours, or not used for -IdleDays. Anything else in
#      target/ (packages put there for a test) stays.
#   3. WSL's crash dumps (%TEMP%\wsl-crashes) older than a day.
#   4. Inside WSL: clean-workspace.sh.
#
# Everything else that is large is only reported.
param(
    [switch]$Apply,
    [int]$MaxTargetGB = 10,
    [int]$IdleHours = 12,
    [int]$IdleDays = 3,
    [switch]$NoWsl,
    [switch]$CompactWsl,
    [switch]$InstallSchedule,
    [switch]$RemoveSchedule
)
$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
# Reading the state of another worktree must not touch its index.
$env:GIT_OPTIONAL_LOCKS = "0"

$TaskName = "Ludonimbus workspace cleanup"
$BusyHours = 2
$root = Split-Path -Parent $PSScriptRoot
$now = Get-Date
$script:freed = 0L

# ---------------------------------------------------------------- helpers

function Say($what, $bytes, $text, $why) {
    $size = if ($null -eq $bytes) { "" } else { "{0:n1}G" -f ($bytes / 1GB) }
    $tail = if ($why) { "  ($why)" } else { "" }
    Write-Host ("{0,-7} {1,7}  {2}{3}" -f $what, $size, $text, $tail)
}

# Never goes into junctions: a worktree's node_modules can be one that points
# to the main checkout's.
function Get-Tree($path, [switch]$Dirs) {
    $options = [IO.EnumerationOptions]@{ RecurseSubdirectories = $true; IgnoreInaccessible = $true; AttributesToSkip = [IO.FileAttributes]::ReparsePoint }
    if ($Dirs) { [IO.DirectoryInfo]::new($path).EnumerateDirectories("*", $options) }
    else { [IO.DirectoryInfo]::new($path).EnumerateFiles("*", $options) }
}

function Get-Size($path) {
    $sum = 0L
    if (Test-Path -LiteralPath $path) { foreach ($file in Get-Tree $path) { $sum += $file.Length } }
    $sum
}

# Takes the links out of a folder first (the link, not what it points to), so
# nothing that deletes the folder afterwards can follow one out of it.
function Remove-Links($path) {
    $options = [IO.EnumerationOptions]@{ AttributesToSkip = 0; IgnoreInaccessible = $true }
    $stack = [Collections.Generic.Stack[string]]::new()
    $stack.Push($path)
    while ($stack.Count) {
        foreach ($entry in [IO.DirectoryInfo]::new($stack.Pop()).EnumerateFileSystemInfos("*", $options)) {
            if ($entry.Attributes -band [IO.FileAttributes]::ReparsePoint) {
                if ($entry.Attributes -band [IO.FileAttributes]::Directory) { [IO.Directory]::Delete($entry.FullName, $false) }
                else { [IO.File]::Delete($entry.FullName) }
            } elseif ($entry.Attributes -band [IO.FileAttributes]::Directory) { $stack.Push($entry.FullName) }
        }
    }
}

# Renames before deleting: the rename fails as long as any program has a file
# in the folder open, so a folder in use is never half deleted.
function Remove-Folder($path, $bytes, $why) {
    if (-not $Apply) { Say "would" $bytes $path $why; $script:freed += $bytes; return }
    $doomed = "$path.cleaning-$PID"
    try { [IO.Directory]::Move($path, $doomed) }
    catch { Say "keep" $bytes $path "in use"; return }
    try {
        Remove-Links $doomed
        Remove-Item -LiteralPath $doomed -Recurse -Force
        Say "removed" $bytes $path $why
        $script:freed += $bytes
    } catch { Say "FAILED" $bytes $doomed $_.Exception.Message }
}

function Test-CargoTarget($target) {
    $tag = Join-Path $target "CACHEDIR.TAG"
    (Test-Path -LiteralPath $tag) -and ((Get-Content -LiteralPath $tag -Raw) -match "created by cargo")
}

# target/<profile> and target/<triple>/<profile>.
function Get-CargoProfiles($target) {
    $level1 = @(Get-ChildItem -LiteralPath $target -Directory -Force -Attributes !ReparsePoint)
    $level2 = @($level1 | ForEach-Object { Get-ChildItem -LiteralPath $_.FullName -Directory -Force -Attributes !ReparsePoint })
    $level1 + $level2 | Where-Object {
        (Test-Path -LiteralPath (Join-Path $_.FullName ".cargo-lock")) -or (Test-Path -LiteralPath (Join-Path $_.FullName ".cargo-build-lock"))
    }
}

function Test-Building($profileDir) {
    foreach ($name in ".cargo-lock", ".cargo-build-lock", ".cargo-artifact-lock") {
        $path = Join-Path $profileDir $name
        if (-not (Test-Path -LiteralPath $path)) { continue }
        try {
            $file = [IO.File]::Open($path, "Open", "ReadWrite", "ReadWrite,Delete")
            try { $file.Lock(0, 1); $file.Unlock(0, 1) } finally { $file.Dispose() }
        } catch { return $true }
    }
    $false
}

# When cargo last built here: the newest of what it touches on every build.
# $null when there is nothing cargo built.
function Get-CargoLastUse($target) {
    $options = [IO.EnumerationOptions]@{ RecurseSubdirectories = $true; MaxRecursionDepth = 1; IgnoreInaccessible = $true; AttributesToSkip = [IO.FileAttributes]::ReparsePoint }
    $newest = $null
    foreach ($dir in @(Get-CargoProfiles $target)) {
        foreach ($entry in $dir.EnumerateFileSystemInfos("*", $options)) {
            if ($null -eq $newest -or $entry.LastWriteTime -gt $newest) { $newest = $entry.LastWriteTime }
        }
    }
    $newest
}

function Format-Ago([timespan]$span) {
    if ($span.TotalHours -ge 48) { "{0:n0} days ago" -f $span.TotalDays }
    elseif ($span.TotalMinutes -ge 120) { "{0:n0} h ago" -f $span.TotalHours }
    else { "{0:n0} min ago" -f $span.TotalMinutes }
}

function Clear-Target($target) {
    if (-not (Test-Path -LiteralPath $target) -or -not (Test-CargoTarget $target)) { return }
    $used = Get-CargoLastUse $target
    if (-not $used) { return }
    $bytes = Get-Size $target
    $idle = $now - $used
    if ($idle.TotalDays -ge $IdleDays) { $why = "not used for {0:n0} days" -f $idle.TotalDays }
    elseif ($bytes -ge $MaxTargetGB * 1GB -and $idle.TotalHours -ge $BusyHours) { $why = "over $MaxTargetGB GB" }
    else { Say "keep" $bytes $target "used $(Format-Ago $idle), limit $MaxTargetGB GB"; return }
    foreach ($dir in @(Get-CargoProfiles $target)) {
        if (-not (Test-Path -LiteralPath $dir.FullName)) { continue }
        $size = Get-Size $dir.FullName
        if (Test-Building $dir.FullName) { Say "keep" $size $dir.FullName "a build is running" }
        else { Remove-Folder $dir.FullName $size $why }
    }
}

# ---------------------------------------------------------------- schedule

if ($RemoveSchedule) {
    Unregister-ScheduledTask -TaskName $TaskName -Confirm:$false
    Write-Host "Removed the scheduled task '$TaskName'."
    return
}
if ($InstallSchedule) {
    $log = Join-Path $env:LOCALAPPDATA "ludonimbus-dev\clean-workspace.log"
    New-Item -ItemType Directory -Force (Split-Path $log) | Out-Null
    $command = "& '$PSCommandPath' -Apply *> '$log'"
    # conhost --headless: no window flashes up.
    $pwsh = (Get-Command pwsh).Source
    $action = New-ScheduledTaskAction -Execute "conhost.exe" -Argument "--headless `"$pwsh`" -NoProfile -ExecutionPolicy Bypass -Command `"$command`""
    $trigger = New-ScheduledTaskTrigger -Daily -At "04:30"
    $settings = New-ScheduledTaskSettingsSet -StartWhenAvailable -ExecutionTimeLimit (New-TimeSpan -Hours 1) -AllowStartIfOnBatteries
    Register-ScheduledTask -TaskName $TaskName -Action $action -Trigger $trigger -Settings $settings -Force `
        -Description "Runs scripts/clean-workspace.ps1 -Apply of the Ludonimbus repository." | Out-Null
    Write-Host "Every day at 04:30 (or the next time the PC is on): $PSCommandPath -Apply"
    Write-Host "The last run's output: $log"
    return
}

# ---------------------------------------------------------------- WSL disk

function Get-WslDisk {
    Get-ChildItem HKCU:\Software\Microsoft\Windows\CurrentVersion\Lxss -ErrorAction Ignore | ForEach-Object {
        $props = Get-ItemProperty $_.PSPath
        $name = if ($props.PSObject.Properties["VhdFileName"]) { $props.VhdFileName } else { "ext4.vhdx" }
        $path = (Join-Path $props.BasePath $name) -replace '^\\\\\?\\', ''
        if (Test-Path -LiteralPath $path) { [pscustomobject]@{ Distro = $props.DistributionName; Path = $path; Bytes = (Get-Item -LiteralPath $path).Length } }
    }
}

if ($CompactWsl) {
    $admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole("Administrators")
    if (-not $admin) { throw "Run this in a terminal opened as administrator (diskpart needs it)." }
    $disks = @(Get-WslDisk)
    foreach ($disk in $disks) { wsl.exe -d $disk.Distro -u root -- fstrim / }
    wsl.exe --shutdown
    Start-Sleep -Seconds 8
    foreach ($disk in $disks) {
        $file = New-TemporaryFile
        # Attached read-only: compacting only drops blocks that are empty.
        "select vdisk file=`"$($disk.Path)`"", "attach vdisk readonly", "compact vdisk", "detach vdisk" | Set-Content $file
        diskpart /s $file.FullName
        $code = $LASTEXITCODE
        Remove-Item $file
        $after = (Get-Item -LiteralPath $disk.Path).Length
        if ($code) { throw "diskpart failed ($code) on $($disk.Path)" }
        Say "compact" $after $disk.Path ("{0:n1}G given back" -f (($disk.Bytes - $after) / 1GB))
    }
    return
}

# ---------------------------------------------------------------- 1. worktrees

# Ignored files a finished worktree may hold: build output that is made again.
# Any other ignored file (secrets.local.env, something put there by hand) keeps it.
$rebuildable = @(
    '(^|/)(target|node_modules|__pycache__)/$'
    '^app/(dist|src-tauri/gen|src-tauri/plugin)/$'
    '^app/src-tauri/binaries/'
    '\.tsbuildinfo$'
    '^plugin-(decky|millennium)/(dist|\.millennium)/$'
    '^website/\.vitepress/(dist|cache)/$'
    '^website/(en/)?reference/changelog\.md$'
)

$gitDir = (git -C $root rev-parse --path-format=absolute --git-common-dir).Trim()
$worktrees = @()
$current = $null
foreach ($line in git -C $root worktree list --porcelain) {
    if ($line -match '^worktree (.+)$') { $current = [pscustomobject]@{ Path = [IO.Path]::GetFullPath($Matches[1]); Head = ""; Branch = ""; Locked = $false }; $worktrees += $current }
    elseif ($line -match '^HEAD (.+)$') { $current.Head = $Matches[1] }
    elseif ($line -match '^branch refs/heads/(.+)$') { $current.Branch = $Matches[1] }
    elseif ($line -match '^locked') { $current.Locked = $true }
}
$main = $worktrees[0]

# The merged pull request whose last commit is exactly this one. A branch that
# only equals dev is a new one, not a finished one.
function Find-MergedPull($worktree) {
    if (-not $worktree.Branch -or -not (Get-Command gh -ErrorAction Ignore)) { return $null }
    Push-Location $main.Path
    try { $json = gh pr list --head $worktree.Branch --state merged --json number,headRefOid 2>$null } finally { Pop-Location }
    if ($LASTEXITCODE -or -not $json) { return $null }
    $json | ConvertFrom-Json | Where-Object headRefOid -eq $worktree.Head | Select-Object -First 1
}

function Get-WorktreeLastUse($worktree) {
    $meta = (git -C $worktree.Path rev-parse --path-format=absolute --git-dir).Trim()
    $times = @("$meta/index", "$meta/HEAD", "$meta/logs/HEAD") | Where-Object { Test-Path -LiteralPath $_ } | ForEach-Object { (Get-Item -LiteralPath $_ -Force).LastWriteTime }
    $target = Join-Path $worktree.Path "target"
    if (Test-Path -LiteralPath $target) { $times += @(Get-CargoLastUse $target) }
    ($times | Where-Object { $_ } | Measure-Object -Maximum).Maximum
}

# Why this worktree stays, or $null when it can go.
function Get-KeepReason($worktree, $pull) {
    if ($worktree.Path -eq [IO.Path]::GetFullPath($root)) { return "this script runs from it" }
    if ($worktree.Locked) { return "locked" }
    if (-not $pull) { return "no merged pull request for its commit" }
    $changes = @(git -C $worktree.Path status --porcelain --untracked-files=all)
    if ($LASTEXITCODE) { return "git status failed" }
    if ($changes) { return "$($changes.Count) uncommitted changes" }
    foreach ($line in git -C $worktree.Path -c core.quotePath=false status --porcelain --ignored) {
        if ($line -notmatch '^!! (.+)$') { continue }
        $path = $Matches[1].Trim('"')
        if (-not ($rebuildable | Where-Object { $path -match $_ })) { return "keeps $path" }
    }
    $target = Join-Path $worktree.Path "target"
    if (Test-Path -LiteralPath $target) {
        $known = @(Get-CargoProfiles $target | ForEach-Object { $_.FullName.Substring($target.Length + 1).Split('\')[0] }) + "tmp", "doc", "CACHEDIR.TAG", ".rustc_info.json", ".rustdoc_fingerprint.json"
        $other = Get-ChildItem -LiteralPath $target -Force | Where-Object Name -notin $known | Select-Object -First 1
        if ($other) { return "keeps target/$($other.Name)" }
        foreach ($dir in @(Get-CargoProfiles $target)) { if (Test-Building $dir.FullName) { return "a build is running" } }
    }
    $idle = $now - (Get-WorktreeLastUse $worktree)
    if ($idle.TotalHours -lt $IdleHours) { return "used $(Format-Ago $idle)" }
    $null
}

Write-Host "Worktrees"
$gone = @()
foreach ($worktree in $worktrees | Select-Object -Skip 1) {
    if (-not (Test-Path -LiteralPath $worktree.Path)) { continue }
    $bytes = Get-Size $worktree.Path
    $pull = Find-MergedPull $worktree
    $name = "$($worktree.Path) [$($worktree.Branch)]"
    $keep = Get-KeepReason $worktree $pull
    if ($keep) { Say "keep" $bytes $name $keep; continue }
    $gone += $worktree.Path
    if (-not $Apply) { Say "would" $bytes $name "#$($pull.number) merged"; $script:freed += $bytes; continue }
    # The rename is the last check that nothing in it is open. git then only
    # drops its record of the folder; the branch stays.
    $doomed = "$($worktree.Path).cleaning-$PID"
    try { [IO.Directory]::Move($worktree.Path, $doomed) }
    catch { Say "keep" $bytes $name "in use"; $gone = @($gone | Where-Object { $_ -ne $worktree.Path }); continue }
    try {
        Remove-Links $doomed
        Remove-Item -LiteralPath $doomed -Recurse -Force
        git -C $main.Path worktree remove $worktree.Path
        Say "removed" $bytes $name "#$($pull.number) merged"
        $script:freed += $bytes
    } catch { Say "FAILED" $bytes $doomed $_.Exception.Message }
}

# ---------------------------------------------------------------- 2. build folders

Write-Host "`nBuild folders"
foreach ($worktree in $worktrees) {
    if ($worktree.Path -in $gone) { continue }
    Clear-Target (Join-Path $worktree.Path "target")
    Clear-Target (Join-Path $worktree.Path "services\report-relay\target")
}
# Copies of the repository in agents' scratch folders are never registered as
# worktrees and nobody goes back to them.
$scratch = Join-Path $env:TEMP "claude"
if (Test-Path -LiteralPath $scratch) {
    $options = [IO.EnumerationOptions]@{ RecurseSubdirectories = $true; MaxRecursionDepth = 5; IgnoreInaccessible = $true; AttributesToSkip = [IO.FileAttributes]::ReparsePoint }
    foreach ($tag in @([IO.DirectoryInfo]::new($scratch).EnumerateFiles("CACHEDIR.TAG", $options))) {
        $target = $tag.DirectoryName
        $manifest = Join-Path (Split-Path $target) "Cargo.toml"
        if ((Test-Path -LiteralPath $manifest) -and (Select-String -LiteralPath $manifest -Pattern "ludonimbus" -Quiet)) { Clear-Target $target }
    }
}

# ---------------------------------------------------------------- 3. crash dumps

$dumps = @(Get-ChildItem -Path (Join-Path $env:TEMP "wsl-crashes") -Filter *.dmp -File -ErrorAction Ignore)
if ($dumps) {
    Write-Host "`nWSL crash dumps"
    foreach ($dump in $dumps) {
        $age = $now - $dump.LastWriteTime
        if ($age.TotalDays -lt 1) { Say "keep" $dump.Length $dump.Name (Format-Ago $age); continue }
        if ($Apply) { Remove-Item -LiteralPath $dump.FullName -Force; Say "removed" $dump.Length $dump.Name }
        else { Say "would" $dump.Length $dump.Name (Format-Ago $age) }
        $script:freed += $dump.Length
    }
}

# ---------------------------------------------------------------- 4. inside WSL

if (-not $NoWsl -and (Get-WslDisk)) {
    Write-Host "`nInside WSL"
    $sh = wsl.exe wslpath -a ($PSScriptRoot -replace '\\', '/')
    $options = @("--max-gb", $MaxTargetGB, "--idle-days", $IdleDays, "--busy-hours", $BusyHours)
    if ($Apply) { $options += "--apply" }
    wsl.exe -- bash "$sh/clean-workspace.sh" @options
    if ($LASTEXITCODE) { Say "FAILED" $null "clean-workspace.sh" "exit $LASTEXITCODE" }
    foreach ($disk in @(Get-WslDisk)) {
        $used = [long](wsl.exe -d $disk.Distro -- df -B1 --output=used / | Select-Object -Last 1).Trim()
        $slack = $disk.Bytes - $used
        $hint = if ($slack -gt 20GB) { "{0:n0}G of it empty: run -CompactWsl as administrator" -f ($slack / 1GB) } else { "{0:n0}G in use inside" -f ($used / 1GB) }
        Say "disk" $disk.Bytes $disk.Path $hint
    }
}

# ---------------------------------------------------------------- report

$free = (Get-PSDrive ([IO.Path]::GetPathRoot($root)[0])).Free
$verb = if ($Apply) { "freed" } else { "to free (nothing changed; -Apply cleans)" }
Write-Host ("`nWindows: {0:n1}G {1}. Free on the disk: {2:n1}G." -f ($script:freed / 1GB), $verb, ($free / 1GB))
if (-not (Get-Command gh -ErrorAction Ignore)) { Write-Host "gh is not installed: worktrees were not checked against their pull requests." }
