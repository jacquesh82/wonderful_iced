#!/usr/bin/env bash
# Records the pages of examples/demo.rs as assets/<page>.gif, on virtual
# screens: nothing opens on the desktop, and the result is the same every time.
#
#   scripts/demo-gif.sh [home|controls|layers|overlays|menus|glass]...   (all by default)
#
# Needs: Xvfb, xdotool, ffmpeg.
set -euo pipefail
cd "$(dirname "$0")/.."

W=760 H=440 FPS=25
export DEMO_SCALE=1 ICED_BACKEND=tiny-skia
unset WAYLAND_DISPLAY WAYLAND_SOCKET

cargo build --release --example demo
bin=${CARGO_TARGET_DIR:-target}/release/examples/demo

# The pointer, moved the way a hand does: slow, fast, slow.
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

# Each scene ends as it started: the GIF loops without a jump.
home() {
    glide 435 191 # warmer, twice
    press 0.35
    press 0.6
    glide 435 310 # lights on
    press 0.7
    glide 80 133 # another room: every number rolls
    press 0.9
    glide 80 220 10
    press 0.9
    glide 693 310 18 # light theme, and back
    press 0.9
    press 0.6
    glide 80 90 18 # back to the first room, as it started
    press 0.6
    glide 435 310
    press 0.35
    glide 397 191
    press 0.3
    press 0.5
}
controls() {
    glide 57 162 # two ticks
    press 0.3
    glide 57 196 8
    press 0.5
    glide 130 301 # the volume, pulled past its end
    xdotool mousedown 1
    glide 270 301 24
    glide 390 301 20
    sleep 0.35
    xdotool mouseup 1
    sleep 0.6
    glide 660 133 # quality, then more
    press 0.6
    glide 460 133
    press 0.6
    glide 684 176
    press 1
    press 0.5
    glide 620 302 # the download, to its end and back
    press 0.8
    press 0.9
    press 0.5
    glide 560 133 # everything back
    press 0.3
    glide 275 301
    xdotool mousedown 1
    glide 130 301 16
    xdotool mouseup 1
    glide 57 196
    press 0.2
    glide 57 162 8
    press 0.4
}
layers() {
    glide 422 349 # reload: skeletons, then the cascade
    press 3
    glide 693 206 # hide the amounts, and back
    press 1
    press 0.8
    glide 688 284 # the banner leaves, and returns
    press 0.9
    glide 528 349
    press 0.9
}
overlays() {
    glide 120 87 # reverse, twice
    press 0.9
    press 0.9
    glide 58 87 # one more track
    press 0.9
    glide 325 127 # and gone
    press 1
    glide 460 207 # two toasts
    press 0.5
    press 0.9
    glide 455 165 # a panel, closed by a press outside
    press 1
    glide 200 300
    press 0.6
    glide 455 128 # a dialog, closed by Escape
    press 1
    xdotool key Escape
    sleep 2.6
}
# Before the recording: a theme, a city and a command, for the scene to end on.
before_menus() {
    glide 560 133
    press 0.5
    glide 500 175 8 # slate
    press 0.6
    glide 560 181
    press 0.5
    xdotool key Home Return
    sleep 0.5
    glide 677 296
    press 0.4
}
menus() {
    glide 67 132 # a menu, and a command
    press 0.5
    glide 90 202 12
    sleep 0.2
    glide 90 271 14
    sleep 0.3
    press 0.7
    glide 121 133 # a tooltip
    sleep 1
    glide 181 133 8 # a popover, closed by a press outside
    press 1.1
    glide 330 380
    press 0.5
    glide 560 133 # another theme, and back
    press 0.6
    glide 500 205 10
    press 1
    glide 560 133 10
    press 0.5
    glide 500 175 10
    press 0.8
    glide 560 181 10 # a long list, from the keyboard
    press 0.5
    for key in Down Down Down Down Down Down Down; do
        xdotool key $key
        sleep 0.14
    done
    sleep 0.3
    xdotool key Home
    sleep 0.4
    xdotool key Return
    sleep 0.4
    glide 76 296 20 # an action that takes time
    press 0.1
    glide 150 370 12 # out of the way of the ring and the tick
    sleep 2.7
    glide 677 296 20
    press 0.5
}
glass() {
    glide 210 100 30
    glide 330 190 26
    glide 560 240 26
    sleep 0.2
    for _ in 1 2 3 4 5; do
        xdotool click 5
        sleep 0.09
    done
    sleep 0.3
    glide 170 230 30
    glide 520 140 34
    for _ in 1 2 3 4 5; do
        xdotool click 4
        sleep 0.09
    done
    sleep 0.3
}

record() (
    scene=$1
    work=$(mktemp -d)
    pids=()
    cleanup() {
        kill "${pids[@]}" 2>/dev/null || true
        rm -rf "$work"
    }
    trap cleanup EXIT

    # Xvfb picks a free display and writes its number.
    Xvfb -displayfd 3 -screen 0 "${W}x${H}x24" 3>"$work/display" 2>/dev/null &
    pids+=($!)
    until [ -s "$work/display" ]; do sleep 0.1; done
    DISPLAY=:$(cat "$work/display")
    export DISPLAY

    "$bin" "$scene" &
    pids+=($!)
    window=$(xdotool search --sync --onlyvisible --name wonderful_iced | head -1)
    xdotool windowfocus "$window"

    # Over a button first: the application then replaces the bare X11 pointer.
    px=700 py=30
    xdotool mousemove $px $py
    sleep 0.3
    rest=(640 420)
    [ "$scene" = glass ] && rest=(560 200)
    [ "$scene" = menus ] && before_menus
    glide "${rest[@]}" 30
    sleep 2.2

    ffmpeg -loglevel error -y -f x11grab -framerate $FPS -video_size ${W}x${H} -i "$DISPLAY" \
        -c:v ffv1 "$work/demo.mkv" </dev/null &
    recorder=$!
    sleep 0.6
    "$scene"
    glide "${rest[@]}" 24
    sleep 0.5
    kill -INT $recorder
    wait $recorder || true

    # The glass page is all gradients: it needs every color, and dithering.
    colors=128 dither=none
    [ "$scene" = glass ] && colors=256 dither=bayer:bayer_scale=4
    ffmpeg -loglevel error -y -i "$work/demo.mkv" -filter_complex \
        "split[a][b];[a]palettegen=max_colors=$colors:stats_mode=diff[p];[b][p]paletteuse=dither=$dither:diff_mode=rectangle" \
        "assets/$scene.gif"
    ls -lh "assets/$scene.gif"
)

[ $# -gt 0 ] || set -- home controls layers overlays menus glass
jobs=()
for scene; do
    record "$scene" &
    jobs+=($!)
done
for job in "${jobs[@]}"; do wait "$job"; done
