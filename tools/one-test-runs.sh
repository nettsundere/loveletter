# The runs of single tests of blackbox UI scenarios, for the Linux container
# and the macOS VM: `cargo xtask linux <file>::<test>` and `cargo xtask
# ui-macos <file>::<test>` (see xtask/src/one_test.rs). The Windows VM does
# the same in tools/windows-vm/run-ui.ps1.
#
# tools/linux/run-one-test.sh and tools/macos-vm/run-one-test.sh read this
# file with `.`. Each one sets, before it calls `one_test_runs`:
#   platform  the name of the platform in a record (`linux`, `macos`);
#   report    the folder that holds the records of failed scenarios;
#   run_test  a function that runs one test: `run_test <file> <test>`.
#
# A run prints the test's output as it comes: the harness's lines, the
# driver's steps and what the app writes to its standard error.
#
# A test that hangs would hold the container or the VM until someone ended
# the run by hand. So each test has the clock of a scenario in a whole run
# (xtask/src/running_scenarios.rs): a line a minute while it runs, and at
# the limit an end of it with everything that it started, the app among
# them. The words and the number are the ones of that file, and a test there
# checks that they are.

# How long one test may run, in seconds: the limit of a scenario in a whole
# run, or what the person set.
usual=900
limit="${LOVELETTER_UI_SCENARIO_LIMIT_SECS:-}"
limit="${limit// /}"
case "$limit" in
  '' | *[!0-9]* | 0) limit=$usual ;;
  *) [ "$limit" -ne "$usual" ] && echo "ui: a scenario may run for $limit s in this run, not $usual s (LOVELETTER_UI_SCENARIO_LIMIT_SECS is set)" ;;
esac
# How often a test that still runs says so, in seconds.
still_every="${still_every:-60}"

# Run one test with its clock: its output as it comes and into the output's
# file. The test runs in a process group of its own, so that the limit ends
# it with everything that it started. Sets `ran` to the seconds that it ran,
# and `ended_at_the_limit` to yes when the limit ended it. Returns the
# test's status. Arguments: the file, the test, the output's file.
run_with_a_clock() {
  local file="$1" test="$2" out="$3" pid started said=0 minutes
  ended_at_the_limit=no
  set -m
  (
    run_test "$file" "$test" </dev/null 2>&1 | tee "$out"
    exit "${PIPESTATUS[0]}"
  ) &
  pid=$!
  set +m
  started=$(date +%s)
  ran=0
  while kill -0 "$pid" 2>/dev/null; do
    sleep 1
    ran=$(($(date +%s) - started))
    if [ "$ran" -ge "$limit" ]; then
      ended_at_the_limit=yes
      kill -KILL -- -"$pid" 2>/dev/null
      break
    fi
    if [ $((ran / still_every)) -gt "$said" ]; then
      said=$((ran / still_every))
      minutes=$((ran / 60))
      echo "ui: still running: $file, $minutes min, in the test $test"
    fi
  done
  wait "$pid" 2>/dev/null
  local status=$?
  if [ "$ended_at_the_limit" = no ]; then
    ran=$(($(date +%s) - started))
  fi
  return "$status"
}

# Keep the run that failed as the record of its scenario, in the place
# where a whole run keeps one (xtask/src/scenario_records.rs): what the
# test printed, and a few words on the run.
# Arguments: the file, the test, the output's file, the run, the runs, and
# for a test that the limit ended, what stands for the step that failed.
keep_the_failed_run() {
  local file="$1" test="$2" out="$3" run="$4" times="$5" at="${6:-}"
  local record="$report/failed/$platform/$file"
  rm -rf "$record" "$report/came-and-went/$platform/$file"
  if ! mkdir -p "$record" || ! cat "$out" >"$record/output.txt"; then
    echo "ui: the run of $file that failed could not be kept"
    return
  fi
  # The line that names where the test stopped, as the whole runs find it.
  if [ -z "$at" ]; then
    at=$(grep -m 1 -E '^\[[A-Za-z0-9_]+\] step ' "$out" | cut -c 1-300)
  fi
  {
    echo "scenario: $file"
    echo "platform: $platform"
    echo "failed: $(date -u '+%Y-%m-%d %H:%M') UTC"
    echo "at: ${at:-the output named no step}"
    echo "test: $test, run alone (run $run of $times)"
  } >"$record/about.txt"
  echo "ui: the run of $file that failed is kept in target/coverage/failed/$platform/$file/"
}

# Run each test named, `times` times in a row, and stop at the first run
# that fails. Arguments: how many times, then each test as <file>::<test>.
one_test_runs() {
  local times="$1"
  shift
  local run name file test out status at
  for run in $(seq "$times"); do
    for name in "$@"; do
      file="${name%%::*}"
      test="${name#*::}"
      if [ "$times" -gt 1 ]; then
        echo "--- run $run of $times: $name"
      fi
      out=$(mktemp)
      run_with_a_clock "$file" "$test" "$out"
      status=$?
      at=
      if [ "$ended_at_the_limit" = yes ]; then
        status=124
        echo "ui: the scenario $file ran for $ran s and was ended at the limit of $limit s while it ran the test $test."
        at="ended at the limit of $limit s in the test $test"
      fi
      # A test that is compiled for another system is not in the program:
      # the harness then runs nothing and reports success.
      if [ "$status" -eq 0 ] && ! grep -q '^running 1 test' "$out"; then
        rm -f "$out"
        echo "--- $name ran no test: the program of $file holds no test called $test on this system. The test may be compiled for another one; look at the cfg lines above it"
        return 1
      fi
      if [ "$status" -ne 0 ]; then
        keep_the_failed_run "$file" "$test" "$out" "$run" "$times" "$at"
        rm -f "$out"
        if [ "$times" -gt 1 ]; then
          echo "--- $name failed in run $run of $times, after $ran s; the runs stopped there"
        else
          echo "--- $name failed after $ran s"
        fi
        return 1
      fi
      rm -f "$out"
      if [ "$times" -eq 1 ]; then
        echo "--- $name passed in $ran s"
      fi
    done
  done
  if [ "$times" -gt 1 ]; then
    echo "--- $times runs in a row passed: $*"
  fi
  return 0
}
