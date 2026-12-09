#!/bin/bash
# Runs inside the macOS VM from `cargo xtask ui-macos --setup`, after lume
# has installed macOS with automatic login and SSH and turned System
# Integrity Protection off. Every step is skipped when already done.
# Arguments: the shared tree, the account's password, the ready mark's name.
set -euo pipefail
share="$1"
password="$2"
ready_mark="$3"

as_root() { printf '%s\n' "$password" | sudo -S -p '' "$@"; }
step() { printf '\n== %s\n' "$*"; }

rm -f "$HOME/$ready_mark"

step "Stay awake: no sleep, no screen saver, no lock"
as_root pmset -a sleep 0 displaysleep 0 disksleep 0 >/dev/null
defaults -currentHost write com.apple.screensaver idleTime -int 0
defaults write com.apple.screensaver askForPassword -int 0

step "Keyboard navigation: Tab stops at every control"
# The scenarios walk whole sheets with Tab, as a person who uses the
# keyboard does (item 142). macOS stops only at text fields and lists
# unless keyboard navigation is on; System Settings › Keyboard turns it on
# with this key.
defaults write -g AppleKeyboardUIMode -int 2

step "No automatic updates: the VM keeps the macOS it was set up with"
# The VM's disk is fixed at 60 GB, and an update that the VM downloads but
# never installs only takes room there: on 2026-11-07, Command Line Tools
# 27.2 held 0.5 GB of /Library/Updates. (Preboot/Cryptexes/Incoming/OS is
# not a download: it is a clone of the running system's own cryptex.)
# macOS 27 still checks for updates: it refuses `softwareupdate --schedule
# off` ("Not authorized to clear preference AutomaticCheckEnabled"). A check
# fetches only the list of updates, about 0.1 MB. These two keys stop the
# downloads and the installs.
for key in AutomaticDownload AutomaticallyInstallMacOSUpdates; do
  as_root defaults write /Library/Preferences/com.apple.SoftwareUpdate "$key" -bool false
done
echo "automatic downloads and macOS installs are off"
if [ -d /Library/Updates ]; then
  staged_kb=$(as_root du -sk /Library/Updates | awk '{print $1}') || staged_kb=0
  as_root find /Library/Updates -mindepth 1 -maxdepth 1 -exec rm -rf {} +
  echo "dropped $((staged_kb / 1024)) MB of downloaded updates from /Library/Updates"
fi

step "Command Line Tools"
if xcode-select -p >/dev/null 2>&1 && [ -x "$(xcode-select -p)/usr/bin/clang" ]; then
  echo "already installed at $(xcode-select -p)"
else
  # softwareupdate lists the tools only while this marker exists.
  marker=/tmp/.com.apple.dt.CommandLineTools.installondemand.in-progress
  touch "$marker"
  label=$(softwareupdate -l 2>/dev/null | sed -n 's/^\* Label: \(Command Line Tools.*\)$/\1/p' | sort -V | tail -1)
  if [ -z "$label" ]; then
    echo "softwareupdate offers no Command Line Tools; is the VM online?" >&2
    exit 1
  fi
  echo "installing $label"
  as_root softwareupdate -i "$label"
  rm -f "$marker"
  as_root xcode-select --switch /Library/Developer/CommandLineTools
fi

step "Rust (rustup, and the toolchain rust-toolchain.toml names)"
# The installer of one release of rustup, checked against its SHA-256 before
# it runs. A test compares both values with the
# other setup scripts' (xtask/src/checked_download.rs).
rustup_release="1.29.3"
rustup_sha256="63752a1919a3a4793173ec70f8f212621a7ce38ba6a246095984482f4de20f9f"
if [ ! -x "$HOME/.cargo/bin/rustup" ]; then
  init="$HOME/rustup-init"
  url="https://static.rust-lang.org/rustup/archive/$rustup_release/aarch64-apple-darwin/rustup-init"
  curl --proto '=https' --tlsv1.2 -sSfL --retry 3 -o "$init" "$url"
  found=$(shasum -a 256 "$init" | cut -d' ' -f1)
  if [ "$found" != "$rustup_sha256" ]; then
    rm -f "$init"
    echo "the file from $url is not the one that this setup expects: its SHA-256 is $found, and the tree names $rustup_sha256. The file is deleted; run the setup again, and if the same happens, do not use that release" >&2
    exit 1
  fi
  chmod +x "$init"
  "$init" -y --profile minimal --default-toolchain none --no-modify-path
  rm -f "$init"
fi
channel=$(sed -n 's/^channel *= *"\(.*\)"/\1/p' "$share/rust-toolchain.toml")
"$HOME/.cargo/bin/rustup" toolchain install "$channel" --profile minimal \
  --component rustfmt --component clippy --component llvm-tools-preview --component rust-src
"$HOME/.cargo/bin/rustup" default "$channel"

step "cargo-llvm-cov (the UI runs build instrumented for coverage)"
if [ -x "$HOME/.cargo/bin/cargo-llvm-cov" ]; then
  echo "already installed"
else
  "$HOME/.cargo/bin/cargo" install cargo-llvm-cov --locked --quiet
fi

step "Accessibility for the test runner"
# The suite reaches the app through the accessibility API and posts keys to
# it; macOS allows both only to a process the user granted Accessibility.
# A command started over SSH answers to sshd's wrapper, so the grant goes
# there. It is written straight into the system's permission database,
# which System Integrity Protection guards: lume turned SIP off for this.
db="/Library/Application Support/com.apple.TCC/TCC.db"
now=$(date +%s)
for client in /usr/libexec/sshd-keygen-wrapper /bin/bash; do
  for service in kTCCServiceAccessibility kTCCServicePostEvent; do
    as_root sqlite3 "$db" "INSERT OR REPLACE INTO access
      (service, client, client_type, auth_value, auth_reason, auth_version, flags, last_modified)
      VALUES ('$service', '$client', 1, 2, 4, 1, 0, $now);"
  done
done
# `cargo xtask picture` takes a picture of the app's window with
# `screencapture`, which macOS allows only to a process that may record
# the screen.
for client in /usr/libexec/sshd-keygen-wrapper /bin/bash; do
  as_root sqlite3 "$db" "INSERT OR REPLACE INTO access
    (service, client, client_type, auth_value, auth_reason, auth_version, flags, last_modified)
    VALUES ('kTCCServiceScreenCapture', '$client', 1, 2, 4, 1, 0, $now);"
done
as_root sqlite3 "$db" "SELECT service, client, auth_value FROM access WHERE service IN ('kTCCServiceAccessibility','kTCCServicePostEvent','kTCCServiceScreenCapture');"

touch "$HOME/$ready_mark"
step "Ready"
df -h /System/Volumes/Data | tail -1 | awk '{print "VM disk: " $3 " used, " $4 " free"}'
