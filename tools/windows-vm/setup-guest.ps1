# Runs in the Windows VM over SSH, from `cargo xtask ui-windows --setup`,
# once the unattended install has turned SSH on. It installs what a build
# of the tree needs, all of it open source, with no Microsoft build tools:
# - rustup, with the toolchain that rust-toolchain.toml names, for the host
#   aarch64-pc-windows-gnullvm (the LLVM toolchain for Windows);
# - the x86_64 target of the same toolchain, so the VM can also build the
#   x64 program and run it through Windows' own x64 emulation;
# - llvm-mingw, which gives that toolchain its linker and C compiler;
# - the Windows App Runtime, the framework package that holds WinUI 3, for
#   ARM64 and for x64, from the MSIX files that the Mac copied into
#   C:\loveletter-vm\winappsdk, so that the Windows app starts in the VM.
# Every step is skipped when already done, so running setup again resumes
# an interrupted setup.
#
# Each file that the script downloads is checked against its SHA-256 before
# it is run or unpacked. The Mac passes the two of llvm-mingw, which it pins
# beside the release (xtask/src/windows_toolchain.rs). The one of rustup's
# installer is written below, and a test compares it with the other
# setup scripts' (xtask/src/checked_download.rs).
param(
  [Parameter(Mandatory)][string]$Toolchain,
  [Parameter(Mandatory)][string]$LlvmMingw,
  [Parameter(Mandatory)][string]$LlvmMingwSha256Arm64,
  [Parameter(Mandatory)][string]$LlvmMingwSha256X64,
  [Parameter(Mandatory)][string]$ReadyMark,
  [string]$WindowsAppSdk = ''
)
# Windows PowerShell turns every line that a program writes to its error
# output into an error, and rustup writes its progress there. So errors do
# not stop the script by themselves: each step checks how its program ended.
$ErrorActionPreference = 'Continue'
$ProgressPreference = 'SilentlyContinue'
$vm = 'C:\loveletter-vm'
$host_triple = if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { 'aarch64-pc-windows-gnullvm' } else { 'x86_64-pc-windows-gnullvm' }
$cargo_bin = Join-Path $env:USERPROFILE '.cargo\bin'
Remove-Item -Force -ErrorAction SilentlyContinue (Join-Path $vm $ReadyMark)

function Step($text) { Write-Output ''; Write-Output "== $text" }
function Download($url, $file, $sha256) {
  # curl.exe ships with Windows and resumes a download that the network dropped.
  curl.exe -fsSL --retry 10 --retry-all-errors -C - -o $file $url
  if ($LASTEXITCODE) { throw "could not download $url (curl ended with $LASTEXITCODE); is the VM online?" }
  # A file that is not the one that the tree names is never run.
  $found = (Get-FileHash -Algorithm SHA256 -Path $file).Hash.ToLower()
  if ($found -ne $sha256) {
    Remove-Item -Force $file
    throw "the file from $url is not the one that this setup expects: its SHA-256 is $found, and the tree names $sha256. The file is deleted; run the setup again, and if the same happens, do not use that release"
  }
}
# The arguments come as one array, so that PowerShell does not read
# `--profile` or `-y` as a parameter of this function.
function Run([string]$Program, [string[]]$Arguments) {
  & $Program @Arguments 2>&1 | ForEach-Object { "$_" }
  if ($LASTEXITCODE) { throw "$Program $Arguments ended with $LASTEXITCODE" }
}

# QEMU's NVMe disk crashed QEMU when Windows sent it trim, the notice of the
# blocks that deleted files free (2026-11-16: a segmentation fault in its
# `nvme_dsm_cb` while a run unpacked the tree). So Windows sends none. The
# disk then keeps the room of deleted files until it is written again.
Step 'no trim for the virtual disk'
fsutil behavior set DisableDeleteNotify 1 | Out-Null
if ($LASTEXITCODE) { throw "fsutil could not turn trim off (it ended with $LASTEXITCODE)" }

# The firmware's screen starts at 800 by 600, and Windows keeps the first
# mode that it saw for the screen. A main window with its column pane does
# not fit that, and UI Automation would not make a window wider than it
# (2026-11-16). So the boot manager takes the firmware's largest mode (1024
# by 768), and a stored smaller mode goes; Windows stores the new one at the
# next start.
Step 'the largest screen the firmware offers'
bcdedit /set '{globalsettings}' highestmode on | Out-Null
foreach ($where in 'Configuration', 'Connectivity') {
  Get-ChildItem "HKLM:\SYSTEM\CurrentControlSet\Control\GraphicsDrivers\$where" -ErrorAction SilentlyContinue |
    Where-Object { $_.PSChildName -like 'MSNILNOEDID*' } |
    Remove-Item -Recurse -Force
}

# The release of rustup, and the SHA-256 of its installer for each host
# that has one. rustup publishes no installer for x86_64-pc-windows-gnullvm.
$rustup_release = '1.29.3'
$rustup_sha256 = @{
  'aarch64-pc-windows-gnullvm' = '6055a192e5e47e50d354f41d236163e463b1cd858e55dc86380c5090a47e4d19'
}
Step "rustup $rustup_release for $host_triple"
if (-not (Test-Path (Join-Path $cargo_bin 'rustup.exe'))) {
  if (-not $rustup_sha256.ContainsKey($host_triple)) {
    throw "this setup names no checked rustup installer for $host_triple; the VM is Windows on ARM64"
  }
  $init = Join-Path $vm 'rustup-init.exe'
  Download "https://static.rust-lang.org/rustup/archive/$rustup_release/$host_triple/rustup-init.exe" $init $rustup_sha256[$host_triple]
  Run $init @('-y', '--default-host', $host_triple, '--default-toolchain', 'none', '--profile', 'minimal', '--no-modify-path')
  Remove-Item $init
} else {
  Write-Output 'already installed'
}
$rustup = Join-Path $cargo_bin 'rustup.exe'

Step "Rust $Toolchain, and its x86_64 target for the x64 build"
Run $rustup @('toolchain', 'install', $Toolchain, '--profile', 'minimal', '--component', 'rustfmt', '--component', 'clippy', '--component', 'llvm-tools-preview', '--component', 'rust-src', '--target', 'x86_64-pc-windows-gnullvm')
Run $rustup @('default', $Toolchain)
# Each toolchain that rust-toolchain.toml named once stays installed, about
# 0.5 GB each, so the ones that the tree no longer names are removed.
foreach ($line in (& $rustup toolchain list)) {
  $name = ($line -split ' ')[0]
  if ($name -and $name -ne "$Toolchain-$host_triple") {
    Run $rustup @('toolchain', 'uninstall', $name)
    Write-Output "removed the Rust toolchain $name, which the tree no longer names"
  }
}

Step "llvm-mingw $LlvmMingw (linker and C compiler)"
$llvm = 'C:\llvm-mingw'
$stamp = Join-Path $llvm 'loveletter-version.txt'
if ((Test-Path $stamp) -and ((Get-Content $stamp) -eq $LlvmMingw)) {
  Write-Output 'already installed'
} else {
  $arch = if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { 'aarch64' } else { 'x86_64' }
  $name = "llvm-mingw-$LlvmMingw-ucrt-$arch"
  $zip = Join-Path $vm "$name.zip"
  $sha256 = if ($arch -eq 'aarch64') { $LlvmMingwSha256Arm64 } else { $LlvmMingwSha256X64 }
  Download "https://github.com/mstorsjo/llvm-mingw/releases/download/$LlvmMingw/$name.zip" $zip $sha256
  if (Test-Path $llvm) { Remove-Item -Recurse -Force $llvm }
  # tar.exe ships with Windows and unpacks a zip many times faster than Expand-Archive.
  Run tar.exe @('-xf', $zip, '-C', 'C:\')
  Rename-Item "C:\$name" $llvm
  Remove-Item $zip
  Set-Content -Path $stamp -Value $LlvmMingw
}

Step 'PATH: cargo and llvm-mingw for every new session'
$path = [Environment]::GetEnvironmentVariable('Path', 'User')
$parts = @($path -split ';' | Where-Object { $_ })
foreach ($dir in @($cargo_bin, "$llvm\bin")) {
  if ($parts -notcontains $dir) { $parts += $dir }
}
[Environment]::SetEnvironmentVariable('Path', ($parts -join ';'), 'User')
# The same linkers for a person who logs on to the VM; the scripts set them
# for themselves (build-env.ps1).
foreach ($arch in @('aarch64', 'x86_64')) {
  $name = "CARGO_TARGET_$($arch.ToUpper())_PC_WINDOWS_GNULLVM_LINKER"
  [Environment]::SetEnvironmentVariable($name, "$arch-w64-mingw32-clang", 'User')
}
. (Join-Path $PSScriptRoot 'build-env.ps1')

Step "Windows App Runtime $WindowsAppSdk (the framework package of WinUI 3), for ARM64 and x64"
foreach ($arch in @('arm64', 'x64')) {
  $msix = Join-Path $vm "winappsdk\Microsoft.WindowsAppRuntime.2-$arch.msix"
  if (-not (Test-Path $msix)) { throw "the Mac did not copy $msix into the VM" }
  # A mark beside the package says which release this setup installed. The
  # package's own version follows another numbering, so it cannot be
  # compared with the release.
  $mark = Join-Path $vm "winappsdk\installed-$WindowsAppSdk-$arch"
  $wanted = $arch -replace 'x64', 'X64' -replace 'arm64', 'Arm64'
  $have = Get-AppxPackage -Name 'Microsoft.WindowsAppRuntime.2' | Where-Object { "$($_.Architecture)" -eq $wanted }
  if ((Test-Path $mark) -and $have) {
    Write-Output "${arch}: already installed ($($have[0].Version))"
    continue
  }
  # Windows refuses to install a package from a session without a desktop
  # (access denied, 0x80070005), and SSH gives such a session. So the
  # install runs in the desktop session that is logged on, as the UI
  # scenarios do.
  & (Join-Path $PSScriptRoot 'run-on-desktop.ps1') -Command "Add-AppxPackage -Path '$msix'" -SilenceSeconds 900
  if ($LASTEXITCODE) { throw "the desktop session could not install $msix (see above)" }
  $have = Get-AppxPackage -Name 'Microsoft.WindowsAppRuntime.2' | Where-Object { "$($_.Architecture)" -eq $wanted }
  if (-not $have) { throw "Add-AppxPackage ran, but Windows lists no Windows App Runtime 2 for $arch" }
  New-Item -ItemType File -Force -Path $mark | Out-Null
  Write-Output "${arch}: installed $WindowsAppSdk ($(($have | Sort-Object Version | Select-Object -Last 1).Version))"
}

Step 'Check: a program built here runs, natively and through the x64 emulation'
$check = Join-Path $vm 'toolchain-check'
# A check of an earlier setup may still be here: the x64 emulation holds the
# program that it ran for a while after it ends.
Remove-Item -Recurse -Force $check -ErrorAction SilentlyContinue
Run cargo @('new', '--quiet', '--vcs', 'none', $check)
Push-Location $check
try {
  Run cargo @('run', '--quiet', '--release')
  Run cargo @('run', '--quiet', '--release', '--target', 'x86_64-pc-windows-gnullvm')
} finally {
  Pop-Location
}
Remove-Item -Recurse -Force $check -ErrorAction SilentlyContinue
Write-Output "rustc: $(& rustc --version)"
Write-Output "clang: $((& clang --version)[0])"

New-Item -ItemType File -Force -Path (Join-Path $vm $ReadyMark) | Out-Null
Write-Output ''
Write-Output 'The VM is ready.'
