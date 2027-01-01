#!/usr/bin/python3
"""colors.py IMAGE EXPECT - check the colours of the four answer options on a board screenshot.

EXPECT is like "A=red,B=green,C=grey,D=grey". The four options are the column on the right of the board
(the layout of the web board at 16:9); every option is sampled in a vertical strip near its right edge.
Print the found colours; exit code 1 when they differ.
"""
import sys
from collections import Counter
from PIL import Image


def name(p):
    r, g, b = p
    # The board's .wrong gradient runs from #ce2013 to #770e06;
    # .active runs from #e26f1d to #c73b1c. Their red ranges overlap,
    # but their green ranges are disjoint. Never classify wrong red as active orange.
    if r > 110 and g < 50 and b < 60:
        return "red"
    if r > 150 and 50 <= g < 140 and b < 80:
        return "orange"
    if g > 110 and r < 90 and b < 110:
        return "green"
    if 35 <= b <= 90 and abs(r - g) < 20 and r < 80:
        return "grey"
    return f"rgb{p}"


def read_colors(im):
    w, h = im.size
    got = {}
    for label, y in zip("ABCD", (0.28, 0.48, 0.68, 0.88)):
        # A vertical strip across the option: the most common known colour wins; text pixels are ignored.
        seen = [name(im.getpixel((int(w * 0.975), int(h * (y + d / 100))))) for d in range(-6, 7)]
        known = [c for c in seen if not c.startswith("rgb")]
        got[label] = Counter(known).most_common(1)[0][0] if known else seen[len(seen) // 2]
    return got


def main():
    im = Image.open(sys.argv[1]).convert("RGB")
    want = dict(kv.split("=") for kv in sys.argv[2].split(","))
    got = read_colors(im)
    line = ",".join(f"{k}={got[k]}" for k in "ABCD")
    bad = [k for k, v in want.items() if got[k] != v]
    print(("ok   " if not bad else "FAIL ") + sys.argv[1].rsplit("/", 1)[-1] + ": " + line + ("" if not bad else f"  (expected {sys.argv[2]})"))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
