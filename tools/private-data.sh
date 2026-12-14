# Sourced by the checks after $T is made: the app gets a data folder of its own in $T,
# so sheets and logs from a check never land in the real one. Engines already
# downloaded are linked in, read only in effect, so nothing is fetched again.
REAL_DATA=${XDG_DATA_HOME:-$HOME/.local/share}/super-power-horse
mkdir -p "$T/data/super-power-horse/engines"
for e in "$REAL_DATA"/engines/*/; do
  [ -d "$e" ] && ln -s "$e" "$T/data/super-power-horse/engines/$(basename "$e")"
done
export XDG_DATA_HOME="$T/data"
