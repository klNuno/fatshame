#!/bin/sh
# Packs a built binary with its menu entry, icon and installer.
#   ./pack.sh path/to/fatshame out/dir
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$here/../..
name=fatshame-linux-x86_64
dir=$(mktemp -d)/$name
mkdir -p "$dir"
install -m755 "$1" "$dir/fatshame"
install -m755 "$here/install.sh" "$dir/install.sh"
install -m644 "$here/fatshame.desktop" "$root/LICENSE-MIT" "$root/LICENSE-APACHE" "$dir"
install -m644 "$root/crates/app/assets/icon-256.png" "$dir/fatshame.png"
install -m644 "$root/crates/app/assets/fonts/OFL.txt" "$dir/LICENSE-Inter-OFL"
tar -C "$(dirname "$dir")" --owner=0 --group=0 -czf "$2/$name.tar.gz" "$name"
