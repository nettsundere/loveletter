# Runs once, elevated, when the account `loveletter` first logs on after the
# unattended install (see autounattend.xml). It turns on SSH for the Mac's
# key and keeps the desktop session logged on and awake, because the UI
# tests drive windows in that session. Everything after SSH is set up by
# setup-guest.ps1 over SSH, so a change there needs no new install.
$ErrorActionPreference = 'Continue'
$vm = 'C:\loveletter-vm'
New-Item -ItemType Directory -Force -Path $vm | Out-Null
Start-Transcript -Path "$vm\first-logon.log" -Append | Out-Null
$cd = $PSScriptRoot

function Set-Value($path, $name, $value, $type = 'DWord') {
  New-Item -Path $path -Force -ErrorAction SilentlyContinue | Out-Null
  New-ItemProperty -Path $path -Name $name -Value $value -PropertyType $type -Force | Out-Null
}

Write-Output '== Log on automatically, for good'
# The unattended AutoLogon counts down and then forgets the password, so
# the count goes and the password stays.
$winlogon = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon'
Set-Value $winlogon AutoAdminLogon '1' String
Set-Value $winlogon DefaultUserName 'loveletter' String
Set-Value $winlogon DefaultPassword 'loveletter' String
Set-Value $winlogon DefaultDomainName $env:COMPUTERNAME String
Remove-ItemProperty -Path $winlogon -Name AutoLogonCount -ErrorAction SilentlyContinue

Write-Output '== Never sleep, never turn the screen off, never lock'
powercfg.exe /change standby-timeout-ac 0
powercfg.exe /change monitor-timeout-ac 0
powercfg.exe /change hibernate-timeout-ac 0
powercfg.exe /hibernate off
Set-Value 'HKCU:\Control Panel\Desktop' ScreenSaveActive '0' String
Set-Value 'HKCU:\Control Panel\Desktop' ScreenSaverIsSecure '0' String
Set-Value 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\System' DisableLockScreenAppNotifications 1
Set-Value 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System' InactivityTimeoutSecs 0
# No "finish setting up your device" screen at a later logon.
Set-Value 'HKCU:\Software\Microsoft\Windows\CurrentVersion\UserProfileEngagement' ScoobeSystemSettingEnabled 0

Write-Output '== No automatic updates: the VM keeps the Windows it was set up with'
# An update that the VM downloads only takes room on its disk, and an
# install restarts it in the middle of a run.
Set-Value 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU' NoAutoUpdate 1
Set-Value 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU' NoAutoRebootWithLoggedOnUsers 1
Set-Value 'HKLM:\SOFTWARE\Policies\Microsoft\WindowsStore' AutoDownload 2

Write-Output '== Long paths, and scripts that this machine wrote may run'
Set-Value 'HKLM:\SYSTEM\CurrentControlSet\Control\FileSystem' LongPathsEnabled 1
Set-ExecutionPolicy -Scope LocalMachine -ExecutionPolicy RemoteSigned -Force

Write-Output '== Defender leaves the builds alone'
# Scanning every file that cargo writes makes a build several times slower.
Add-MpPreference -ExclusionPath $vm, "$env:USERPROFILE\.cargo", "$env:USERPROFILE\.rustup", 'C:\llvm-mingw' -ErrorAction SilentlyContinue
Add-MpPreference -ExclusionProcess 'cargo.exe', 'rustc.exe', 'clang.exe', 'ld.lld.exe' -ErrorAction SilentlyContinue

Write-Output '== OpenSSH server, for the Mac key only'
if (-not (Get-Service sshd -ErrorAction SilentlyContinue)) {
  $msi = Join-Path $cd 'OpenSSH.msi'
  Start-Process msiexec.exe -Wait -ArgumentList '/i', "`"$msi`"", '/qn', '/norestart', 'ADDLOCAL=Server,Client'
}
New-Item -ItemType Directory -Force -Path C:\ProgramData\ssh | Out-Null
$keys = 'C:\ProgramData\ssh\administrators_authorized_keys'
Copy-Item (Join-Path $cd 'authorized_keys') $keys -Force
# sshd reads the file only when nobody but Administrators and SYSTEM may write it.
icacls.exe $keys /inheritance:r /grant '*S-1-5-32-544:F' /grant '*S-1-5-18:F' | Out-Null
# SSH runs commands with cmd.exe, which hands a program's output and exit
# code through unchanged. Windows PowerShell would turn every line on the
# error output into an error record.
Set-Service sshd -StartupType Automatic
Restart-Service sshd -Force -ErrorAction SilentlyContinue
Start-Service sshd -ErrorAction SilentlyContinue
if (-not (Get-NetFirewallRule -Name loveletter-sshd -ErrorAction SilentlyContinue)) {
  New-NetFirewallRule -Name loveletter-sshd -DisplayName 'OpenSSH server (loveletter)' -Direction Inbound -Protocol TCP -LocalPort 22 -Action Allow -Profile Any | Out-Null
}
Get-Service sshd | Format-Table -AutoSize Name, Status, StartType

New-Item -ItemType File -Force -Path "$vm\first-logon.done" | Out-Null
Stop-Transcript | Out-Null
