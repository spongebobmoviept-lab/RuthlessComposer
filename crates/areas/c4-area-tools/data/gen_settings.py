#!/usr/bin/env python3
"""Makes settings.json: the name, unit and words of every setting a device keeps in its stored state, as the page of the
device shows them. They stand in one table, `PAGES` of ../../c4-area-system/src/setup.rs; run this again after a change
there. Compare uses it (../src/stored.rs), so that a difference reads like the page where it is changed."""
import json, pathlib, re

here = pathlib.Path(__file__).resolve().parent
s = (here / "../../c4-area-system/src/setup.rs").resolve().read_text()
named = {}
for m in re.finditer(r"const (\w+): (?:Kind = (?:Pick|Said)\(|&\[\(&str, &str\)\] =\s*)&\[(.*?)\]\)?;", s, re.S):
    named[m[1]] = m[2]

def words(src):
    out = {}
    for t in re.findall(r"\(((?:\s*\"(?:[^\"\\]|\\.)*\"\s*,?)+)\)", src or ""):
        p = re.findall(r"\"((?:[^\"\\]|\\.)*)\"", t)
        if len(p) >= 2:
            out[p[0]] = p[-1]
    return out

pages = s[s.index("pub const PAGES"):]
pages = pages[:pages.index("\n];")]
rows = {}
starts = [m.start() for m in re.finditer(r"\b(?:f|circuit)\(\s*\"", pages)] + [len(pages)]
for a, b in zip(starts, starts[1:]):
    one = pages[a:b]
    m = re.match(r"(f|circuit)\(\s*\"([^\"]+)\",\s*\"([^\"]+)\"(.*)", one, re.S)
    kind, tag, label, rest = m[1], m[2], m[3], m[4]
    args = re.match(r",\s*\"[^\"]*\",\s*\"[^\"]*\",\s*\"[^\"]*\",\s*(.*)" if kind == "f" else r",\s*\"[^\"]*\",\s*(.*)", rest, re.S)[1]
    unit = re.search(r"\.unit\(\"([^\"]*)\"\)", rest)
    row = {"label": label}
    if unit: row["unit"] = unit[1].split(",")[0]
    if kind == "circuit" and args.startswith("AMPS"): row["unit"] = "A"
    k = re.match(r"(\w+)(?:\((&\[.*?\]|\w+))?", args, re.S)
    if k[1] == "Read": continue  # only shown
    if k[1] in ("Secret", "Login"): row["secret"] = True
    w = words(k[2]) if (k[2] or "").startswith("&[") else words(named.get(k[2] or k[1], "")) if k[1] in ("Pick", "Said") or k[1] in named else {}
    if w: row["words"] = w
    if k[1] in ("Warmth", "Degrees"): row["tenths"] = k[1]
    if k[1] == "Preset": row["preset"] = True
    if k[1] == "Numbered": row["numbered"] = re.match(r"Numbered\(\"([^\"]+)\", (\d+)", args).groups()
    rows.setdefault(tag, row)
# The rows of a light's Brightness and Rates tabs and the settings of a room stand in detail.rs.
d = (here / "../../c4-area-system/src/detail.rs").resolve().read_text()
for tag, _, unit, label in re.findall(r"\(\"([A-Z_]+)\", \"([A-Z]+)\", \"([^\"]*)\", \"([^\"]+)\"\)", d[d.index("LIGHT_FIELDS"):d.index("pub(crate) fn room_values")]):
    rows.setdefault(tag, {"label": label, "unit": unit})
(here / "settings.json").write_text(json.dumps(rows, indent=0, ensure_ascii=False, sort_keys=True) + "\n")
print(len(rows), "settings")
