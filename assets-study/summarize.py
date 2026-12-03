"""Condense a per-variant results table (work/reduce.md, formats.md, codecs.md) into one table for
the set: sizes summed, errors as the median over the variants, picture PSNR as median (worst).

    python summarize.py work/reduce.md"""
import sys, statistics, collections

text = open(sys.argv[1]).read()
rows = collections.OrderedDict()
head = None
n = 0
for block in text.split("### ")[1:]:
    n += 1
    for line in block.split("\n"):
        c = [x.strip() for x in line.split("|")]
        if len(c) < 12 or c[1] == "---":
            continue
        if c[1] == "option":
            head = c
            continue
        label = c[1].split(" (colour")[0]
        rows.setdefault(label, []).append(c)
num = lambda s: float(s) if s not in ("", "---") else None
print(f"{n} variants. Sizes summed over them; errors: the median; pictures: median (worst) dB.\n")
print("| option | BC MB | " + " | ".join(head[4:10]) + " | " + " | ".join(h.replace(" dB", "") for h in head[10:-1]) + " |")
print("|" + "---|" * (1 + 1 + 6 + len(head[10:-1])))
for label, rs in rows.items():
    if len(rs) != n:
        label += f" ({len(rs)} of {n})"
    disk = [num(r[2]) for r in rs]
    out = [label, f"{sum(d for d in disk if d is not None):.1f}" if disk[0] is not None else ""]
    for k in range(4, 10):
        v = [num(r[k]) for r in rs]
        out.append(f"{statistics.median(v):.2f}" if v[0] is not None else "")
    for k in range(10, len(head) - 1):
        v = [num(r[k]) for r in rs]
        out.append(f"{statistics.median(v):.0f} ({min(v):.0f})".replace("99 (99)", "same"))
    print("| " + " | ".join(out) + " |")
