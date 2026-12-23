#!/usr/bin/env bash
# Opens the app bundle, captures it with the system's traffic lights over
# the title bar, double clicks the bar (zoom), again after the green button
# zoomed the window, and closes it with the red light. Clicking needs
# Accessibility access for the shell. Captures go to OUT.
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

# cliclick quits as soon as it posts its last event, the release, and the
# system then loses it now and then (12 times in 200, never in 200 with the
# wait): the button stays down and no app sees a second click.
double_click() { cliclick "dc:$1,$2" w:300; sleep 1.7; }

before=$(bounds) || before=
[ -n "$before" ] || fail "no Accessibility access: the bar and the red light cannot be clicked"
echo "window (x,y,w,h): $before"
IFS=, read -r x y w h <<<"$before"

double_click $((x + w / 2)) $((y + 14))
zoomed=$(bounds)
echo "after a double click on the bar: $zoomed"
[ "$zoomed" != "$before" ] || fail "a double click on the title bar did not zoom"
screencapture -x "$out/zoomed.png"

osascript -e "tell application \"System Events\" to tell (first process whose unix id is $pid) to perform action \"AXZoomWindow\" of (first button of window 1 whose subrole is \"AXFullScreenButton\")" >/dev/null
sleep 1
system=$(bounds)
echo "after a zoom by the green button: $system"
[ "$system" != "$zoomed" ] || fail "the green button did not zoom"
double_click $((x + w / 2)) $((y + 14))
again=$(bounds)
echo "after another double click on the bar: $again"
[ "$again" != "$system" ] || fail "a double click on the title bar did nothing after a zoom by the system"

osascript -e "tell application \"System Events\" to tell (first process whose unix id is $pid) to click (first button of window 1 whose subrole is \"AXCloseButton\")"
for _ in $(seq 50); do
    kill -0 "$pid" 2>/dev/null || { echo "closed by the red light"; exit 0; }
    sleep 0.1
done
fail "the red light left the app running"
