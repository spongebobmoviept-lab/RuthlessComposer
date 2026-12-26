#!/usr/bin/env python3
"""Pack the public IEEE maker lists (oui.csv, mam.csv, oui36.csv) into data/oui.txt.gz.
Usage: pack_oui.py <folder with the three csv files> <out>
Format: one line per maker, "name<TAB>prefix prefix ...", gzip. Prefixes are 6, 7 or 9 hex digits."""
import csv, gzip, re, sys
from collections import defaultdict
src, out = sys.argv[1:3]
TAIL = re.compile(r"[\s,]*\b(co\.?,?\s*ltd\.?|corporation|corp\.?|incorporated|inc\.?|limited|ltd\.?|l\.?l\.?c\.?|gmbh(?:\s*&\s*co\.?\s*kg)?|company|co\.?|b\.?v\.?|s\.?r\.?l\.?|s\.?p\.?a\.?|a/s|ab|oy|ag|pte\.?|pty\.?|s\.?a\.?|plc)\.?$", re.I)
def short(n):
    n = " ".join(n.split()).strip(" ,.")
    for _ in range(4):
        m = TAIL.sub("", n).strip(" ,.")
        if m == n or len(m) < 2: break
        n = m
    if len(n) > 4 and n.isupper(): n = " ".join(w if len(w) <= 3 else w.capitalize() for w in n.split())
    return n
names = defaultdict(set)
for f in ("oui.csv", "mam.csv", "oui36.csv"):
    with open(f"{src}/{f}", encoding="utf-8", newline="") as h:
        for r in csv.DictReader(h):
            p = r["Assignment"].strip().upper(); n = short(r["Organization Name"])
            if re.fullmatch(r"[0-9A-F]{6}|[0-9A-F]{7}|[0-9A-F]{9}", p) and n and n != "IEEE Registration Authority": names[n].add(p)
text = "".join(f"{n}\t{' '.join(sorted(v))}\n" for n, v in sorted(names.items()))
with open(out, "wb") as h, gzip.GzipFile(fileobj=h, mode="wb", compresslevel=9, mtime=0) as g: g.write(text.encode())
print(len(names), "makers", sum(map(len, names.values())), "prefixes")
