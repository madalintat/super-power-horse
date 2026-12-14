#!/bin/sh
# Runs horse in an invisible headless sway with its own message bus, so nothing
# appears on the real desktop, and checks the panel: it maps as a layer surface,
# toggles, and a second launch never starts a second engine.
# usage: tools/check-desktop.sh <horse binary> <screenshot dir>
set -eu
BIN=$(realpath "$1"); OUT=$(realpath -m "$2"); mkdir -p "$OUT"
T=$(mktemp -d); chmod 700 "$T"
trap 'pkill -P $$ 2>/dev/null || true; rm -rf "$T"' EXIT
cat > "$T/sway.conf" <<CONF
output HEADLESS-1 resolution 1280x800 bg #e9ebee solid_color
default_border none
CONF
export XDG_RUNTIME_DIR="$T" WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman
unset WAYLAND_DISPLAY DISPLAY
exec dbus-run-session -- sh -eu -c 'exec 2>>"$0/stderr.log"; 
  sway -c "$0/sway.conf" > "$0/sway.log" 2>&1 &
  for i in $(seq 50); do [ -S "$XDG_RUNTIME_DIR/wayland-1" ] && break; sleep 0.1; done
  export WAYLAND_DISPLAY=wayland-1 GDK_BACKEND=wayland
  fail() { echo "FAIL: $1"; grep -v "^\[" "$0/horse.log" | tail -5; exit 1; }
  WAYLAND_DEBUG=1 "$1" > "$0/horse.log" 2>&1 &
  sleep 4
  "$1" toggle; sleep 2
  grep -q "get_layer_surface.*\"super-power-horse\"" "$0/horse.log" || fail "no layer surface named super-power-horse"
  grim "$2/panel-open.png"
  "$1" toggle; sleep 1
  grim "$2/panel-closed.png"
  [ "$(magick compare -metric AE "$2/panel-open.png" "$2/panel-closed.png" null: 2>&1 | cut -d" " -f1)" != "0" ] || fail "toggling changed nothing"
  "$1"; sleep 1
  n=$(pgrep -fc "super-power-horse/engines/.*llama-server --models-preset" || true)
  [ "$n" -le 1 ] || fail "$n engines running"
  [ "$(pgrep -xc horse)" = 1 ] || fail "more than one horse running"
  echo "PASS: layer surface mapped, toggles, one instance, $n engine"
' "$T" "$BIN" "$OUT"
