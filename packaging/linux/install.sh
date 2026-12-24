#!/bin/sh
# Installs fatshame for the current user: the binary in ~/.local/bin, a menu
# entry and its icon. `sudo env PREFIX=/usr/local ./install.sh` installs it for
# every user instead.
#   ./install.sh [path/to/fatshame]
set -eu
here=$(cd "$(dirname "$0")" && pwd)
# Beside this script in a release archive, else in the repository.
if [ -f "$here/fatshame.png" ]; then
    bin=${1:-$here/fatshame}
    icon=$here/fatshame.png
else
    bin=${1:-$here/../../target/release/fatshame}
    icon=$here/../../crates/app/assets/icon-256.png
fi
prefix=${PREFIX:-$HOME/.local}
install -Dm755 "$bin" "$prefix/bin/fatshame"
install -Dm644 "$here/fatshame.desktop" "$prefix/share/applications/fatshame.desktop"
install -Dm644 "$icon" "$prefix/share/icons/hicolor/256x256/apps/fatshame.png"
command -v update-desktop-database >/dev/null && update-desktop-database "$prefix/share/applications" || true
echo "installed in $prefix"
