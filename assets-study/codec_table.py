"""The codec experiment's per-variant tables (work/codecs_<variant>.md) side by side."""
import sys, collections
names = sys.argv[1:]
rows = collections.OrderedDict()
for n in names:
    for line in open(f"work/codecs_{n}.md"):
        c = [x.strip() for x in line.split("|")]
        if len(c) < 12 or c[1] in ("option", "---") or "noise floor" in c[1]:
            if len(c) >= 12 and "noise floor" in c[1]:
                rows.setdefault("(noise floor)", {})[n] = ("", c[10], c[11], c[12])
            continue
        label = c[1].split(" (colour")[0].replace(", then BC", "")
        rows.setdefault(label, {})[n] = (c[2], c[10], c[11], c[12])
short = lambda n: n.replace("Tree_", "").replace("Shrub_", "").split("_01")[0].replace("_Forest", "").replace("_", " ").lower()
print("| level 0 as | " + " | ".join(f"{short(n)}: disk MB | L-1 | L0 | L0.4" for n in names) + " |")
print("|---|" + "---|---|---|---|" * len(names))
for label, d in rows.items():
    print(f"| {label} | " + " | ".join(" | ".join(d.get(n, ("", "", "", ""))) for n in names) + " |")
