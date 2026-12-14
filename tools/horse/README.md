# The horse

Traced from Eadweard Muybridge, *The Horse in Motion* (1878): Sallie Gardner at a gallop, Palo Alto. Public domain.
Plate: https://commons.wikimedia.org/wiki/File:The_Horse_in_Motion_high_res.jpg

1. Crop the twelve frames from the plate to 480 pixels wide as `f1.png` to `f12.png`.
2. `python3 -I tools/horse/trace.py <frames dir> assets/horse/frames.json` thresholds each frame, removes the grid lines, cuts the rider off along the back, and traces the outline.
3. `tools/horse/tray.sh` writes `ui/dropdown/horse.js` and the tray icons in `assets/horse/`.

Frames 2 and 3, where the legs fold together, trace as blobs and are left out of the gallop. Frame 6 is the horse at rest.
