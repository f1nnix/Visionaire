#!/bin/sh
# Runs the program by itself, each part of the scenario in a process and a
# folder of its own, several at the same time.
#   macos/test.sh [part …]      all parts when none is named
#   macos/test.sh perf          only numbers, one after another; build with -c release first
# VERBOSE=1 shows what passed too, JOBS says how many run at once.
cd "$(dirname "$0")" || exit 1
base=${VISIONAIRE_TMP:-$(mktemp -d)}
mkdir -p "$base"
if [ "${1:-}" = --one ]; then
  tmp="$base/$2"
  rm -rf "$tmp"
  mkdir -p "$tmp"
  export VISIONAIRE_SUPPORT="$tmp/support" VISIONAIRE_FOLDER="$tmp/folder" VISIONAIRE_SHOTS="$base/shots"
  export VISIONAIRE_REPORT="$tmp/report.txt" VISIONAIRE_RUN="$2" VISIONAIRE_LANGUAGE="${VISIONAIRE_LANGUAGE:-en}"
  # AppleScript works only in a bundle.
  app=../target/Visionaire.app/Contents/MacOS/Visionaire
  [ "$2" = outside ] && [ -z "${VISIONAIRE_BIN:-}" ] && [ -x $app ] && VISIONAIRE_BIN=$app
  # This one is about what the second run finds.
  runs=1
  [ "$2" = again ] && runs="1 2"
  for run in $runs; do
    "${VISIONAIRE_BIN:-.build/debug/Visionaire}" >> "$tmp/out.txt" 2>&1 &
    pid=$!
    n=0
    while kill -0 $pid 2> /dev/null; do
      sleep 0.2
      n=$((n + 1))
      if [ $n -gt $((${LIMIT:-40} * 5)) ]; then
        sample $pid 1 -file "$tmp/sample.txt" > /dev/null 2>&1
        kill -9 $pid
        echo "TOOK TOO LONG" >> "$VISIONAIRE_REPORT"
        break
      fi
    done
    wait $pid 2> /dev/null
    code=$?
  done
  {
    if [ -n "${VERBOSE:-}" ]; then cat "$VISIONAIRE_REPORT"; else grep -vE '^  ok ' "$VISIONAIRE_REPORT" | tr '\n' '\r' | sed 's/\r  \([0-9]* ms\)\rALL OK\r/ \1, ok\r/' | tr '\r' '\n'; fi
    grep -E "Fatal|fatal|panicked|overflow|Assertion|NSException|unrecognized|Unable to simultaneously" "$tmp/out.txt" | head -5
  } > "$tmp/said.txt"
  cat "$tmp/said.txt"
  exit $code
fi
if [ $# -eq 0 ]; then
  Bundle/test.sh
  set -- $(sed -n '/static let parts/,/^    \]/p' Sources/Visionaire/Scenario.swift | grep -oE '\("[a-z]+"' | tr -d '("')
fi
export VISIONAIRE_TMP="$base"
if [ "$1" = perf ]; then
  export VISIONAIRE_BIN="${VISIONAIRE_BIN:-.build/release/Visionaire}" JOBS=1
  set -- perf-small perf-code perf-big perf-line perf-words
fi
printf '%s\n' "$@" | xargs -P "${JOBS:-5}" -n 1 ./test.sh --one
code=$?
echo "in $base"
exit $code
