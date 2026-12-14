#!/bin/sh
# Runs horse in an invisible headless sway with its own message bus, so nothing
# appears on the real desktop, and checks the panel: it maps as a layer surface,
# toggles, and a second launch never starts a second engine.
# usage: tools/check-desktop.sh <horse binary> <screenshot dir>
set -eu
BIN=$(realpath "$1"); OUT=$(realpath -m "$2"); mkdir -p "$OUT"
T=$(mktemp -d); chmod 700 "$T"
trap 'for m in doc gvfs; do fusermount3 -uz "$T/$m" 2>/dev/null || true; done; rm -rf "$T"' EXIT
cat > "$T/sway.conf" <<CONF
output HEADLESS-1 resolution 1280x800 bg #e9ebee solid_color
default_border none
CONF
export XDG_RUNTIME_DIR="$T" WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman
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
  fail() { echo "FAIL: $1"; grep -v "^\[" "$0/horse.log" | tail -5; exit 1; }
  # first start from a launcher: `horse toggle` with nothing running opens the panel
  WAYLAND_DEBUG=1 "$1" toggle > "$0/horse.log" 2>&1 &
  sleep 4
  grep -q "get_layer_surface.*\"super-power-horse\"" "$0/horse.log" || fail "the first start did not open the panel"
  grim "$2/panel-first.png"
  "$1" toggle; sleep 1; "$1" toggle; sleep 2
  grim "$2/panel-open.png"
  "$1" toggle; sleep 1
  grim "$2/panel-closed.png"
  [ "$(magick compare -metric AE "$2/panel-open.png" "$2/panel-closed.png" null: 2>&1 | cut -d" " -f1)" != "0" ] || fail "toggling changed nothing"
  "$1"; sleep 3
  n=$(mine llama-server | wc -l)
  [ "$n" -le 2 ] || fail "$n engines running" # the router, and at most one model it started
  [ "$(mine horse | wc -l)" = 1 ] || fail "more than one horse running"
  "$1" quit; sleep 3
  [ -z "$(mine horse)" ] || fail "horse quit left horse running"
  [ "$(cat "$XDG_RUNTIME_DIR/super-power-horse.state")" = off ] || fail "the bar was not told the horse is off"
  echo "PASS: layer surface mapped, first start opens, toggles, one instance, $n engine, horse quit"
' "$T" "$BIN" "$OUT"
