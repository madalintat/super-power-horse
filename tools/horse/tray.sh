#!/bin/sh
# Renders the tray icons (solid silhouettes, 44x44, light and dark) and
# ui/dropdown/horse.js and the bar widget's horse.js from assets/horse/frames.json. Needs python3 and ImageMagick.
set -eu
cd "$(dirname "$0")/../.."
python3 -I tools/horse/export.py assets/horse/frames.json ui/dropdown/horse.js assets/horse/svg
# the same outlines for the Omarchy bar widget (QML imports plain JS, not modules)
{ echo ".pragma library"; sed 's/^export const /var /' ui/dropdown/horse.js; } > desktop/omarchy/superpowerhorse.horse/horse.js
for f in still 1 4 5 6 7 8 9 10 11; do
  for v in "" "-dark"; do
    fill=white; [ "$v" = "-dark" ] && fill=black
    sed "s/FILL/$fill/" "assets/horse/svg/$f.svg" | magick -background none -density 300 svg:- -resize 42x -gravity center -extent 44x44 "PNG32:assets/horse/tray-$f$v.png"
  done
done
rm -rf assets/horse/svg
