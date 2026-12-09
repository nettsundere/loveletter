#!/bin/bash
# Runs inside the Linux container, from `cargo xtask linux <file>::<test>`:
# single tests of blackbox UI scenarios, alone, with nothing around them.
# The build is the plain one in the build volume (`target-linux/debug`),
# which stays between runs, so a second try compiles only what changed.
# Nothing is measured: no coverage profile, no slice, no second run.
# The caller starts this script inside a session bus (`dbus-run-session`),
# where the app and the driver meet in one AT-SPI registry.
# Arguments: how many times to run, then each test as <file>::<test>.
set -u
cd "$(dirname "$0")/../.." || exit 70
. tools/one-test-runs.sh

platform=linux
report=target/coverage

# The scenario files to build: each one once.
files=()
for name in "${@:2}"; do
  file="${name%%::*}"
  case " ${files[*]-} " in
    *" $file "*) ;;
    *) files+=("$file") ;;
  esac
done
built=()
for file in "${files[@]}"; do
  built+=(--test "$file")
done

# The app, the CLI that every scenario checks it against, the reader that
# the CLI starts, and the programs of the scenario files named.
started=$(date +%s)
cargo build -p loveletter-ui-gtk -p loveletter-cli -p loveletter-ocr --bins &&
  cargo test -p loveletter-ui-blackbox --features ui "${built[@]}" --no-run
status=$?
echo "--- the build took $(($(date +%s) - started)) s"
if [ "$status" -ne 0 ]; then
  echo "--- the programs did not build (the errors are above), so no test ran"
  exit "$status"
fi

# Each run has an Xvfb display and a window manager of its own, as a
# scenario of a whole run has: a window manager makes the focus real, and
# tools/linux/openbox-rc.xml binds no key of its own. `$0` of the inner
# shell is that file, and `"$@"` is the test's command. The limit of a
# scenario ends a test that hangs (tools/one-test-runs.sh).
run_test() {
  xvfb-run -n 99 bash -c \
    'd=$(mktemp -d); export XDG_CACHE_HOME="$d"; openbox --config-file "$0" & sleep 1; "$@"; s=$?; rm -rf "$d"; exit $s' \
    tools/linux/openbox-rc.xml \
    cargo test -p loveletter-ui-blackbox --features ui --test "$1" -- \
    "$2" --exact --test-threads=1 --nocapture
}

one_test_runs "$@"
