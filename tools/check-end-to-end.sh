#!/bin/sh
# Asks a real question through the dropdown in an invisible headless sway, then
# quits from the tray's Quit path and checks no engine is left behind.
# usage: tools/check-end-to-end.sh <horse binary> <screenshot dir> [question]
set -eu
BIN=$(realpath "$1"); OUT=$(realpath -m "$2"); Q=${3:-Why is the sky orange at sunset? Two sentences.}
mkdir -p "$OUT"; T=$(mktemp -d); chmod 700 "$T"
trap 'for m in doc gvfs; do fusermount3 -uz "$T/$m" 2>/dev/null || true; done; rm -rf "$T"' EXIT
printf 'output HEADLESS-1 resolution 1280x800\ndefault_border none\n' > "$T/sway.conf"
export XDG_RUNTIME_DIR="$T" WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman HORSE_SELFTEST="ask:$Q"
unset WAYLAND_DISPLAY DISPLAY
engines() { n=0; for p in $(pgrep -x llama-server); do case $(readlink /proc/$p/exe) in */super-power-horse/engines/*) n=$((n+1));; esac; done; echo $n; }
dbus-run-session -- sh -eu -c 'exec 2>>"$0/stderr.log"
  trap "kill \$(jobs -p) 2>/dev/null || true; sleep 1" EXIT
  sway -c "$0/sway.conf" > "$0/sway.log" 2>&1 &
  for i in $(seq 50); do [ -S "$XDG_RUNTIME_DIR/wayland-1" ] && break; sleep 0.1; done
  export WAYLAND_DISPLAY=wayland-1 GDK_BACKEND=wayland
  "$1" toggle > "$0/horse.log" 2>&1 &
  for i in $(seq 300); do grep -q "selftest: done" "$0/horse.log" && break; sleep 1; done
  grep -q "selftest: done" "$0/horse.log" || { echo "FAIL: no answer in 300 s"; tail -5 "$0/horse.log"; exit 1; }
  sleep 2; grim "$2/dropdown-live.png"
  for i in $(seq 30); do pgrep -x horse > /dev/null || break; sleep 0.5; done
  pgrep -x horse > /dev/null && { echo "FAIL: horse did not quit"; exit 1; }
  grep "selftest: tray" "$0/horse.log" | uniq -c | tr -s " " | tr "\n" ";"; echo
  grep -q "selftest: tray gallop" "$0/horse.log" || { echo "FAIL: the tray never galloped"; exit 1; }
  [ "$(grep "selftest: tray" "$0/horse.log" | tail -1)" = "selftest: tray still" ] || { echo "FAIL: the tray did not stand still"; exit 1; }
' "$T" "$BIN" "$OUT"
sleep 1; n=$(engines); [ "$n" = 0 ] || { echo "FAIL: $n engines left after Quit"; exit 1; }
echo "PASS: answered, tray galloped and stood, Quit left no engine"
