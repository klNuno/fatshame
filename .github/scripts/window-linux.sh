#!/usr/bin/env bash
# Drives the real window on an X server with a window manager: caption
# buttons, title bar drag and double click, edge resize, close. Captures go
# to OUT. Needs Xvfb, openbox, xdotool, xprop, ImageMagick and libxkbcommon-x11.
#   window-linux.sh path/to/fatshame OUT
set -euo pipefail
app=$1
out=$2
mkdir -p "$out"
export DISPLAY=:99
Xvfb :99 -screen 0 1600x1000x24 &
sleep 2
openbox &
sleep 2

"$app" --demo 300000 --lang en &
pid=$!
wid=$(timeout 30 xdotool search --sync --onlyvisible --name '^fatshame$' | head -1) || true
[ -n "$wid" ] || { echo "FAIL: no window"; exit 1; }
sleep 3

fail() { echo "FAIL: $*"; import -window root "$out/failed.png" || true; exit 1; }
shot() { import -window root "$out/$1.png"; }
geo() { eval "$(xdotool getwindowgeometry --shell "$wid")"; }
maximized() { xprop -id "$wid" _NET_WM_STATE | grep -q _NET_WM_STATE_MAXIMIZED_VERT; }
# Caption buttons of the base theme, from the window's right edge: close,
# maximize, minimize, 46 px each over the bar's 44 px.
button() {
    geo
    case $1 in
        close) echo $((X + WIDTH - 23)) $((Y + 22)) ;;
        maximize) echo $((X + WIDTH - 69)) $((Y + 22)) ;;
        minimize) echo $((X + WIDTH - 115)) $((Y + 22)) ;;
    esac
}
# A free place on the title bar: left of the gear, which the tabs leave clear.
bar() { geo; echo $((X + WIDTH - 138 - 58)) $((Y + 22)); }
click() { xdotool mousemove "$1" "$2" sleep 0.3 click 1; sleep 1.5; }
drag() {
    local x=$1 y=$2 dx=$3 dy=$4
    xdotool mousemove "$x" "$y" sleep 0.2 mousedown 1 sleep 0.3
    for i in 1 2 3 4 5 6 7 8 9 10; do
        xdotool mousemove $((x + dx * i / 10)) $((y + dy * i / 10)) sleep 0.05
    done
    xdotool sleep 0.3 mouseup 1
    sleep 1.5
}

shot start
geo
echo "window ${WIDTH}x${HEIGHT} at $X,$Y"

xdotool mousemove $(button maximize)
sleep 1
shot hover-maximize
xdotool mousemove $(button close)
sleep 1
shot hover-close

click $(button maximize)
maximized || fail "the maximize button did not maximize"
geo
echo "maximized: ${WIDTH}x${HEIGHT}"
shot maximized
click $(button maximize)
maximized && fail "the restore button did not restore"
echo "restored"

geo
x0=$X y0=$Y
drag $(bar) 120 80
geo
[ $((X - x0)) -ge 100 ] && [ $((Y - y0)) -ge 60 ] || fail "the title bar drag moved the window from $x0,$y0 to $X,$Y"
echo "dragged: $x0,$y0 -> $X,$Y"

xdotool mousemove $(bar) click --repeat 2 --delay 120 1
sleep 1.5
maximized || fail "a double click on the title bar did not maximize"
echo "double click maximized"
geo
xdotool mousemove $(bar) click --repeat 2 --delay 120 1
sleep 1.5
maximized && fail "a second double click did not restore"

geo
w0=$WIDTH h0=$HEIGHT
drag $((X + WIDTH - 2)) $((Y + HEIGHT - 2)) -150 -100
geo
[ $((w0 - WIDTH)) -ge 120 ] && [ $((h0 - HEIGHT)) -ge 80 ] || fail "the corner drag resized ${w0}x${h0} to ${WIDTH}x${HEIGHT}"
echo "resized: ${w0}x${h0} -> ${WIDTH}x${HEIGHT}"
shot resized

click $(button minimize)
xprop -id "$wid" _NET_WM_STATE | grep -q _NET_WM_STATE_HIDDEN || fail "the minimize button did not minimize"
echo "minimized"
xdotool windowactivate --sync "$wid"
sleep 1.5

click $(button close)
for _ in $(seq 50); do
    kill -0 "$pid" 2>/dev/null || { echo "closed"; exit 0; }
    sleep 0.1
done
fail "the close button left the app running"
