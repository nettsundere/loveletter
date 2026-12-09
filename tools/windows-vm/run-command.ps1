# Runs in the Windows VM over SSH, from `cargo xtask ui-windows --run`: one
# PowerShell command in the VM's copy of the tree, with the build folder on
# the VM's own disk. With -Desktop, the command runs in the desktop session
# that is logged on, where UI Automation sees the windows (see
# run-on-desktop.ps1); otherwise in the SSH session, which has no desktop.
# The command comes in base64, so no shell between the Mac and here can
# change its quotes.
param(
  [Parameter(Mandatory)][string]$Base64,
  [int]$FloorGb = 10,
  [switch]$Desktop
)
$ErrorActionPreference = 'Continue'
# Without a console, PowerShell prints progress as CLIXML on the error output.
$ProgressPreference = 'SilentlyContinue'
$vm = 'C:\loveletter-vm'
$tree = "$vm\tree"
$command = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($Base64))

# The VM's disk is 80 GB and grows on the Mac as it fills. A build that
# fills it fails halfway, and its failures look like test failures.
# A measured run builds the instrumented folder, which grows to about 30
# GB, so it needs the room that the folder does not hold yet. With 14 GB
# free, above the floor of 10, the measured build filled the disk; with
# the folder already built, 21 GB free is plenty (2026-11-17).
$plain = $command -match '-Plain\b'
$measured = ($command -match 'run-ui\.ps1') -and -not $plain
if ($measured) {
  $built = 0
  if (Test-Path "$vm\target\instrumented") {
    $built = (Get-ChildItem "$vm\target\instrumented" -Recurse -File -Force -ErrorAction SilentlyContinue | Measure-Object Length -Sum).Sum / 1GB
  }
  $FloorGb = [math]::Max($FloorGb, [math]::Ceiling(30 - $built))
}
$free = [math]::Floor((Get-PSDrive C).Free / 1GB)
if ($free -lt $FloorGb -and (Test-Path "$vm\target")) {
  # Short of room: first delete the build outputs that no build will use
  # again, as the gate does on the Mac, in the container and in the macOS
  # VM. Deleting the whole folder for room cost a build of 35 minutes.
  Write-Output "The VM's disk has $free GB free, under the floor of $FloorGb GB; pruning the build folder first."
  . "$tree\tools\windows-vm\build-env.ps1"
  Push-Location $tree
  cargo xtask prune --target-dir "$vm\target"
  Pop-Location
  $free = [math]::Floor((Get-PSDrive C).Free / 1GB)
}
# Still short: drop the build that this run does not use. A plain run (a
# change in a worktree) never reads the instrumented build of `main`, and a
# measured run never reads the plain one. The next run of the other kind
# builds its folder again; a run that does not start at all costs more.
if ($free -lt $FloorGb) {
  $unused = if ($plain) { "$vm\target\instrumented" } elseif ($command -match 'run-ui\.ps1') { "$vm\target\debug" } else { $null }
  if ($unused -and (Test-Path $unused)) {
    # `rd` deletes the folder as it walks it. PowerShell's sizing walk and
    # its Remove-Item over a build of 28 GB froze the guest (2026-11-22, the
    # coverage run's Windows stage), where `rd` alone took the same folder
    # at once. The room that came back is the size that the line gives.
    Write-Output "Still under the floor: deleting $unused, the build that this run does not use."
    $before = (Get-PSDrive C).Free
    cmd /c "rd /s /q `"$unused`""
    $free = [math]::Floor((Get-PSDrive C).Free / 1GB)
    $freed = [math]::Round(((Get-PSDrive C).Free - $before) / 1GB, 1)
    Write-Output "Deleted $unused`: $freed GB came back."
  }
}
if ($free -lt $FloorGb) {
  Write-Output "The VM's disk has $free GB free, under the floor of $FloorGb GB, so the command did not run."
  # The command that makes room is checked against the floor as well, so
  # the advice lowers the floor for that one command. Without it, the
  # advice was refused for the lack of room that it was to mend.
  Write-Output "Delete the VM's build folder to make room: LOVELETTER_DISK_FLOOR_GB=0 cargo xtask ui-windows --run 'Remove-Item -Recurse -Force C:\loveletter-vm\target'"
  exit 75
}

. "$tree\tools\windows-vm\build-env.ps1"
# The xtask inside checks the disk again before a gate, against its own
# floor of 15 GB; the floor checked above is the one that fits this run.
# A measured run with its build in place has room with 12 GB, and the
# inner check refused it (2026-11-17).
$env:LOVELETTER_DISK_FLOOR_GB = "$FloorGb"
$env:CARGO_TARGET_DIR = "$vm\target"
$env:CARGO_INCREMENTAL = '0'
$env:CARGO_TERM_COLOR = 'never'
$env:RUST_BACKTRACE = '1'
Set-Location $tree

if ($Desktop) {
  & "$tree\tools\windows-vm\run-on-desktop.ps1" -Command $command
  exit $LASTEXITCODE
}
# The command fails when its program ends with an error code, or when
# PowerShell itself fails it (a program that is not found sets no code).
$script = "$vm\command.ps1"
Set-Content -Path $script -Encoding UTF8 -Value @"
`$ErrorActionPreference = 'Continue'
`$global:LASTEXITCODE = 0
$command
`$ok = `$?
if (`$LASTEXITCODE) { exit `$LASTEXITCODE }
if (-not `$ok) { exit 1 }
exit 0
"@
powershell.exe -NoProfile -ExecutionPolicy Bypass -File $script
$code = $LASTEXITCODE
# Prune at the end of every run, not only when the next one finds the disk
# short: the plain build had grown to 36 GB of copies that no build reads
# (2026-11-17), and a run that starts by pruning starts late.
if (Test-Path "$vm\target") {
  cargo xtask prune --target-dir "$vm\target" | Select-Object -Last 1
}
exit $code
