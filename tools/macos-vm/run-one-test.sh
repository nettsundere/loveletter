#!/bin/bash
# Runs inside the macOS VM, from `cargo xtask ui-macos <file>::<test>`:
# single tests of blackbox UI scenarios, alone, with nothing around them.
# The Mac built the programs, plainly, and put them into the shared tree
# (the folder macos-programs); the VM only runs them. Nothing is measured:
# no coverage profile, no slice, no second run, no build in the VM.
# Arguments: the shared tree, how many times to run, then each test as
# <file>::<test>.
set -u
share="$1"
shift

export PATH="/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"
export RUST_BACKTRACE=1

# The app shows its window in the desktop session of this account, and the
# login comes a little after SSH answers (see run-ui.sh).
for _ in $(seq 60); do
  console_owner=$(stat -f %Su /dev/console)
  [ "$console_owner" = "$(id -un)" ] && break
  sleep 1
done
if [ "$console_owner" != "$(id -un)" ]; then
  echo "ui-macos: nobody is logged in on the VM's desktop (the console belongs to $console_owner, not to $(id -un)), so no app can show a window there. Start the VM again; if the login still does not come, run cargo xtask ui-macos --setup." >&2
  exit 71
fi

# The programs run from the VM's own disk. The copy keeps the times of the
# files, so a second try copies only the programs that the Mac built again.
programs="$HOME/loveletter-one-test"
mkdir -p "$programs/tools/macos-vm"
rsync -a --delete "$share/macos-programs/" "$programs/bin/" || exit 70
rsync -a "$share/tools/one-test-runs.sh" "$programs/tools/" || exit 70
rsync -a "$share/tools/macos-vm/read-on-host.sh" "$programs/tools/macos-vm/" || exit 70
cd "$programs" || exit 70
. tools/one-test-runs.sh

platform=macos
# Where a whole run keeps the records of failed scenarios; the Mac fetches
# what it finds there. The records of an earlier run go first.
report="$HOME/loveletter/target/coverage"
rm -rf "$report/failed" "$report/came-and-went"

# The Mac lends its text recogniser over this SSH session (see
# xtask/src/host_reader.rs): a macOS 27 guest cannot run the accurate one.
if [ -n "${LOVELETTER_READER_PORT:-}" ]; then
  export LOVELETTER_OCR="$programs/tools/macos-vm/read-on-host.sh"
fi
# The app is beside the programs of the scenarios, not above them, where a
# build by cargo would put it.
export LOVELETTER_UI_BIN="$programs/bin/loveletter-macos"
# As in a whole run: the scenarios that need the app to be the session's
# active application run here, and a test that fails prints what the driver
# could see of the app.
export LOVELETTER_UI_VM=1
export LOVELETTER_UI_TREE="${LOVELETTER_UI_TREE:-1}"

run_test() {
  "$programs/bin/$1" "$2" --exact --test-threads=1 --nocapture
}

one_test_runs "$@"
status=$?
# An app that a failed test could not quit would hold this SSH session open.
pkill -x loveletter-macos 2>/dev/null
exit $status
