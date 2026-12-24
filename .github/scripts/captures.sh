#!/bin/sh
# Draws the pictures of the README again, from the made-up drive in
# .github/assets/demo-drive.txt. Needs ffmpeg with libwebp.
#   cargo build --release -p fatshame --features shot
#   .github/scripts/captures.sh target/release/fatshame
set -eu
bin=$(realpath "$1")
cd "$(dirname "$0")/../assets"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

shot() {
    "$bin" --lang en --size 1280x800 --tree demo-drive.txt \
        --drives 'C:|C:|Windows|953|259;D:|D:|Media|1863|402;E:|E:|Backup|466|91' "$@"
}

still() {
    shot --theme "$1" --ppp 2 --wait 4 --shot "$work/$1.png"
    ffmpeg -v error -y -i "$work/$1.png" -c:v libwebp -q:v 90 "theme-$2.webp"
}

# The scene ends where it began. It plays twice and the second time is kept,
# so the folders it leaves open in the list are open on its first frame too.
scene='move:230,97:0.75; wait:0.1; click; wait:0.75;
    move:470,97:0.55; wait:0.1; click; wait:0.55;
    move:330,300:0.5; wait:1.6;
    move:58,64:0.6; wait:0.1; click; wait:0.6;
    move:560,774:0.7; wait:0.1; click; wait:1.3; click; wait:0.2;
    move:700,22:0.7; wait:0.5'

still base dark &
still og og &
shot --theme base --ppp 1.25 --shot "$work/end.png" --frames "$work/f" --play "move:700,22:0.1; $scene; $scene"
all=$(ls "$work/f" | wc -l)
ffmpeg -v error -y -framerate 50 -start_number $((all - (all - 5) / 2 + 1)) -i "$work/f/%04d.png" \
    -c:v libwebp_anim -lossless 1 -compression_level 4 -loop 0 demo.webp
wait
ls -l ./*.webp
