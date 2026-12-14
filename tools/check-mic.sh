#!/bin/sh
# Records the microphone from the panel in an invisible headless sway, from a
# virtual microphone playing known speech (never the room), and writes it down;
# the virtual device is removed after, and Quit leaves no engine.
# usage: tools/check-mic.sh <horse binary> <screenshot dir> <speech recording> <a word said in it>
set -eu
BIN=$(realpath "$1"); OUT=$(realpath -m "$2"); DO="record:20"; SPEECH=$(realpath "$3"); WORD="$4"
# a virtual microphone on the real PipeWire: speech played into a virtual
# speaker, whose sound becomes a source of its own. A target that does not
# exist would make pw-record fall back to the real microphone, so it is checked.
REAL=$XDG_RUNTIME_DIR
export PIPEWIRE_RUNTIME_DIR="$REAL" HORSE_MIC=horse_check_mic
M1= M2= PLAY= T=
# cleanup first, so every way out (a failed step, Ctrl-C) removes the virtual devices
cleanup() {
  [ -n "$PLAY" ] && { pkill -P "$PLAY" 2>/dev/null; kill "$PLAY" 2>/dev/null; } || true
  [ -n "$M2" ] && XDG_RUNTIME_DIR=$REAL pactl unload-module "$M2" || true
  [ -n "$M1" ] && XDG_RUNTIME_DIR=$REAL pactl unload-module "$M1" || true
  [ -n "$T" ] && { for m in doc gvfs; do fusermount3 -uz "$T/$m" 2>/dev/null || true; done; rm -rf "$T"; } || true
}
trap cleanup EXIT
trap 'exit 1' INT TERM
M1=$(pactl load-module module-null-sink sink_name=horse_check sink_properties=device.description=horse-check)
M2=$(pactl load-module module-remap-source master=horse_check.monitor source_name=horse_check_mic source_properties=device.description=horse-check-mic)
pactl list short sources | grep -q "horse_check_mic" || { echo "FAIL: no virtual microphone"; exit 1; }
( while :; do pw-play --target horse_check "$SPEECH" 2>/dev/null || exit; done ) & PLAY=$!
mkdir -p "$OUT"; T=$(mktemp -d); chmod 700 "$T"
printf 'output HEADLESS-1 resolution 1280x800\ndefault_border none\n' > "$T/sway.conf"
export XDG_RUNTIME_DIR="$T" WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman HORSE_SELFTEST="$DO"
unset WAYLAND_DISPLAY DISPLAY
# its own settings, so it never fights a real horse for the port
mkdir -p "$T/config/super-power-horse"
printf '{"gateway_port": %d, "key": "horse-check"}' $((20000 + $$ % 20000)) > "$T/config/super-power-horse/config.json"
export XDG_CONFIG_HOME="$T/config"
. "$(dirname "$0")/private-data.sh"
dbus-run-session -- sh -eu -c 'exec 2>>"$0/stderr.log"
  trap "kill \$(jobs -p) 2>/dev/null || true; sleep 1" EXIT
  sway -c "$0/sway.conf" > "$0/sway.log" 2>&1 &
  for i in $(seq 50); do [ -S "$XDG_RUNTIME_DIR/wayland-1" ] && break; sleep 0.1; done
  export WAYLAND_DISPLAY=wayland-1 GDK_BACKEND=wayland
  # only the processes of this check: they all carry its private XDG_RUNTIME_DIR
  mine() { for p in $(pgrep -x "$1"); do tr "\\0" "\\n" < /proc/$p/environ 2>/dev/null | grep -qx "XDG_RUNTIME_DIR=$XDG_RUNTIME_DIR" && echo $p; done; true; }
  "$1" toggle > "$0/horse.log" 2>&1 &
  for i in $(seq 600); do
    grep -q "selftest: \\(Done\\|Failed\\)" "$0/horse.log" && [ ! -e "$0/shot" ] && { sleep 1; grim "$2/dropdown-recorded-live.png"; touch "$0/shot"; }
    [ -n "$(mine horse)" ] || break; sleep 1
  done
  grep "selftest: piece" "$0/horse.log" | tr "\\n" ";"; echo
  words=$(sed -n "s/^selftest: Done //p" "$0/horse.log" | head -1)
  [ -n "$words" ] || { echo "FAIL: nothing written down"; grep "selftest: Failed" "$0/horse.log"; tail -5 "$0/horse.log"; exit 1; }
  echo "words: $words" | cut -c1-400
  echo "$words" | grep -qiE "$3" || { echo "FAIL: \"$3\" was said but not written down"; exit 1; }
  grep -q "selftest: recording" "$0/horse.log" || { echo "FAIL: the microphone never opened"; exit 1; }
  sleep 1
  n=$(mine llama-server | wc -l); [ "$n" = 0 ] || { echo "FAIL: $n llama-server left"; exit 1; }
  echo "PASS: recorded the microphone from the panel, wrote it down, Quit left no engine"
' "$T" "$BIN" "$OUT" "$WORD"
