#!/usr/bin/env bash
# Measures a NatiDB release build on macOS: time to the first window and the physical footprint
# (the metric Activity Monitor shows as "Memory") of the app plus the WebKit processes it spawned.
#
# Usage: scripts/measure.sh [path/to/natidb] [settle-seconds]
# Needs a display. Reading the window count needs Accessibility permission for your terminal;
# without it the startup time prints "n/a" and the memory numbers still work.
set -euo pipefail

BIN="${1:-target/release/natidb}"
SETTLE="${2:-8}"

if [[ ! -x "$BIN" ]]; then
  echo "binary not found: $BIN (build it with: pnpm tauri build --no-bundle)" >&2
  exit 1
fi

# Footprint of one pid in MB (footprint prints KB, MB or GB).
footprint_mb() {
  footprint "$1" 2>/dev/null | awk '/Footprint:/ && !done {
    v = $2; u = $3
    if (u == "KB") v /= 1024; else if (u == "GB") v *= 1024
    printf "%.1f", v; done = 1 }'
}

webkit_pids() { pgrep -f 'com\.apple\.WebKit\.' 2>/dev/null | sort -u || true; }

before="$(webkit_pids)"
start_ns="$(python3 -c 'import time; print(time.monotonic_ns())')"
"$BIN" >/dev/null 2>&1 &
pid=$!
trap 'kill "$pid" 2>/dev/null || true' EXIT

# Time to first window: poll the window count of the process.
first_window="n/a"
for _ in $(seq 1 200); do
  count="$(osascript -e "tell application \"System Events\" to count windows of (first process whose unix id is $pid)" 2>/dev/null || echo 0)"
  if [[ "$count" =~ ^[0-9]+$ && "$count" -ge 1 ]]; then
    now_ns="$(python3 -c 'import time; print(time.monotonic_ns())')"
    first_window="$(( (now_ns - start_ns) / 1000000 )) ms"
    break
  fi
  sleep 0.05
done

sleep "$SETTLE"

app_mb="$(footprint_mb "$pid")"
total="$app_mb"
echo "natidb  (pid $pid): ${app_mb} MB"
after="$(webkit_pids)"
web_total=0
for w in $(comm -13 <(echo "$before") <(echo "$after")); do
  mb="$(footprint_mb "$w")"
  [[ -z "$mb" ]] && continue
  name="$(ps -o comm= -p "$w" | xargs basename)"
  echo "  $name (pid $w): ${mb} MB"
  web_total="$(awk "BEGIN { print $web_total + $mb }")"
done
total="$(awk "BEGIN { printf \"%.1f\", $app_mb + $web_total }")"

echo "---"
echo "time to first window: $first_window"
echo "rust process:         ${app_mb} MB"
echo "webkit processes:     ${web_total} MB"
echo "total footprint:      ${total} MB"
