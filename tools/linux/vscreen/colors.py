#!/usr/bin/python3
"""colors.py IMAGE EXPECT - checks the colours of the answer options on a board screenshot.

EXPECT is like "A=orange,B=green,C=grey,D=grey". The four options are the column on the right of the board
(the layout of the web board at 16:9); every option is sampled in a vertical strip near its right edge.
Prints the found colours; exit code 1 when they differ."""
import sys
from PIL import Image

def name(p):
    r, g, b = p
    if r > 150 and g < 140 and b < 80: return "orange"
    if g > 110 and r < 90 and b < 110: return "green"
    if r > 130 and g < 60 and b < 60: return "red"
    if 35 <= b <= 90 and abs(r - g) < 20 and r < 80: return "grey"
    return f"rgb{p}"

im = Image.open(sys.argv[1]).convert("RGB")
w, h = im.size
want = dict(kv.split("=") for kv in sys.argv[2].split(","))
got = {}
for label, y in zip("ABCD", (0.28, 0.48, 0.68, 0.88)):
    # A vertical strip across the option: the most common known colour wins, text pixels are ignored
    seen = [name(im.getpixel((int(w * 0.975), int(h * (y + d / 100))))) for d in range(-6, 7)]
    known = [c for c in seen if not c.startswith("rgb")]
    got[label] = max(set(known), key=known.count) if known else seen[len(seen) // 2]
line = ",".join(f"{k}={got[k]}" for k in "ABCD")
bad = [k for k, v in want.items() if got[k] != v]
print(("ok   " if not bad else "FAIL ") + sys.argv[1].rsplit("/", 1)[-1] + ": " + line + ("" if not bad else f"  (expected {sys.argv[2]})"))
sys.exit(1 if bad else 0)
