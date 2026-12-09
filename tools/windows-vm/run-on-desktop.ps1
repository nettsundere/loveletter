# Runs PowerShell code in the desktop session that is logged on in the
# Windows VM, and prints what it printed. A program started over SSH runs
# in the SSH session, which has no desktop, so UI Automation cannot see its
# windows. A scheduled task that may run only while the user is logged on
# runs in that user's desktop session instead. The task runs desktop-job.ps1,
# which writes the output and the exit code to files that this script reads.
# Usage: run-on-desktop.ps1 -Command '<PowerShell code>' [-SilenceSeconds N]
# The limit is a backstop against a command that hangs, so it counts
# silence, not the whole run: a command that keeps printing is at work. A
# limit of four hours on the whole run stopped the CLI tests 40 short of
# their end (2026-11-15: 835 tests take more than four hours in the VM),
# and their coverage was lost with them. The longest silence of that run
# was one test of 47 minutes, so the limit is two hours.
param(
  [Parameter(Mandatory)][string]$Command,
  [int]$SilenceSeconds = 7200
)
# The scenarios print text in every language the app speaks. The console
# would turn what it cannot show into "?" (Chinese and Russian read as "????"
# in a run's log, 2026-11-16), so this script reads and writes UTF-8.
try { [Console]::OutputEncoding = [Text.Encoding]::UTF8 } catch {}
$OutputEncoding = [Text.Encoding]::UTF8
$ErrorActionPreference = 'Stop'
# Without a console, PowerShell prints progress as CLIXML on the error output.
$ProgressPreference = 'SilentlyContinue'
$user = $env:USERNAME

# The task waits for a logon that never comes when nobody is logged on.
$console = (Get-CimInstance Win32_ComputerSystem).UserName
if ($console -notlike "*\$user") {
  Write-Output "Nobody is logged on to the VM's desktop as $user, so the command did not run. The VM logs $user on when it starts; restart it, and if that does not help, run cargo xtask ui-windows --setup again."
  exit 2
}

$id = [guid]::NewGuid().ToString('N').Substring(0, 12)
$job = "C:\loveletter-vm\desktop\$id"
New-Item -ItemType Directory -Force -Path $job | Out-Null
# The task starts in System32 with the user's own environment, so the job
# takes this script's folder and its build settings (the build folder, the
# test switches) along. A value is quoted for PowerShell: ' becomes ''.
$quoted = { param($text) "'" + ($text -replace "'", "''") + "'" }
$carried = @(Get-ChildItem env: | Where-Object { $_.Name -match '^(CARGO_|RUST|LOVELETTER_)' } |
  ForEach-Object { "`$env:$($_.Name) = $(& $quoted $_.Value)" }) -join "`r`n"
$here = & $quoted (Get-Location).Path
# The command fails when its program ends with an error code, or when
# PowerShell itself fails it (a program that is not found sets no code).
Set-Content -Path "$job\command.ps1" -Encoding UTF8 -Value @"
`$ErrorActionPreference = 'Continue'
$carried
Set-Location $here
`$global:LASTEXITCODE = 0
$Command
`$ok = `$?
if (`$LASTEXITCODE) { exit `$LASTEXITCODE }
if (-not `$ok) { exit 1 }
exit 0
"@
$runner = Join-Path $PSScriptRoot 'desktop-job.ps1'
$task = "loveletter-desktop-$id"
$action = New-ScheduledTaskAction -Execute 'powershell.exe' `
  -Argument "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File `"$runner`" -Job `"$job`""
$principal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Highest
$settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries `
  -ExecutionTimeLimit (New-TimeSpan -Days 3)
Register-ScheduledTask -TaskName $task -Action $action -Principal $principal -Settings $settings -Force | Out-Null

$code = 1
try {
  Start-ScheduledTask -TaskName $task
  $deadline = (Get-Date).AddSeconds($SilenceSeconds)
  $read = 0
  $output = "$job\output.txt"
  while ($true) {
    $done = Test-Path "$job\exit.txt"
    # Print the lines written since the last look. The job adds to the file
    # while this reads it, so the file is opened for sharing, and only whole
    # lines are taken: a line in the middle of its writing waits for the next
    # look. A file that cannot be opened at this moment waits too, and the
    # run ends only after a look that read every line.
    $caughtUp = -not (Test-Path $output)
    if (-not $caughtUp) {
      try {
        $stream = [IO.File]::Open($output, 'Open', 'Read', 'ReadWrite')
        try {
          $new = New-Object byte[] ([Math]::Max(0, $stream.Length - $read))
          $null = $stream.Seek($read, 'Begin')
          $got = $stream.Read($new, 0, $new.Length)
        } finally { $stream.Dispose() }
        $end = if ($got -gt 0) { [Array]::LastIndexOf($new, [byte]10, $got - 1) } else { -1 }
        if ($end -ge 0) {
          # A UTF-8 file may start with a byte order mark.
          $skip = if ($read -eq 0 -and $end -ge 2 -and $new[0] -eq 0xEF -and $new[1] -eq 0xBB -and $new[2] -eq 0xBF) { 3 } else { 0 }
          $lines = [Text.Encoding]::UTF8.GetString($new, $skip, $end + 1 - $skip) -split "`r?`n"
          # The text ends with a line end, so the last piece is empty.
          for ($i = 0; $i -lt $lines.Count - 1; $i++) { Write-Output $lines[$i] }
          $read += $end + 1
          # The command printed: it is at work, so the wait starts again.
          $deadline = (Get-Date).AddSeconds($SilenceSeconds)
        }
        # Caught up: every byte that the file held was a whole line, now shown.
        $caughtUp = ($got -eq 0) -or ($end -eq $got - 1)
      } catch [IO.IOException] {
        $caughtUp = $false
      }
    }
    $done = $done -and $caughtUp
    if ($done) {
      $code = [int](Get-Content "$job\exit.txt" | Select-Object -First 1)
      break
    }
    if ((Get-Date) -gt $deadline) {
      Write-Output "The command printed nothing for $SilenceSeconds s in the desktop session, so it was stopped."
      Stop-ScheduledTask -TaskName $task -ErrorAction SilentlyContinue
      $code = 124
      break
    }
    Start-Sleep -Milliseconds 500
  }
} finally {
  Unregister-ScheduledTask -TaskName $task -Confirm:$false -ErrorAction SilentlyContinue
  Remove-Item -Recurse -Force $job -ErrorAction SilentlyContinue
}
exit $code
