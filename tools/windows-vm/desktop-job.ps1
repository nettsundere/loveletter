# Runs in the desktop session of the Windows VM, started by the scheduled
# task that run-on-desktop.ps1 makes. It runs the job's command.ps1, adds
# each line of its output to output.txt as the line comes, and writes the
# exit code to exit.txt last, so the waiting script knows that it ended.
param([Parameter(Mandatory)][string]$Job)
$ErrorActionPreference = 'Continue'
# The scenarios print text in every language the app speaks. The console
# would turn what it cannot show into "?" (Chinese and Russian read as "????"
# in a run's log, 2026-11-16), so this script reads and writes UTF-8.
try { [Console]::OutputEncoding = [Text.Encoding]::UTF8 } catch {}
$OutputEncoding = [Text.Encoding]::UTF8
. (Join-Path $PSScriptRoot 'build-env.ps1')
$output = Join-Path $Job 'output.txt'
# The file is opened once and stays open until the command ends; the script
# that waits may read it meanwhile. Add-Content opened the file anew for
# every line, and PowerShell 5.1 refuses that while another program reads
# the file: the line was then dropped, and the error went to a window that
# nobody sees. Of 21 failed runs, 4 lost a line this way (2026-11-27).
$stream = [IO.File]::Open($output, 'Append', 'Write', 'Read')
$writer = New-Object IO.StreamWriter($stream, (New-Object Text.UTF8Encoding($false)))
$global:LASTEXITCODE = 0
$code = 0
try {
  # command.ps1 ends with its own exit code (see run-on-desktop.ps1).
  & (Join-Path $Job 'command.ps1') *>&1 | ForEach-Object {
    $writer.WriteLine("$_".TrimEnd())
    $writer.Flush()
  }
  $code = $LASTEXITCODE
} catch {
  $writer.WriteLine("$_".TrimEnd())
  $code = 1
} finally {
  $writer.Dispose()
}
# The exit code appears under its name only when it is written whole: the
# waiting script reads the file as soon as it sees it.
$exit = Join-Path $Job 'exit.txt'
Set-Content -Path "$exit.part" -Value $code
Move-Item -Path "$exit.part" -Destination $exit -Force
