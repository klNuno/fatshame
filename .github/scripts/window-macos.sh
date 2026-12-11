#!/usr/bin/env bash
# Opens the app bundle, captures it with the system's traffic lights over
# the title bar, double clicks the bar (zoom) and closes it with the red
# light. Moving and clicking need Accessibility access: without it, the
# script only captures. Captures go to OUT.
#   window-macos.sh path/to/fatshame.app OUT
set -euo pipefail
app=$1
out=$2
mkdir -p "$out"

open -n "$app" --args --demo 300000 --lang en
sleep 6
pid=$(pgrep -n -x fatshame)
osascript -e "tell application \"System Events\" to set frontmost of (first process whose unix id is $pid) to true" || true
sleep 1
screencapture -x "$out/start.png"

bounds() {
    osascript -e "tell application \"System Events\" to tell (first process whose unix id is $pid) to get {position, size} of window 1" 2>/dev/null | tr -d ' '
}
fail() { echo "FAIL: $*"; screencapture -x "$out/failed.png" || true; kill "$pid" 2>/dev/null || true; exit 1; }

before=$(bounds) || before=
if [ -z "$before" ]; then
    echo "no Accessibility access: captured only"
    kill "$pid"
    exit 0
fi
echo "window (x,y,w,h): $before"
IFS=, read -r x y w h <<<"$before"

cliclick "dc:$((x + w / 2)),$((y + 14))"
sleep 2
zoomed=$(bounds)
echo "after a double click on the bar: $zoomed"
[ "$zoomed" != "$before" ] || fail "a double click on the title bar did not zoom"
screencapture -x "$out/zoomed.png"

osascript -e "tell application \"System Events\" to tell (first process whose unix id is $pid) to click (first button of window 1 whose subrole is \"AXCloseButton\")"
for _ in $(seq 50); do
    kill -0 "$pid" 2>/dev/null || { echo "closed by the red light"; exit 0; }
    sleep 0.1
done
fail "the red light left the app running"
