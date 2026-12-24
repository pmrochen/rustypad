#!/usr/bin/env bash
# Starts a rustypad binary on a virtual X display with a file, waits for its window, takes a
# screenshot and quits it. Catches what unit tests do not: a crash or a hang at start-up (fonts,
# graphics, the window). Before that, exports a PDF from the command line without a display. Needs
# Xvfb, xdotool and ImageMagick (and Mesa's software Vulkan where the machine has no GPU).
#
#   scripts/smoke_linux.sh target/release/rustypad [screenshot.png]
set -euo pipefail
bin=$1
shot=${2:-smoke.png}
work=$(mktemp -d)
trap 'kill "${app:-}" "${xvfb:-}" 2>/dev/null || true; rm -rf "$work"' EXIT

printf '# Smoke test\n' >"$work/smoke.md"
env -u DISPLAY -u WAYLAND_DISPLAY RUSTYPAD_CONFIG_DIR="$work/cfg" "$bin" --export pdf "$work/smoke.md"
[ "$(head -c 4 "$work/smoke.pdf")" = "%PDF" ]

display=:${SMOKE_DISPLAY:-97}
Xvfb "$display" -screen 0 1280x800x24 &>"$work/xvfb.log" &
xvfb=$!
export DISPLAY=$display
for _ in $(seq 50); do xdotool getmouselocation &>/dev/null && break; sleep 0.1; done

printf 'fn main() {\n    println!("smoke test");\n}\n' >"$work/smoke.rs"
# its own settings and single-instance group; no menu entry is written for a test run
RUSTYPAD_CONFIG_DIR="$work/cfg" RUSTYPAD_DESKTOP_ENTRY=0 RUST_LOG=info "$bin" "$work/smoke.rs" &>"$work/app.log" &
app=$!

window=
for _ in $(seq 60); do
    if ! kill -0 "$app" 2>/dev/null; then
        echo "rustypad ended at start-up:"; cat "$work/app.log"; exit 1
    fi
    window=$(xdotool search --onlyvisible --class rustypad 2>/dev/null | head -1 || true)
    [ -n "$window" ] && break
    sleep 0.5
done
if [ -z "$window" ]; then
    echo "no rustypad window after 30 s:"; cat "$work/app.log"; exit 1
fi
sleep 3 # let it draw
kill -0 "$app" 2>/dev/null || { echo "rustypad ended after opening its window:"; cat "$work/app.log"; exit 1; }
import -window root "$shot"
echo "window $window shown: $(xdotool getwindowname "$window")"
kill "$app"
wait "$app" 2>/dev/null || true
