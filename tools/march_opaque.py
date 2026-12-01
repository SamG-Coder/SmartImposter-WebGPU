"""Compare the march with the desktop on the crowns' opaque pixels only.

    python tools/march_opaque.py RUN BLACK REF

RUN: a march run of a debug view; BLACK: the same with `black:1` (sky and ground cleared to
black before the plants); REF: the desktop's pictures of the same view. A pixel is opaque where
RUN and BLACK agree to within 1 level and BLACK is not black: no ground shows through the
crown there in the march's mean, so the harness's stand-in ground does not enter the
comparison. (The desktop's ground could still show through there if its crown were thinner:
that is part of what is measured.) Prints, per station, the share of such pixels, the mean
absolute difference over them, and the mean signed difference per channel.
"""
import sys

import numpy as np
from PIL import Image


def load(p):
    return np.asarray(Image.open(p).convert("RGB"), np.float32)


run, black, ref = sys.argv[1:4]
tot = []
for st in ["floor", "canopy", "ridge", "aerial", "high", "far"]:
    w, b, d = load(f"{run}/{st}.png"), load(f"{black}/{st}.png"), load(f"{ref}/{st}.png")
    m = (np.abs(w - b).max(2) <= 1.0) & (b.max(2) > 8.0)
    diff = np.abs(w - d)[m].mean()
    tot.append(diff)
    print(f"  {st:<8} opaque {m.mean():.3f}  diff {diff:6.3f}  signed {np.round((w - d)[m].mean(0), 2)}")
print(f"  mean diff {np.mean(tot):.3f}")
