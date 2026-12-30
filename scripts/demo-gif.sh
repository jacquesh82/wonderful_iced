#!/usr/bin/env bash
# Records examples/demo.rs as assets/demo.gif, on a virtual screen: nothing
# opens on the desktop, and the result is the same every time.
#
# Needs: Xvfb, xdotool, ffmpeg.
set -euo pipefail
cd "$(dirname "$0")/.."

W=760 H=378 FPS=25
work=$(mktemp -d)
pids=()
cleanup() {
    kill "${pids[@]}" 2>/dev/null || true
    rm -rf "$work"
}
trap cleanup EXIT

cargo build --release --example demo
bin=${CARGO_TARGET_DIR:-target}/release/examples/demo

# Xvfb picks a free display and writes its number.
Xvfb -displayfd 3 -screen 0 "${W}x${H}x24" 3>"$work/display" 2>/dev/null &
pids+=($!)
until [ -s "$work/display" ]; do sleep 0.1; done
DISPLAY=:$(cat "$work/display")
export DISPLAY
unset WAYLAND_DISPLAY WAYLAND_SOCKET

ICED_BACKEND=tiny-skia "$bin" &
pids+=($!)
window=$(xdotool search --sync --onlyvisible --name wonderful_iced | head -1)
xdotool windowfocus "$window"

# The pointer, moved the way a hand does: slow, fast, slow.
px=90 py=84
glide() {
    local steps=${3:-14} i x y
    for ((i = 1; i <= steps; i++)); do
        read -r x y < <(awk -v a=$px -v b=$py -v c="$1" -v d="$2" -v t="$i" -v n="$steps" \
            'BEGIN { t /= n; t = t * t * (3 - 2 * t); printf "%d %d\n", a + (c - a) * t, b + (d - b) * t }')
        xdotool mousemove "$x" "$y"
        sleep 0.02
    done
    px=$1 py=$2
}
press() {
    xdotool mousedown 1
    sleep 0.14
    xdotool mouseup 1
    sleep "$1"
}
# Over a button first: the application then replaces the bare X11 pointer.
xdotool mousemove $px $py
sleep 0.3
glide 600 30
sleep 1

ffmpeg -loglevel error -y -f x11grab -framerate $FPS -video_size ${W}x${H} -i "$DISPLAY" \
    -c:v ffv1 "$work/demo.mkv" </dev/null &
recorder=$!
sleep 0.8

glide 435 150          # warmer, twice
press 0.35
press 0.6
glide 435 277          # lights on
press 0.7
glide 90 127           # another room: every number rolls
press 0.9
glide 90 214 10
press 0.9
glide 693 277 18       # light theme, and back
press 0.9
press 0.6
glide 90 84 18         # back to the first room, as it started
press 0.6
glide 435 277
press 0.35
glide 397 150
press 0.3
press 0.5
glide 600 30
sleep 0.5

kill -INT $recorder
wait $recorder || true

ffmpeg -loglevel error -y -i "$work/demo.mkv" -filter_complex \
    "split[a][b];[a]palettegen=max_colors=128:stats_mode=diff[p];[b][p]paletteuse=dither=none:diff_mode=rectangle" \
    assets/demo.gif
ls -lh assets/demo.gif
