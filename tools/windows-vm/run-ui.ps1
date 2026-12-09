# Runs in the Windows VM's desktop session, from `cargo xtask ui-windows`:
# run the blackbox UI scenarios one at a time, measured, and leave their
# coverage slices for the Mac to fetch. UI Automation sees only the windows
# of the session that it runs in, so the scenarios and the app share the
# desktop.
# Arguments: the scenario files to run (`windows_driver`); the files that
# are for Windows when none are given. -Layers names the test layers to
# run, separated by commas (`cli,crate,ui` for `cargo xtask windows`); the
# CLI and the crate tests are measured the same way as the scenarios.
# PowerShell reads `cli,crate` as a list, so the parameter is one.
# -Plain runs the named scenarios without measuring them: the quick run of
# a change in its worktree, which builds the app once and not twice (or
# not at all, when the Mac built it).
# -X64 (with -Plain) runs them with the x86_64 app, the CLI and the reader,
# under Windows' own emulation: the build that most Windows PCs take.
# A plain run whose programs the Mac built (the folder windows-programs in
# the tree, from `cargo xtask ui-windows`) runs those and builds nothing.
# A name of the form <file>::<test> (with -Plain) runs that one test of the
# file alone, with its output as it comes, the driver's steps included
# (`cargo xtask ui-windows <file>::<test>`, xtask/src/one_test.rs). -Times
# runs the single tests that many times in a row, and the run stops at the
# first one that fails.
# Every parameter but the scenarios is given by its name: a number that
# could also take a place would take the first scenario's.
[CmdletBinding(PositionalBinding = $false)]
param([string[]]$Layers = @('ui'), [switch]$Plain, [switch]$X64, [int]$Times = 1, [Parameter(ValueFromRemainingArguments)][string[]]$Scenarios)
$ErrorActionPreference = 'Continue'
# The VM's disk and its six cores are slower than a laptop's, and a step
# runs beside a build that just ended. A person waiting for a control gives
# it a minute; so does the Linux gate.
if (-not $env:LOVELETTER_UI_TIMEOUT_SECS) { $env:LOVELETTER_UI_TIMEOUT_SECS = '60' }
# A scenario that fails prints what the driver could see of the app.
if (-not $env:LOVELETTER_UI_TREE) { $env:LOVELETTER_UI_TREE = '1' }
# A notification that Windows shows stands in front of the app, and a key
# that a scenario presses then goes nowhere (2026-11-15, add_style). The
# runs turn notifications off for the test user every time, so that a VM
# set up before this line gets the setting too.
$toasts = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\PushNotifications'
New-Item -Path $toasts -Force -ErrorAction SilentlyContinue | Out-Null
Set-ItemProperty -Path $toasts -Name ToastEnabled -Value 0 -Type DWord -ErrorAction SilentlyContinue
$center = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Notifications\Settings'
New-Item -Path $center -Force -ErrorAction SilentlyContinue | Out-Null
Set-ItemProperty -Path $center -Name NOC_GLOBAL_SETTING_TOASTS_ENABLED -Value 0 -Type DWord -ErrorAction SilentlyContinue
$tree = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
Set-Location $tree

# The suite runs instrumented (cargo-llvm-cov's environment, its own target
# subdirectory), as it does in the macOS VM and the Linux container. A VM
# set up before coverage came gets cargo-llvm-cov here, once.
if (-not $Plain -and -not (Get-Command cargo-llvm-cov -ErrorAction SilentlyContinue)) {
  Write-Output 'installing cargo-llvm-cov (once)'
  cargo install cargo-llvm-cov --locked --quiet
  if ($LASTEXITCODE) { exit 70 }
}

# The app writes where it failed in a log; a windowed program has no
# console to say it. The log is emptied before the run, so a failure shows
# what the app wrote in this run and nothing from earlier ones. Each
# scenario has a log of its own: a plain run empties this file before each
# one (below), and a measured run names a file a scenario
# (xtask/src/coverage.rs).
$log = Join-Path $env:TEMP 'loveletter-ui.log'
Remove-Item $log -ErrorAction SilentlyContinue
$env:LOVELETTER_UI_LOG = $log
# The words with which the app's log starts the line of an error that XAML
# could not handle, a layout cycle among them. xtask/src/scenario_records.rs
# holds the same words, and a test there reads them in this file.
$xamlGaveUp = 'XAML could not handle an error: '
# A scenario that fails keeps its run in a folder of its own, which the Mac
# fetches (xtask/src/scenario_records.rs): what it printed, the app's log
# and a few words on the run.
$records = Join-Path $tree 'target\coverage\failed\windows'
Remove-Item -Recurse -Force (Join-Path $tree 'target\coverage\failed'), (Join-Path $tree 'target\coverage\came-and-went') -ErrorAction SilentlyContinue
$utf8 = New-Object Text.UTF8Encoding($false)

# A scenario that hangs would hold the VM, and the Mac with it, until
# someone ended the run by hand: three times in the week to 2026-11-28 a
# scenario stood still for 9 to 17 minutes (item 550). So each plain run of
# a scenario or a test has the clock of a measured one (xtask runs that one,
# with the code of xtask/src/running_scenarios.rs): a line a minute while it
# runs, and at the limit an end of it with everything that it started, the
# app among them. The pictures of the screen that the Mac takes, and the
# app's log, join its record as for any failure. The words and the number
# are the ones of that file, and a test there checks that they are.
$usual = 900
$limit = $usual
$asked = "$env:LOVELETTER_UI_SCENARIO_LIMIT_SECS".Trim()
if ($asked -match '^[0-9]+$' -and [int64]$asked -gt 0 -and [int64]$asked -le [uint32]::MaxValue) { $limit = [int64]$asked }
# How often a scenario that still runs says so, in seconds.
$stillEvery = 60

# The test that the harness names in a line of its output: it prints
# `test <name> ... ` when a test starts and the result on the same line
# when the test ends. Nothing for a line of a test that ended.
function Get-RunningTest([string]$line) {
  if ($line -match '^test (.+?) \.\.\.(.*)$') {
    if ($Matches[2].TrimStart() -match '^(ok|FAILED|ignored)') { return $null }
    return $Matches[1]
  }
  return $null
}

# Run one scenario's program, or one test of it, with its clock. `$line` is
# the command for cmd, `$test` the single test or nothing. Its output comes
# as it comes, and the run keeps it in $script:out. Sets $script:code,
# $script:ran (seconds), $script:running (the test that it was in) and
# $script:atTheLimit.
function Invoke-WithClock([string]$file, [string]$line, [string]$test) {
  $output = Join-Path $temp "scenario-$file.out"
  Remove-Item $output -ErrorAction SilentlyContinue
  # cmd writes the program's two streams into one file, line by line as the
  # program writes them, and lets this script read the file meanwhile. Its
  # exit code is the program's.
  $process = Start-Process -FilePath cmd.exe -NoNewWindow -PassThru `
    -ArgumentList "/d /s /c `"$line > `"$output`" 2>&1`""
  # The exit code can be read at the end only through a handle taken now.
  $null = $process.Handle
  $began = Get-Date
  $script:out = New-Object Collections.Generic.List[string]
  $script:running = $test
  $script:atTheLimit = $false
  $read = 0
  $said = 0
  while ($true) {
    $exited = $process.HasExited
    if (Test-Path $output) {
      try {
        $stream = [IO.File]::Open($output, 'Open', 'Read', 'ReadWrite')
        try {
          $new = New-Object byte[] ([Math]::Max(0, $stream.Length - $read))
          $null = $stream.Seek($read, 'Begin')
          $got = $stream.Read($new, 0, $new.Length)
        } finally { $stream.Dispose() }
        # Whole lines, and at the end the last one without its line end.
        $end = if ($got -gt 0) { [Array]::LastIndexOf($new, [byte]10, $got - 1) } else { -1 }
        if ($exited -and $got -gt 0) { $end = $got - 1 }
        if ($end -ge 0) {
          $text = [Text.Encoding]::UTF8.GetString($new, 0, $end + 1)
          $read += $end + 1
          $lines = @($text -split "`r?`n")
          if ($text.EndsWith("`n")) { $lines = @($lines | Select-Object -SkipLast 1) }
          foreach ($one in $lines) {
            Write-Output $one
            $script:out.Add($one)
            if (-not $test -and $one -match '^test .+ \.\.\.') { $script:running = Get-RunningTest $one }
          }
        }
        # A test that started and has not ended stands in a line without
        # its end.
        if (-not $test -and $got -gt $end + 1) {
          $partial = Get-RunningTest ([Text.Encoding]::UTF8.GetString($new, $end + 1, $got - $end - 1))
          if ($partial) { $script:running = $partial }
        }
      } catch [IO.IOException] {}
    }
    if ($exited) { break }
    $script:ran = [int][Math]::Floor(((Get-Date) - $began).TotalSeconds)
    if ($script:ran -ge $limit -and -not $script:atTheLimit) {
      $script:atTheLimit = $true
      # cmd, the program, the app and whatever else they started.
      taskkill /T /F /PID $process.Id 2>&1 | Out-Null
      Get-Process loveletter-test-window, loveletter-windows -ErrorAction SilentlyContinue |
        Stop-Process -Force -ErrorAction SilentlyContinue
    } elseif ([Math]::Floor($script:ran / $stillEvery) -gt $said) {
      $said = [Math]::Floor($script:ran / $stillEvery)
      $minutes = [int][Math]::Floor($script:ran / 60)
      if ($script:running) { $running = $script:running; Write-Output "ui: still running: ${file}, $minutes min, in the test ${running}" }
      else { Write-Output "ui: still running: ${file}, $minutes min, between two tests" }
    }
    Start-Sleep -Milliseconds 500
  }
  $process.WaitForExit()
  if (-not $script:atTheLimit) { $script:ran = [int][Math]::Floor(((Get-Date) - $began).TotalSeconds) }
  $script:code = if ($script:atTheLimit) { 124 } else { $process.ExitCode }
  Remove-Item $output -ErrorAction SilentlyContinue
}

# One slice per scenario, packed into one file that the Mac copies out.
$base = Split-Path -Parent $tree
$slices = Join-Path $base 'coverage-slices'
$packed = Join-Path $base 'coverage-slices.tar'
Remove-Item -Recurse -Force $slices -ErrorAction SilentlyContinue
Remove-Item -Force $packed -ErrorAction SilentlyContinue

# The closing lines of a plain run, for the Mac to read (see below).
$result = Join-Path $base 'ui-result.txt'
Remove-Item -Force $result -ErrorAction SilentlyContinue

# The tests make their fonts in the temp folder, and a font is hundreds of
# small files. The virus scanner reads each new file there: a fresh Latin
# font took 2.8 s in the user's temp folder and 1.5 s in a folder that the
# scanner leaves alone (2026-11-15, two rounds). So the temp folder of the
# run is one beside the tree, which first-logon.ps1 excluded.
$temp = Join-Path $base 'tmp'
Remove-Item -Recurse -Force $temp -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $temp | Out-Null
$env:TEMP = $temp
$env:TMP = $temp

# The state of the VM, first: a run on a VM in a bad state fails in ways
# that look like the app's (a desktop of 800 by 600 kept windows from growing,
# 2026-11-16). This script runs in the desktop session, which sees the real
# screen.
try {
  Add-Type -AssemblyName System.Windows.Forms
  $screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $trim = if ((fsutil behavior query DisableDeleteNotify | Select-String 'NTFS DisableDeleteNotify = 1')) { 'off' } else { 'on' }
  $free = [int]((Get-PSDrive C).Free / 1GB)
  Write-Output "--- the VM: screen $($screen.Width) by $($screen.Height), trim $trim, $free GB free on C:"
  if ($screen.Width -lt 1024) {
    Write-Output "--- the VM's screen is smaller than 1024 by 768, so a window cannot grow to what the scenarios ask; setup-guest.ps1 (its screen step) sets it right"
  }
  if ($trim -eq 'on') {
    Write-Output "--- trim is on, which crashed QEMU's disk once; setup-guest.ps1 (its trim step) turns it off"
  }
} catch {}

# Keys go to the window in front, so the scenarios take turns; xtask runs
# them one after another.
$named = @($Layers | ForEach-Object { $_ -split ',' } | Where-Object { $_ } |
  ForEach-Object { '--layer'; $_ })
$programs = Join-Path $tree 'windows-programs'
$prebuilt = $Plain -and (Test-Path $programs)
if ($prebuilt) {
  Write-Output "--- the Mac built the programs; the VM only runs them"
  $status = 0
  if ($X64) {
    $env:LOVELETTER_UI_BIN = "$programs\x64\loveletter-windows.exe"
    Write-Output "--- the scenarios drive the x86_64 app: $env:LOVELETTER_UI_BIN"
  }
}
if ($Plain) {
  # The app and the test window are built once, then each scenario file
  # runs by itself: keys go to the window in front, so they take turns.
  if (-not $prebuilt) {
    cargo build -p loveletter-ui-windows -p loveletter-cli -p loveletter-ui-driver --bins
    $status = $LASTEXITCODE
  }
  if ($X64 -and -not $prebuilt -and -not $status) {
    # The scenarios and the driver stay ARM64; the app that they drive, and
    # the CLI and the reader beside it, are the x86_64 build.
    cargo build --target x86_64-pc-windows-gnullvm -p loveletter-ui-windows -p loveletter-cli -p loveletter-ocr --bins
    $status = $LASTEXITCODE
    $env:LOVELETTER_UI_BIN = "$env:CARGO_TARGET_DIR\x86_64-pc-windows-gnullvm\debug\loveletter-windows.exe"
    Write-Output "--- the scenarios drive the x86_64 app: $env:LOVELETTER_UI_BIN"
  }
  # Every scenario runs, so that one run names every failure. A run of
  # every scenario takes hours, so each one starts with a line that says
  # how far the run is and how long the rest will take, and the run ends
  # with the scenarios that failed and the step at which each one stopped.
  if (-not $status) {
    # The output of each scenario passes through PowerShell, which reads it
    # as UTF-8, as cargo writes it.
    try { [Console]::OutputEncoding = [System.Text.Encoding]::UTF8 } catch {}
    if ($limit -ne $usual) { Write-Output "ui: a scenario may run for $limit s in this run, not $usual s (LOVELETTER_UI_SCENARIO_LIMIT_SECS is set)" }
    $started = Get-Date
    # How each scenario ended, for the account at the end.
    $account = @()
    $failed = @()
    $stops = @()
    # A run of single tests: each name is <file>::<test>, and the names run
    # -Times times in a row.
    $single = @($Scenarios | Where-Object { $_ -match '::' }).Count -gt 0
    $perRound = $Scenarios.Count
    if ($single -and $Times -gt 1) { $Scenarios = @(1..$Times | ForEach-Object { $Scenarios }) }
    $closing = @()
    $count = $Scenarios.Count
    for ($i = 0; $i -lt $count; $i++) {
      $scenario = $Scenarios[$i]
      $file, $test = $scenario -split '::', 2
      $round = [int][Math]::Floor($i / $perRound) + 1
      $elapsed = ((Get-Date) - $started).TotalMinutes
      $line = "--- scenario $($i + 1) of ${count}: $scenario, $([int][Math]::Floor($elapsed)) min so far"
      # The Mac reads the file's name after `--- scenario `, for the
      # pictures of the screen that join a failed run's record.
      if ($single -and $Times -gt 1) { $line = "--- scenario $file, run $round of ${Times}: $scenario" }
      elseif ($single) { $line = "--- scenario ${file}: $scenario" }
      # The first scenario also builds the test crate, so the time left is
      # judged from the scenarios after it.
      if ($i -eq 1) { $firstTook = $elapsed }
      if ($i -gt 1 -and -not $single) {
        $left = ($elapsed - $firstTook) / ($i - 1) * ($count - $i)
        $line += ", about $([int][Math]::Ceiling($left)) min left"
      }
      Write-Output $line
      # Each scenario starts with an empty app log, so that what a failed
      # one printed is its own and not the run's.
      Remove-Item $log -ErrorAction SilentlyContinue
      # One test runs with what it prints as it comes: the driver writes
      # its steps to the standard error. A whole file runs with the
      # harness's own capture, unless LOVELETTER_UI_TIMES asks for the time
      # of each step and of the driver's looks, which a passing test prints
      # only so. Both streams join the output, line by line.
      $harness = if ($test) { "$test --exact --test-threads=1 --nocapture" } elseif ($env:LOVELETTER_UI_TIMES) { '--test-threads=1 --nocapture' } else { '--test-threads=1' }
      $line = if ($prebuilt) { "`"$programs\$file.exe`" $harness" } else { "cargo test -p loveletter-ui-blackbox --features ui --test $file -- $harness" }
      Invoke-WithClock $file $line $test
      $out = @($script:out)
      $code = $script:code
      $took = $script:ran
      $at = $null
      if ($script:atTheLimit) {
        $running = $script:running
        if ($running) {
          $note = "ui: the scenario ${file} ran for $took s and was ended at the limit of $limit s while it ran the test ${running}."
          $at = "ended at the limit of $limit s in the test ${running}"
        } else {
          $note = "ui: the scenario ${file} ran for $took s and was ended at the limit of $limit s between two tests."
          $at = "ended at the limit of $limit s between two tests"
        }
        # A whole file says how to run the test that hung alone.
        if (-not $test -and $running) { $note += " Its output so far is kept in its record. To look at it alone: cargo xtask ui-windows ${file}::${running}" }
        elseif (-not $test) { $note += " Its output so far is kept in its record. To look at it alone: cargo xtask ui-windows ${file}" }
        Write-Output $note
        $out += $note
      }
      # A test that is compiled for another system is not in the program:
      # the harness then runs nothing and reports success.
      if ($test -and -not $code -and -not @($out | Where-Object { $_ -match '^running 1 test' }).Count) {
        $status = 1
        $closing += "--- $scenario ran no test: the program of $file holds no test called $test on Windows. The test may be compiled for another system; look at the cfg lines above it"
        break
      }
      if ($code) {
        $status = $code
        $failed += $scenario
        # The failure's block ends with what the app itself said during the
        # scenario: the end of its log here, the whole log in the record.
        $logged = @()
        if (Test-Path $log) { $logged = @(Get-Content $log -Encoding UTF8 | Where-Object { $_.Trim() }) }
        if ($logged.Count -gt 60) {
          Write-Output "=== the app's log in $scenario, its last 60 lines of $($logged.Count) ==="
          $logged | Select-Object -Last 60
        } elseif ($logged.Count) {
          Write-Output "=== the app's log in $scenario ==="
          $logged
        }
        # The runner names where a test stopped: at a step, at the app's
        # launch or quit, or with the app gone.
        $stopped = @($out | Where-Object { $_ -match '^\[[A-Za-z0-9_]+\] (step \d+:|launch |quit|app exited|the app is no longer running)' })
        if ($at) { $stopped = @("[$file] $at") + $stopped }
        $stops += @($stopped | ForEach-Object { if ($_.Length -gt 300) { $_.Substring(0, 300) + '…' } else { $_ } })
        if (-not $at -and $stopped.Count) { $at = $stopped[0] }
        $account += if ($at) { "ui: ${scenario} failed: $at" } else { "ui: ${scenario} failed" }
        # The record of the run that failed.
        try {
          $record = Join-Path $records $file
          Remove-Item -Recurse -Force $record -ErrorAction SilentlyContinue
          New-Item -ItemType Directory -Force $record | Out-Null
          [IO.File]::WriteAllLines((Join-Path $record 'output.txt'), [string[]]@($out | ForEach-Object { "$_" }), $utf8)
          if ($logged.Count) { Copy-Item $log (Join-Path $record 'app.log') }
          if (-not $at) { $at = 'the output named no step' }
          $when = (Get-Date).ToUniversalTime().ToString('yyyy-MM-dd HH:mm') + ' UTC'
          $about = @("scenario: $file", 'platform: windows', "failed: $when", "at: $at")
          if ($test) { $about += "test: $test, run alone (run $round of $Times)" }
          [IO.File]::WriteAllLines((Join-Path $record 'about.txt'), [string[]]$about, $utf8)
          Write-Output "ui: the run of $file that failed is kept in target/coverage/failed/windows/$file/"
        } catch {
          Write-Output "ui: the run of $file that failed could not be kept: $_"
        }
        # A run of single tests stops at the first one that fails.
        if ($single) {
          $closing += if ($Times -gt 1) { "--- $scenario failed in run $round of $Times, after $took s; the runs stopped there" } else { "--- $scenario failed after $took s" }
          break
        }
      } elseif (Test-Path $log) {
        # A layout that gave up and happened not to break the test.
        $gaveUp = @(Get-Content $log -Encoding UTF8 | Where-Object { $_.Contains($xamlGaveUp) } |
          ForEach-Object { $_.Substring($_.IndexOf($xamlGaveUp) + $xamlGaveUp.Length).Trim() } | Where-Object { $_ })
        if ($gaveUp.Count) {
          $more = if ($gaveUp.Count -eq 2) { ' (and 1 more such line)' } elseif ($gaveUp.Count -gt 2) { " (and $($gaveUp.Count - 1) more such lines)" } else { '' }
          Write-Output "ui: $scenario passed, but its app's log says that XAML could not handle an error: $($gaveUp[0])$more"
        }
      }
      # A test run alone is a look into a fault or a measure: what the app
      # wrote in its log comes after it when it passed too.
      if ($single -and -not $code -and (Test-Path $log)) {
        $logged = @(Get-Content $log -Encoding UTF8 | Where-Object { $_.Trim() })
        if ($logged.Count) {
          Write-Output "=== the app's log in $scenario ==="
          $logged
        }
      }
      if (-not $code) { $account += "ui: ${scenario} passed" }
      if ($single -and -not $code -and $Times -eq 1) { $closing += "--- $scenario passed in $took s" }
    }
    if ($single) {
      foreach ($stop in $stops) { $closing += "    $stop" }
      if (-not $status -and $Times -gt 1) {
        $closing += "--- $Times runs in a row passed: $(@($Scenarios | Select-Object -First $perRound) -join ' ')"
      }
    } elseif ($failed.Count) {
      $closing += "--- $($failed.Count) of $count scenarios failed: $($failed -join ', ')"
      foreach ($stop in $stops) { $closing += "    $stop" }
    } else {
      $closing += "--- all $count scenarios passed"
    }
    # Every scenario that was named has its line, as in a measured run.
    if (-not $single) { $closing += $account }
    # The closing lines go into a file first, and the Mac reads the file
    # when the output did not carry them: on 2026-11-26 the output of a
    # failed run ended in the middle of the tree.
    Set-Content -Path $result -Value $closing -Encoding UTF8
    $closing
  }
} else {
  cargo xtask test @named --host --no-report --slices-into $slices @Scenarios
  $status = $LASTEXITCODE
}
# Each scenario's log was printed after it when it failed: a plain run
# printed it above, a measured one in xtask. What this file holds after a
# measured run was written outside any scenario.
if (-not $Plain -and $status -and (Test-Path $log)) {
  Write-Output "--- the app's log"
  Get-Content $log -Tail 60
}
# A program that a failed scenario could not quit would stay on the
# desktop and take the keys of the next run.
Get-Process loveletter-test-window, loveletter-windows -ErrorAction SilentlyContinue |
  Stop-Process -Force -ErrorAction SilentlyContinue
if (Test-Path $slices) {
  tar -cf $packed -C $slices .
}
exit $status
