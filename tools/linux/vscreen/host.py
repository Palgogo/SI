#!/usr/bin/python3
"""host.py IMAGE EXPECT - checks the answer option buttons in a screenshot of the host window.

The options are a 2-column grid of wide buttons (A B / C D). EXPECT is like "A=orange,B=green,C=plain,D=plain";
"plain" is the normal theme button, "missing" means it is not drawn. Exit code 1 when they differ."""
import sys
from PIL import Image

def name(p):
    r, g, b = p
    if abs(r - 184) < 25 and abs(g - 134) < 25 and b < 60: return "orange"
    if abs(r - 30) < 25 and abs(g - 107) < 25 and abs(b - 46) < 25: return "green"
    if abs(r - 139) < 25 and g < 60 and b < 60: return "red"
    if 150 < r < 245 and abs(r - g) < 6 and abs(g - b) < 6: return "plain"
    return None

im = Image.open(sys.argv[1]).convert("RGB")
w, h = im.size
px = im.load()
min_run = int(w * 0.3)   # an option button is about half of the window wide; toolbar buttons are much narrower
rows = []                # (y, [(x0, colour)])
for y in range(h):
    runs, x = [], 0
    while x < w:
        c = name(px[x, y]); x1 = x
        while x1 < w and name(px[x1, y]) == c: x1 += 1
        if c and x1 - x >= min_run: runs.append((x, c))
        x = x1
    if runs: rows.append((y, runs))

# Consecutive rows make one grid row; each run is one button, left column first
bars, last = [], -10
for y, runs in rows:
    if y - last > 2: bars.append({"h": 0})
    bars[-1]["h"] += 1
    for x0, c in runs: bars[-1].setdefault(0 if x0 < w * 0.4 else 1, c)
    last = y
# Separator lines and slider tracks are a few pixels high; a button is at least 8
bars = [{k: v for k, v in b.items() if k != "h"} for b in bars if b["h"] >= 8]
cells = {}
for i, bar in enumerate(bars[:2]):
    for col, c in bar.items(): cells["ABCD"[i * 2 + col]] = c
got = {k: cells.get(k, "missing") for k in "ABCD"}
want = dict(kv.split("=") for kv in sys.argv[2].split(","))
bad = [k for k, v in want.items() if got[k] != v]
line = ",".join(f"{k}={got[k]}" for k in "ABCD")
print(("ok   " if not bad else "FAIL ") + "host " + sys.argv[1].rsplit("/", 1)[-1] + ": " + line + ("" if not bad else f"  (expected {sys.argv[2]})"))
sys.exit(1 if bad else 0)
