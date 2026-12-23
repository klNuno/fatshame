#!/bin/sh
# Wraps a built binary in fatshame.app, run on macOS (sips, iconutil and
# codesign). The signature names nobody: it only seals the bundle, which
# macOS calls damaged without it once downloaded.
#   ./bundle.sh path/to/fatshame out/dir
set -eu
here=$(cd "$(dirname "$0")" && pwd)
bin=$1
out=$2
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$here/../../Cargo.toml" | head -1)
app="$out/fatshame.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$bin" "$app/Contents/MacOS/fatshame"
sed "s/@VERSION@/$version/g" "$here/Info.plist" > "$app/Contents/Info.plist"
iconset=$(mktemp -d)/fatshame.iconset
mkdir -p "$iconset"
png="$here/../../crates/app/assets/icon-256.png"
for size in 16 32 64 128 256; do
    sips -z "$size" "$size" "$png" --out "$iconset/icon_${size}x${size}.png" >/dev/null
done
for size in 16 32 64 128; do
    cp "$iconset/icon_$((size * 2))x$((size * 2)).png" "$iconset/icon_${size}x${size}@2x.png"
done
rm "$iconset/icon_64x64.png" "$iconset/icon_64x64@2x.png" 2>/dev/null || true
iconutil -c icns "$iconset" -o "$app/Contents/Resources/fatshame.icns"
cp "$here/../../LICENSE-MIT" "$here/../../LICENSE-APACHE" "$app/Contents/Resources/"
cp "$here/../../crates/app/assets/fonts/OFL.txt" "$app/Contents/Resources/LICENSE-Inter-OFL"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
echo "$app"
