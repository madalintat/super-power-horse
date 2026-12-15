#!/bin/sh
# Talks to the panel for real, two turns hands-free (it listens again by itself), in an invisible
# headless sway: each spoken question is played into a VIRTUAL microphone (never
# the room), heard to its end by the silence after it, written down, answered by
# a small talk model, and said back into a STAND-IN player that keeps the sound
# in files (never the speakers). Those files are written down again and must hold
# the answers. Measures the time from the end of each question to the first sound
# of its answer. The virtual devices are removed after, and Quit leaves no engine.
# usage: tools/check-talk.sh <horse binary> <screenshot dir>
# needs piper for the questions (PIPER, PIPER_VOICE as in check-listen.sh)
# CHECK_VOICE=<folder with a voice's two GGUFs>: copied into a models folder of the
# check's own and chosen as the voice (CHECK_SPEAKER for its speaker); CHECK_LISTEN
# chooses the model that writes down speech; CHECK_SHOT names the screenshot.
set -eu
BIN=$(realpath "$1"); OUT=$(realpath -m "$2")
PIPER=${PIPER:-$HOME/.cache/sph-listen-tts/venv/bin/piper}
PIPER_VOICE=${PIPER_VOICE:-$HOME/.cache/sph-listen-tts/en_US-lessac-medium.onnx}
REAL=$XDG_RUNTIME_DIR
PW_PLAY=$(command -v pw-play)
# names of its own, so a check running beside it never shares its microphone
V=horse_check_$$
export PIPEWIRE_RUNTIME_DIR="$REAL" HORSE_MIC=${V}_mic
M1= M2= T=
# cleanup first, so every way out (a failed step, Ctrl-C) removes the virtual devices
cleanup() {
  [ -n "$T" ] && pkill -f "$T/q" 2>/dev/null || true
  [ -n "$M2" ] && XDG_RUNTIME_DIR=$REAL pactl unload-module "$M2" || true
  [ -n "$M1" ] && XDG_RUNTIME_DIR=$REAL pactl unload-module "$M1" || true
  [ -n "$T" ] && { for m in doc gvfs; do fusermount3 -uz "$T/$m" 2>/dev/null || true; done; [ -n "${CHECK_KEEP:-}" ] && echo "kept: $T" || rm -rf "$T"; } || true
}
trap cleanup EXIT
trap 'exit 1' INT TERM
mkdir -p "$OUT"; T=$(mktemp -d); chmod 700 "$T"
echo "What is the capital of France? Answer in one short sentence." | "$PIPER" -m "$PIPER_VOICE" -f "$T/q1.wav" 2>/dev/null
echo "And what is the capital of Italy? One short sentence." | "$PIPER" -m "$PIPER_VOICE" -f "$T/q2.wav" 2>/dev/null

M1=$(XDG_RUNTIME_DIR=$REAL pactl load-module module-null-sink sink_name=$V sink_properties=device.description=horse-check)
M2=$(XDG_RUNTIME_DIR=$REAL pactl load-module module-remap-source master=$V.monitor source_name=${V}_mic source_properties=device.description=horse-check-mic)
XDG_RUNTIME_DIR=$REAL pactl list short sources | grep -q "${V}_mic" || { echo "FAIL: no virtual microphone"; exit 1; }

# the stand-in player keeps each sentence and when it was given; a pw-play found on
# PATH by the app would be the real speakers, so that one only says it was called
mkdir -p "$T/bin" "$T/played"
# the sound comes on standard input ("-") as it is made: the time is taken once the
# first 4 KB (85 ms at 24 kHz) have come, the first sound a speaker would give
cat > "$T/bin/keep-sound" <<EOF
#!/bin/sh
f="$T/played/\$(ls "$T/played" | wc -l | xargs printf '%03d').wav"
if [ "\$1" = - ]; then head -c 4096 > "\$f"; date +%s.%N >> "$T/played.times"; cat >> "\$f"
else date +%s.%N >> "$T/played.times"; cp "\$1" "\$f"; fi
# as long as a player would take (16-bit mono), so the voice's loudness reaches the page meanwhile
rate=\$(od -An -tu4 -j24 -N4 "\$f")
sleep "\$(awk "BEGIN { print (\$(stat -c%s "\$f") - 44) / (\$rate * 2) }")"
EOF
printf '#!/bin/sh\ntouch "%s/REAL-PLAYER-USED"; exit 1\n' "$T" > "$T/bin/pw-play"
chmod +x "$T/bin/keep-sound" "$T/bin/pw-play"
export HORSE_PLAYER="$T/bin/keep-sound" PATH="$T/bin:$PATH"

# where our recorder and players are connected: the virtual devices, never the real ones
cat > "$T/wired.py" <<'EOF'
import json, subprocess
def pa(*a):
    return json.loads(subprocess.run(["pactl", "-f", "json", "list", *a], capture_output=True, text=True).stdout or "[]")
names = {d["index"]: d["name"] for d in pa("sources") + pa("sinks")}
for kind, key in (("source-outputs", "source"), ("sink-inputs", "sink")):
    for s in pa(kind):
        b = s["properties"].get("application.name", "")
        if b in ("pw-record", "pw-play"):
            print(b, names.get(s[key], s[key]))
EOF
printf 'output HEADLESS-1 resolution 1280x800\ndefault_border none\n' > "$T/sway.conf"
export XDG_RUNTIME_DIR="$T" WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman HORSE_SELFTEST="talk"
unset WAYLAND_DISPLAY DISPLAY
# its own settings, so it never fights a real horse for the port; a small talk model
mkdir -p "$T/config/super-power-horse"
EXTRA=""
if [ -n "${CHECK_VOICE:-}" ]; then
  # a copy, in a models folder of the check's own: the real ~/models is never written
  mkdir -p "$T/models/voices/$(basename "$CHECK_VOICE")"
  cp "$CHECK_VOICE"/*.gguf "$T/models/voices/$(basename "$CHECK_VOICE")/"
  id=$(basename "$(ls "$CHECK_VOICE"/*.gguf | grep -v mmproj | head -1)" .gguf)
  EXTRA=", \"models_dir\": \"$T/models\", \"voice\": \"$id\""
  [ -n "${CHECK_SPEAKER:-}" ] && EXTRA="$EXTRA, \"speaker\": \"$CHECK_SPEAKER\""
  # CHECK_MODEL: a model folder linked in, read only, for CHECK_LISTEN to choose
  [ -n "${CHECK_MODEL:-}" ] && ln -s "$CHECK_MODEL" "$T/models/"
fi
LISTEN=""
[ -n "${CHECK_LISTEN:-}" ] && LISTEN=", \"listen\": \"$CHECK_LISTEN\""
printf '{"gateway_port": %d, "key": "horse-check", "aliases": {"talk": "lfm3-1.7b"%s}%s}' $((20000 + $$ % 20000)) "$LISTEN" "$EXTRA" > "$T/config/super-power-horse/config.json"
echo "settings: $(cat "$T/config/super-power-horse/config.json" | sed "s#$T#\$T#g")"
export XDG_CONFIG_HOME="$T/config"
. "$(dirname "$0")/private-data.sh"
dbus-run-session -- sh -eu -c 'exec 2>>"$0/stderr.log"
  T=$0 OUT=$2 PW_PLAY=$3 V=$4
  trap "kill \$(jobs -p) 2>/dev/null || true; sleep 1" EXIT
  sway -c "$T/sway.conf" > "$T/sway.log" 2>&1 &
  for i in $(seq 50); do [ -S "$XDG_RUNTIME_DIR/wayland-1" ] && break; sleep 0.1; done
  export WAYLAND_DISPLAY=wayland-1 GDK_BACKEND=wayland
  # only the processes of this check: they all carry its private XDG_RUNTIME_DIR
  mine() { for p in $(pgrep -x "$1"); do tr "\\0" "\\n" < /proc/$p/environ 2>/dev/null | grep -qx "XDG_RUNTIME_DIR=$XDG_RUNTIME_DIR" && echo $p; done; true; }
  wired() { XDG_RUNTIME_DIR=$PIPEWIRE_RUNTIME_DIR python3 -I "$T/wired.py" >> "$T/wired"; }
  "$1" toggle > "$T/horse.log" 2>&1 &
  played=0
  for i in $(seq 900); do
    n=$(grep -c "selftest: recording" "$T/horse.log" || true)
    [ "$n" = 3 ] && [ ! -e "$T/listening.3" ] && date +%s.%N > "$T/listening.3"
    grep -q "selftest: Failed Nothing was heard" "$T/horse.log" && [ ! -e "$T/quiet" ] && date +%s.%N > "$T/quiet"
    if [ "$n" -gt "$played" ] && [ "$played" -lt 2 ]; then
      played=$((played + 1)); sleep 0.5
      "$PW_PLAY" --target $V -P "{ node.dont-fallback = true }" "$T/q$played.wav" &
      sleep 0.5; wired
      [ "$played" = 1 ] && grim "$OUT/dropdown-talk-live-listening.png"
      wait $!
      date +%s.%N > "$T/spoke.$played"
    fi
    [ -s "$T/played.times" ] && [ ! -e "$T/shot" ] && { grim "$OUT/${CHECK_SHOT:-dropdown-talk-live}.png"; touch "$T/shot"; }
    # how the voice was made: the resident voice server, or llama-tts runs
    for p in $(mine llama-server); do tr "\\0" " " < /proc/$p/cmdline | grep -q -- "/voices/" && echo "$p" >> "$T/voice-server" || true; done
    for p in $(mine llama-tts); do echo "$p" >> "$T/voice-tts"; done
    [ -n "$(mine horse)" ] || break; sleep 0.2
  done
  grep "selftest: \\(heard\\|said\\|Failed\\)" "$T/horse.log" | sed "s/^selftest: /  /"
  echo "voice servers: $(sort -u "$T/voice-server" 2>/dev/null | wc -l), llama-tts runs: $(sort -u "$T/voice-tts" 2>/dev/null | wc -l)"
  echo "connected:"; sort -u "$T/wired" | sed "s/^/  /"
  ! grep -v "horse_check" "$T/wired" | grep -q . || { echo "FAIL: something used a real device"; exit 1; }
  grep -q "pw-record ${V}_mic" "$T/wired" || { echo "FAIL: the microphone was not the virtual one"; exit 1; }
  [ "$(grep -c "selftest: said Done" "$T/horse.log")" = 2 ] || { echo "FAIL: two answers were not said"; tail -5 "$T/horse.log"; exit 1; }
  # the strands moved with the voice: loudness came while each answer was said, and some of it loud
  grep "selftest: said Done" "$T/horse.log" | while read -r _ _ _ _ n _ loud; do
    case "$loud" in 0.[3-9]*|1.*) ;; *) n=0 ;; esac
    [ "$n" -ge 5 ] || { echo "FAIL: the strands were not given the voice loudness"; exit 1; }
  done || exit 1
  # after the second answer it listened a third time by itself, and nothing said ended it
  [ -e "$T/listening.3" ] && [ -e "$T/quiet" ] || { echo "FAIL: the hands-free listening did not end on its own"; tail -5 "$T/horse.log"; exit 1; }
  echo "hands-free: listened again after the second answer, nothing said, off after $(awk "BEGIN{printf \"%.1f\", $(cat "$T/quiet") - $(cat "$T/listening.3")}") s"

  # the engine can take over 10 s to stop while other apps hold the card
  for i in $(seq 30); do [ -z "$(mine llama-server)" ] && break; sleep 0.5; done; mine llama-server | while read p; do echo "left: $p $(tr "\\0" " " < /proc/$p/cmdline | cut -c1-200) after $i"; done
  n=$(mine llama-server | wc -l); [ "$n" = 0 ] || { echo "FAIL: $n llama-server left"; exit 1; }
' "$T" "$BIN" "$OUT" "$PW_PLAY" "$V"

[ ! -e "$T/REAL-PLAYER-USED" ] || { echo "FAIL: the real player was called"; exit 1; }
[ -s "$T/played.times" ] || { echo "FAIL: nothing was said into the stand-in player"; exit 1; }
for turn in 1 2; do
  first=$(awk -v s="$(cat "$T/spoke.$turn")" '$1 > s { print $1 - s; exit }' "$T/played.times")
  echo "turn $turn: end of the question to the first sound of the answer: ${first} s"
done
# the sound kept by the stand-in player, written down again by a horse of its own
ffmpeg -nostdin -v error -f concat -safe 0 -i "$(for f in "$T"/played/*.wav; do echo "file '$f'"; done > "$T/list"; echo "$T/list")" "$T/answers.wav"
heard=$(TMPDIR="$T" "$BIN" listen "$T/answers.wav" 2>/dev/null)
echo "the answers, heard back: $heard" | cut -c1-400
echo "$heard" | grep -qi paris || { echo "FAIL: the first answer did not say Paris"; exit 1; }
echo "$heard" | grep -qi rome || { echo "FAIL: the second answer did not say Rome"; exit 1; }
echo "PASS: two spoken turns hands-free on a virtual microphone, answered aloud into a stand-in player, heard back; the quiet third turn ended the listening"
