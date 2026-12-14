"""Trace Muybridge frames into pen-line SVG paths (horse only, rider removed).
usage: python3 -I trace.py <frames dir> <out json>
"""
import json, subprocess, sys
from collections import deque

FR, OUT = sys.argv[1], sys.argv[2]
# rider band per frame (x0, x1) in 480-wide tile pixels
BANDS = {1: (240, 335), 2: (245, 352), 3: (258, 357), 4: (255, 352), 5: (240, 333), 6: (236, 340),
         7: (253, 347), 8: (245, 334), 9: (240, 333), 10: (246, 340), 11: (243, 347), 12: (218, 306)}
TH = 85


def load(path):
    data = subprocess.run(["magick", path, "-colorspace", "gray", "-depth", "8", "pgm:-"], capture_output=True, check=True).stdout
    parts, i = [], 0
    while len(parts) < 4:  # P5 w h max
        while data[i:i+1].isspace():
            i += 1
        j = i
        while not data[j:j+1].isspace():
            j += 1
        parts.append(data[i:j]); i = j
    i += 1
    w, h = int(parts[1]), int(parts[2])
    px = data[i:i + w * h]
    return w, h, [[px[y * w + x] < TH for x in range(w)] for y in range(h)]


def morph(g, w, h, keep_if_all):
    out = [[False] * w for _ in range(h)]
    for y in range(h):
        for x in range(w):
            nb = [g[yy][xx] for yy in (y - 1, y, y + 1) for xx in (x - 1, x, x + 1) if 0 <= yy < h and 0 <= xx < w]
            out[y][x] = all(nb) if keep_if_all else any(nb)
    return out


def largest(g, w, h):
    seen = [[False] * w for _ in range(h)]
    best = []
    for y in range(h):
        for x in range(w):
            if g[y][x] and not seen[y][x]:
                comp, q = [], deque([(x, y)]); seen[y][x] = True
                while q:
                    cx, cy = q.popleft(); comp.append((cx, cy))
                    for nx, ny in ((cx+1, cy), (cx-1, cy), (cx, cy+1), (cx, cy-1)):
                        if 0 <= nx < w and 0 <= ny < h and g[ny][nx] and not seen[ny][nx]:
                            seen[ny][nx] = True; q.append((nx, ny))
                if len(comp) > len(best):
                    best = comp
    out = [[False] * w for _ in range(h)]
    for x, y in best:
        out[y][x] = True
    return out


def fill_holes(g, w, h):
    outside = [[False] * w for _ in range(h)]
    q = deque((x, y) for x in range(w) for y in (0, h - 1) if not g[y][x])
    q.extend((x, y) for y in range(h) for x in (0, w - 1) if not g[y][x])
    for x, y in q:
        outside[y][x] = True
    while q:
        cx, cy = q.popleft()
        for nx, ny in ((cx+1, cy), (cx-1, cy), (cx, cy+1), (cx, cy-1)):
            if 0 <= nx < w and 0 <= ny < h and not g[ny][nx] and not outside[ny][nx]:
                outside[ny][nx] = True; q.append((nx, ny))
    return [[not outside[y][x] for x in range(w)] for y in range(h)]


def top(g, x, h):
    for y in range(h):
        if g[y][x]:
            return y
    return h


def cut_rider(g, w, h, band):
    x0, x1 = band
    # the back: the lowest top-edge near each side of the band (rider arms can sit higher)
    ya = max(top(g, x, h) for x in range(x0 - 6, x0))
    yb = top(g, x1 + 2, h)
    for x in range(x0, x1 + 1):
        t = (x - x0) / max(1, x1 - x0)
        back = round(ya + (yb - ya) * t)
        for y in range(0, back):
            g[y][x] = False
    return g


def contour(g, w, h):
    # Moore-neighbour tracing of the outer boundary
    start = next((x, y) for y in range(h) for x in range(w) if g[y][x])
    dirs = [(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1)]
    pts, cur, d = [start], start, 6
    for _ in range(200000):
        for k in range(8):
            nd = (d + 6 + k) % 8  # start looking back-left
            nx, ny = cur[0] + dirs[nd][0], cur[1] + dirs[nd][1]
            if 0 <= nx < w and 0 <= ny < h and g[ny][nx]:
                cur, d = (nx, ny), nd
                break
        if cur == start:
            break
        pts.append(cur)
    return pts


def rdp(pts, eps):
    if len(pts) < 3:
        return pts
    (x1, y1), (x2, y2) = pts[0], pts[-1]
    dx, dy = x2 - x1, y2 - y1
    n = (dx * dx + dy * dy) ** 0.5 or 1
    i, dmax = 0, 0
    for k in range(1, len(pts) - 1):
        d = abs(dy * pts[k][0] - dx * pts[k][1] + x2 * y1 - y2 * x1) / n
        if d > dmax:
            i, dmax = k, d
    if dmax > eps:
        return rdp(pts[:i + 1], eps)[:-1] + rdp(pts[i:], eps)
    return [pts[0], pts[-1]]


def chaikin(pts, n):
    for _ in range(n):
        out = []
        for i in range(len(pts)):
            a, b = pts[i], pts[(i + 1) % len(pts)]
            out += [(0.75 * a[0] + 0.25 * b[0], 0.75 * a[1] + 0.25 * b[1]), (0.25 * a[0] + 0.75 * b[0], 0.25 * a[1] + 0.75 * b[1])]
        pts = out
    return pts


frames = {}
for i in range(1, 13):
    w, h, g = load(f"{FR}/f{i}.png")
    g = morph(morph(g, w, h, True), w, h, False)          # open: drop thin grid lines
    g = morph(morph(g, w, h, True), w, h, False)
    g = largest(g, w, h)
    g = fill_holes(g, w, h)
    g = cut_rider(g, w, h, BANDS[i])
    g = largest(g, w, h)
    pts = contour(g, w, h)
    half = len(pts) // 2
    simp = rdp(pts[:half + 1], 1.7)[:-1] + rdp(pts[half:] + [pts[0]], 1.7)[:-1]
    sm = chaikin(simp, 3)
    cells = [(x, y) for y in range(h) for x in range(w) if g[y][x]]
    cx = sum(x for x, _ in cells) / len(cells)
    frames[i] = {"w": w, "h": h, "cx": cx, "pts": [(round(x, 1), round(y, 1)) for x, y in sm]}
    print(i, len(pts), "->", len(sm), "points", file=sys.stderr)
json.dump(frames, open(OUT, "w"))
