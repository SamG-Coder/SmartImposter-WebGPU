"""Compare two debug-view pictures over the crowns seen against the sky.

    python tools/march_sky.py A B GROUND [GROUND_B]

In the debug views both renderers paint the sky one constant colour, so where the background
is sky the two pictures have the same background and any difference is the plants': their
outline, how much sky the crowns let through, and their colour. GROUND is a run with no plants
(`--mo only:99`) in the same view: a pixel is the sky's where GROUND shows the sky colour.
Counted are the sky pixels where A or B is not sky (a crown in either). Prints the mean absolute
difference there, the share of those pixels, and the mean "sky through the crown" of each
picture (0: opaque, 1: all sky), along the line from the sky colour to the crown's colour.
"""
import sys

import numpy as np
from PIL import Image


def load(p):
    return np.asarray(Image.open(p).convert("RGB"), np.float32)


a, b, g = sys.argv[1:4]
SKY = np.array([89.0, 115.0, 153.0], np.float32)
rows = []
for st in ["floor", "canopy", "ridge", "aerial", "high", "far"]:
    A, B, G = load(f"{a}/{st}.png"), load(f"{b}/{st}.png"), load(f"{g}/{st}.png")
    sky = np.abs(G - SKY).max(2) <= 1.0
    crown = sky & ((np.abs(A - SKY).max(2) > 2.0) | (np.abs(B - SKY).max(2) > 2.0))
    if crown.sum() < 500:
        continue
    d = np.abs(A - B)[crown].mean()
    # how far from the sky towards a dark crown, by the blue channel (the sky's brightest)
    ta = (A[..., 2][crown] / SKY[2]).mean()
    tb = (B[..., 2][crown] / SKY[2]).mean()
    rows.append(d)
    print(f"  {st:<8} pixels {crown.sum():8d}  diff {d:6.3f}  signed {np.round((A - B)[crown].mean(0), 2)}  blue/sky A {ta:.3f} B {tb:.3f}")
print(f"  mean diff {np.mean(rows):.3f}")
