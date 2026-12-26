#!/usr/bin/env python3
"""Makes data/places.tsv.gz out of the lists of geonames.org (CC BY 4.0): python3 pack.py <folder with x-US/US.txt ...>.
One line a place: country, postal code (or nothing), town, state, state code, latitude, longitude, people (cities only)."""
import gzip, os, sys
d = sys.argv[1]
out, seen = [], set()
for c in "US PR VI GU AS MP CA GB IE AU NZ MX".split():
    for l in open(f"{d}/x-{c}/{c}.txt", encoding="utf-8"):
        f = l.rstrip("\n").split("\t")
        if not f[9] or not f[10]: continue
        key = (c, f[1]) if c == "MX" else (c, f[1], f[2])
        if key in seen: continue
        seen.add(key)
        # Canada's names carry the parts of the town in brackets.
        out.append([c, f[1], f[2].split(" (")[0] if c == "CA" else f[2], f[3], f[4], f"{float(f[9]):.4f}", f"{float(f[10]):.4f}", ""])
for l in open(f"{d}/x-cities5000/cities5000.txt", encoding="utf-8"):
    f = l.rstrip("\n").split("\t")
    out.append([f[8], "", f[1], "", f[10] if f[8] in ("US", "CA") and not f[10].isdigit() else "", f"{float(f[4]):.4f}", f"{float(f[5]):.4f}", f[14]])
here = os.path.dirname(os.path.abspath(__file__))
with gzip.GzipFile(f"{here}/data/places.tsv.gz", "wb", 9, mtime=0) as z: z.write("\n".join("\t".join(r) for r in out).encode())
print(len(out), "places,", os.path.getsize(f"{here}/data/places.tsv.gz") // 1024, "KB")
