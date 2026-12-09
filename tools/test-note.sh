#!/bin/sh
# Cargo runs every program that it builds for this Mac through this script
# (`runner` in .cargo/config.toml): the tests, and `cargo run`. The script
# leaves a note while the `cargo` that started the program runs, beside the
# notes of the xtask gates (xtask/src/heavy_runs.rs). So a gate that starts
# later names this run among the others. When another heavy run is already
# going, the first program of this cargo says so, as a gate does. Plain
# `cargo test` runs beside a coverage run held the Mac at a load of 218 on 10
# cores, and nothing said that either was there (2026-11-22, item 372).
# Then the script runs the program itself, in its place (`exec`).
folder="${TMPDIR:-/tmp}"
folder="${folder%/}/loveletter-heavy-runs"
cargo_pid=$PPID
note="$folder/$cargo_pid.txt"
case "$(basename "$1")" in
  xtask) exec "$@" ;;
esac
if [ ! -e "$note" ]; then
  mkdir -p "$folder" 2>/dev/null
  # This run's own callers: a gate that runs cargo is not another run.
  callers=" "
  p=$cargo_pid
  while [ -n "$p" ] && [ "$p" -gt 1 ] 2>/dev/null; do
    callers="$callers$p "
    p=$(ps -o ppid= -p "$p" 2>/dev/null | tr -d ' ')
  done
  # A cargo that a gate runs is part of that gate, which has its note.
  for pid in $callers; do
    [ "$pid" = "$cargo_pid" ] && continue
    [ -e "$folder/$pid.txt" ] && exec "$@"
  done
  others=""
  for file in "$folder"/*.txt; do
    [ -e "$file" ] || continue
    pid=$(basename "$file" .txt)
    case "$callers" in *" $pid "*) continue ;; esac
    if kill -0 "$pid" 2>/dev/null; then
      others="$others${others:+, }\`$(head -n 1 "$file")\`"
    fi
  done
  # The CLI's test program with no test named is the whole CLI suite, a
  # quarter of an hour on every core. Started by hand, it takes no turn
  # among the other runs of it and leaves no record for the merge.
  whole=no
  case "$(basename "$1")" in
    cli-*)
      whole=yes
      first=yes
      for word in "$@"; do
        # The first word is the program; a word after it that is no flag
        # names tests.
        if [ "$first" = yes ]; then first=no; continue; fi
        case "$word" in -*) ;; *) whole=no ;; esac
      done ;;
  esac
  if [ "$whole" = yes ]; then
    echo "--- this is the whole CLI suite. \`cargo xtask suite\` runs it in its turn, one run at a time on this machine, and records that it passed, so that the merge does not run it again" >&2
  fi
  checkout=$(cd "$(dirname "$0")/.." 2>/dev/null && pwd)
  echo "cargo test or run in $(basename "${checkout:-$PWD}")" > "$note" 2>/dev/null
  if [ -n "$others" ]; then
    load=$(sysctl -n vm.loadavg 2>/dev/null | awk '{print int($2)}')
    cores=$(sysctl -n hw.ncpu 2>/dev/null)
    echo "--- this machine: a load of ${load:-?} on ${cores:-?} cores; also running: $others. Waits may run out for lack of a core; a test that fails may pass when it runs alone" >&2
  fi
fi
exec "$@"
