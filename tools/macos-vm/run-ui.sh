#!/bin/bash
# Runs inside the macOS VM (see `cargo xtask ui-macos`): copy the shared
# tree onto the VM's own disk, build instrumented, run the blackbox UI suite
# one scenario at a time with a coverage slice for each, and prune the build
# folder. The shared tree is the copy that the Mac took at the start of the
# run, so no edit made on the Mac meanwhile reaches it. Arguments: the
# shared tree, then scenario files to run (`launch_and_quit editor`); every
# one when none are given.
set -u
share="$1"
shift

export PATH="$HOME/.cargo/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"
export CARGO_TARGET_DIR="$HOME/target"
export CARGO_INCREMENTAL=0
export CARGO_TERM_COLOR=never
export RUST_BACKTRACE=1
# The Mac lends its text recogniser over this SSH session (see
# xtask/src/host_reader.rs): a macOS 27 guest cannot run the accurate one.
if [ -n "${LOVELETTER_READER_PORT:-}" ]; then
  export LOVELETTER_OCR="$HOME/loveletter/tools/macos-vm/read-on-host.sh"
fi

# The app shows its window in the desktop session of this account. When
# nobody is logged in there, every scenario waits out its timeout for a
# window that cannot come, and the run takes hours to say so. The login
# comes a little after SSH answers, so the check waits a minute for it.
for _ in $(seq 60); do
  console_owner=$(stat -f %Su /dev/console)
  [ "$console_owner" = "$(id -un)" ] && break
  sleep 1
done
if [ "$console_owner" != "$(id -un)" ]; then
  echo "ui-macos: nobody is logged in on the VM's desktop (the console belongs to $console_owner, not to $(id -un)), so no app can show a window there. Start the VM again; if the login still does not come, run cargo xtask ui-macos --setup." >&2
  exit 71
fi

# The VM's own copy, not the share, is what cargo builds: the build reads
# the VM's disk, and the build folder stays on it. The copy keeps the times
# of the files in the share, so cargo builds again only what changed.
# `target/` is left out of the copy and kept: `cargo xtask` builds xtask in
# `target/xtask` there.
mkdir -p "$HOME/loveletter"
# A copy made before the worktrees were excluded still holds them: 12 GB the VM cannot spare.
rm -rf "$HOME/loveletter/.claude"
rsync -a --delete --exclude /target --exclude /.git --exclude '*.profraw' \
  --exclude /coverage --exclude /.claude "$share/" "$HOME/loveletter/" || exit 70
cd "$HOME/loveletter" || exit 70

# The VM's disk is fixed at 60 GB, and macOS takes 26 GB of it. Every gate
# prunes the build folder before it builds and refuses to start below a
# floor of free space. The Mac's floor of 15 GB also keeps room for its text
# recogniser; the VM borrows the Mac's. Here a cold build of the suite takes
# 6.5 GB (measured 2026-11-07), so 10 GB covers a run with its build. A floor
# set on the Mac (LOVELETTER_DISK_FLOOR_GB) reaches the VM and wins.
export LOVELETTER_DISK_FLOOR_GB="${LOVELETTER_DISK_FLOOR_GB:-10}"
# Scenarios that need the app to be the session's active application (the Edit
# menu's own items, which act on the key window) run here and are skipped on a
# Mac whose session belongs to another app.
export LOVELETTER_UI_VM=1
# A scenario that fails prints what the driver could see of the app, as in
# the Windows VM and the Linux container.
export LOVELETTER_UI_TREE="${LOVELETTER_UI_TREE:-1}"
# Each toolchain that rust-toolchain.toml named once stays installed, about
# 0.7 GB each, so the ones the tree no longer names are removed.
pinned=$(sed -n 's/^channel *= *"\(.*\)"/\1/p' rust-toolchain.toml)
if [ -n "$pinned" ]; then
  rustup default "$pinned" >/dev/null 2>&1
  for toolchain in $(rustup toolchain list | awk '{print $1}'); do
    case "$toolchain" in
      "$pinned" | "$pinned"-*) ;;
      *) rustup toolchain uninstall "$toolchain" >/dev/null 2>&1 &&
        echo "removed the Rust toolchain $toolchain, which the tree no longer names" ;;
    esac
  done
fi

# The suite runs instrumented (cargo-llvm-cov's environment, its own
# target subdirectory) and leaves one coverage slice per scenario in
# ~/coverage-slices for the Mac to fetch; a VM set up before coverage came
# gets cargo-llvm-cov here, once.
if ! command -v cargo-llvm-cov >/dev/null 2>&1; then
  echo "installing cargo-llvm-cov (once)"
  cargo install cargo-llvm-cov --locked --quiet || exit 70
fi
rm -rf "$HOME/coverage-slices"
# A scenario that fails keeps its run in target/coverage/ (see
# xtask/src/scenario_records.rs), and the Mac fetches what it finds there.
# The copy of the tree keeps `target/`, so the records of an earlier run go
# first.
rm -rf target/coverage/failed target/coverage/came-and-went
# Cargo runs one test binary at a time; one thread each makes every
# scenario wait for the one before it. Step times (`LOVELETTER_UI_TIMES`)
# are printed by passing scenarios too.
cargo xtask test --layer ui --host --no-report \
  --slices-into "$HOME/coverage-slices" "$@"
status=$?
# An app a failed scenario could not quit would hold this SSH session open.
pkill -x loveletter-macos 2>/dev/null
# The gate left prunes in the background, and the VM stops them when it
# shuts down, so the last prune waits for them first.
cargo xtask prune --after-background
df -h /System/Volumes/Data | tail -1 | awk '{print "VM disk: " $3 " used, " $4 " free"}'
exit $status
