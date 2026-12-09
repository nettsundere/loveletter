#!/bin/bash
# loveletter-ocr's stand-in inside the macOS VM, named by LOVELETTER_OCR when
# `cargo xtask ui-macos` lends the Mac's recogniser (see
# xtask/src/host_reader.rs): a macOS 27 guest cannot run Apple Vision's
# accurate recogniser, so the picture goes to the Mac over the run's SSH
# session and the Mac's reading comes back. Same arguments, output and exit
# status as loveletter-ocr, one or many pictures.
set -u
pictures=()
languages=""
while [ $# -gt 0 ]; do
  case "$1" in
    --languages) languages="${2:-}"; shift 2 ;;
    # The Mac's reader keeps its own watchdog.
    --timeout) shift 2 ;;
    *) pictures+=("$1"); shift ;;
  esac
done
port="${LOVELETTER_READER_PORT:-7787}"
# One picture per connection, each reply written as soon as it comes, so
# the caller sees the reading move as it does with loveletter-ocr itself.
for picture in "${pictures[@]}"; do
  if [ ! -r "$picture" ]; then
    echo "the file could not be read" >&2
    exit 1
  fi
  if ! exec 3<>"/dev/tcp/127.0.0.1/$port"; then
    echo "the Mac's text recogniser did not answer on the VM's port $port; run the suite with \`cargo xtask ui-macos\`, which lends it" >&2
    exit 1
  fi
  { printf '%s\n%s\n' "$languages" "$(stat -f %z "$picture")"; cat "$picture"; } >&3
  IFS= read -r status <&3
  if [ "$status" != 0 ]; then
    reason="$(cat <&3)"
    [ -n "$reason" ] || reason="the Mac's text recogniser closed without a reply"
    echo "$reason" >&2
    # The Mac's own watchdog ended the reading, or its locked screen kept
    # the reading from starting, and the reader stated why on a line of its
    # own: end the same way.
    case "$reason" in *'{"state":"stopped"'*) exit 3 ;; esac
    exit 1
  fi
  cat <&3
  exec 3<&-
done
exit 0
