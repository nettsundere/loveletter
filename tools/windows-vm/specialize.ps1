# Runs once as SYSTEM in the specialize pass of the unattended install (see
# autounattend.xml), before the first logon. It adds the driver for the
# VM's virtio network card, which Windows does not have, so the network
# works by the time first-logon.ps1 turns on SSH.
#
# Only that driver: on 2026-11-08, with every ARM64 driver from UTM's guest
# tools added here, Windows 26300 stopped with PAGE_FAULT_IN_NONPAGED_AREA
# (0x50) right after the display driver came in, and Setup could not go on.
# UTM's own answer file leaves the display driver out as well.
$ErrorActionPreference = 'Continue'
New-Item -ItemType Directory -Force -Path C:\loveletter-vm | Out-Null
Start-Transcript -Path C:\loveletter-vm\specialize.log -Append | Out-Null
pnputil.exe /add-driver (Join-Path $PSScriptRoot 'drivers\*.inf') /subdirs /install
Stop-Transcript | Out-Null
