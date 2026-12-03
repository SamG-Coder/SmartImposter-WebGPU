"""Sizes of pack recipes from the measured compressed size of every (variant, image, level)
stream (work/lossless*.tsv, written by `assets-study lossless` / `lossless-species`).

    python recipes.py [work/lossless.tsv]

Disk: the BC blocks with their fields split, under brotli -11 (and zstd -19). GPU: the BC
blocks as they are. A recipe is the set of (image, level) streams it ships; "views" scales the
whole pack by the share of frames kept (frames are the same size, so their bytes are near enough
proportional)."""
import sys, csv, collections

path = sys.argv[1] if len(sys.argv) > 1 else "work/lossless.tsv"
rows = list(csv.DictReader(open(path), delimiter="\t"))
# (variant, img, level) -> raw, brotli, zstd   (form 1 = fields split; codec 4 = brotli -11, 1 = zstd -19)
raw, br, zs = {}, {}, {}
for r in rows:
    k = (r["variant"], int(r["img"]), int(r["level"]))
    raw[k] = int(r["raw"])
    if r["form"] == "1" and r["codec"] == "4":
        br[k] = int(r["bytes"])
    if r["form"] == "1" and r["codec"] == "1":
        zs[k] = int(r["bytes"])
variants = sorted({k[0] for k in raw})

# images: 0 albedo+AO, 1 normal, 2 depth+coverage, 3 visibility (its level L is the atlas's L+1)
RECIPES = [
    ("A. everything, as the cache", lambda i, l: True, 1.0),
    ("B. albedo+AO and normal from level 1; depth+coverage and visibility whole", lambda i, l: not (i in (0, 1) and l == 0), 1.0),
    ("C. as B, visibility from its level 1 too", lambda i, l: not (i in (0, 1, 3) and l == 0), 1.0),
    ("D. levels 1 and up (half resolution)", lambda i, l: l >= 1, 1.0),
    ("E. levels 2 and up (quarter resolution: the engine's base atlas)", lambda i, l: l >= 2, 1.0),
    ("F. levels 3 and up (eighth resolution)", lambda i, l: l >= 3, 1.0),
    ("G. levels 3 and up, 36 of 144 views", lambda i, l: l >= 3, 0.25),
    ("H. levels 3 and up, 16 of 144 views", lambda i, l: l >= 3, 16 / 144),
]

def size(table, keep, share, names):
    return share * sum(v for (n, i, l), v in table.items() if n in names and keep(i, l))

def table(names, title):
    print(f"\n{title}: {len(names)} variants\n")
    print("| recipe | brotli -11 MB | zstd -19 MB | GPU MB (BC) |")
    print("|---|---|---|---|")
    for label, keep, share in RECIPES:
        print(f"| {label} | {size(br, keep, share, names) / 1e6:.1f} | {size(zs, keep, share, names) / 1e6:.1f} | {size(raw, keep, share, names) / 1e6:.1f} |")

table(variants, "All variants in " + path)
by = collections.defaultdict(list)
for v in variants:
    by[v.rsplit("_", 1)[0]].append(v)
if len(by) < len(variants):
    print("\nPer species (recipe A / B / D, brotli -11 MB):\n")
    print("| species | variants | A | B | D | GPU MB (A) |")
    print("|---|---|---|---|---|---|")
    for s, vs in by.items():
        a, b, d = (size(br, RECIPES[k][1], 1.0, vs) / 1e6 for k in (0, 1, 3))
        print(f"| {s} | {len(vs)} | {a:.1f} | {b:.1f} | {d:.1f} | {size(raw, RECIPES[0][1], 1.0, vs) / 1e6:.0f} |")
print("\nPer variant (recipe A / B / C / D / E, brotli -11 MB):\n")
print("| variant | A | B | C | D | E | GPU MB (A) |")
print("|---|---|---|---|---|---|---|")
for v in variants:
    c = [size(br, RECIPES[k][1], 1.0, [v]) / 1e6 for k in range(5)]
    print(f"| {v} | " + " | ".join(f"{x:.2f}" for x in c) + f" | {size(raw, RECIPES[0][1], 1.0, [v]) / 1e6:.1f} |")
