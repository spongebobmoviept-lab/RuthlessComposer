#!/usr/bin/env python3
"""Zigbee decoder parity: build one protobuf message of every type in
coverage/zigbee-schema.json, decode it with the Python engine (engine/c4zigbee.py) and
store bytes + result. tests/zigbee_parity.rs decodes the same bytes in Rust and compares.

Also keeps data/zigbee-schema.json (the copy built into the crate) equal to the coverage
file.  Run with --check to verify both without writing."""
import json, os, random, struct, sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "../../../.."))
sys.path.insert(0, os.path.join(ROOT, "engine"))
import c4zigbee  # noqa: E402

SCHEMA = c4zigbee.SCHEMA
SRC = os.path.join(ROOT, "coverage/zigbee-schema.json")
COPY = os.path.join(HERE, "../data/zigbee-schema.json")
OUT = os.path.join(HERE, "fixtures/zigbee_parity.json")
VARINT = {"uint32", "uint64", "int32", "int64", "sint32", "sint64", "bool"}


def enc(n):
    o = b""
    while True:
        n, x = n >> 7, n & 127
        o += bytes([x | (128 if n else 0)])
        if not n: return o


def key(num, wt): return enc(num << 3 | wt)


def varint_value(t, r):
    if t == "bool": return r.choice([0, 1])
    if t in ("int32", "int64"): return r.choice([0, 1, 300, (1 << 64) - 5, (1 << 31) - 1])
    if t in ("sint32", "sint64"): return r.choice([0, 1, 2, 3, 4001])
    if "enum" in SCHEMA.get(t, {}): return r.choice(list(SCHEMA[t]["enum"].values()) + [977])
    return r.choice([0, 1, 127, 128, 70000, (1 << 32) - 1] + ([(1 << 64) - 1] if t == "uint64" else []))


def one(t, r, depth):
    """(wire type, bytes) for one value of declared type t."""
    if t in VARINT or "enum" in SCHEMA.get(t, {}): return 0, enc(varint_value(t, r))
    if t == "fixed64": return 1, struct.pack("<Q", r.choice([0, 1, 0x000FFF0000AB1234, (1 << 64) - 1]))
    if t == "double": return 1, struct.pack("<d", r.choice([0.0, 1.5, -273.15, 1e100]))
    if t == "fixed32": return 5, struct.pack("<I", r.choice([0, 7, (1 << 32) - 1]))
    if t == "float": return 5, struct.pack("<f", r.choice([0.0, 0.5, -3.25, 1e10]))
    if t == "string":
        b = r.choice(["", "plain", "caf\u00e9 \u2603", "a_b"]).encode()
        return 2, enc(len(b)) + b
    if "fields" in SCHEMA.get(t, {}):
        b = message(t, r, depth + 1) if depth < 3 else b""
        return 2, enc(len(b)) + b
    b = bytes(r.randrange(256) for _ in range(r.choice([0, 1, 8])))     # bytes, Timestamp, Any, unknown
    return 2, enc(len(b)) + b


def message(t, r, depth=0):
    out = b""
    for name, f in SCHEMA[t]["fields"].items():
        if r.random() < 0.15: continue
        ft, rep = f["type"], f.get("repeated")
        numeric = ft in VARINT or "enum" in SCHEMA.get(ft, {}) or ft in ("fixed64", "double", "fixed32", "float")
        if rep and numeric and r.random() < 0.6:                          # packed
            body = b"".join(one(ft, r, depth)[1] for _ in range(r.choice([0, 1, 3])))
            out += key(f["n"], 2) + enc(len(body)) + body
            continue
        for _ in range(r.choice([1, 2, 3]) if rep else 1):
            wt, b = one(ft, r, depth)
            out += key(f["n"], wt) + b
    if r.random() < 0.3:                                                  # fields the schema does not know
        out += key(900, 0) + enc(42) + key(901, 2) + enc(3) + b"\x01\x02\x03" + key(902, 5) + struct.pack("<I", 9)
    return out


def build():
    r = random.Random(4)
    cases = []
    for t in sorted(k for k, v in SCHEMA.items() if "fields" in v):
        for _ in range(3):
            b = message(t, r)
            cases.append({"type": t, "hex": b.hex(), "want": c4zigbee.decode(t, b)})
    anys = []
    for t in ("c4.z3pb.BindRequest", "no.such.Type"):
        b = message(t, r) if t in SCHEMA else b"\x08\x05"
        url = ("type.googleapis.com/" + t).encode()
        a = b"\x0a" + enc(len(url)) + url + b"\x12" + enc(len(b)) + b
        name, want = c4zigbee.decode_any(a)
        anys.append({"hex": a.hex(), "type": name, "want": want})
    return {"cases": cases, "any": anys}


def main():
    check = "--check" in sys.argv
    src = open(SRC).read()
    data = json.dumps(build(), ensure_ascii=True, sort_keys=True, separators=(",", ":")) + "\n"
    if check:
        ok = open(COPY).read() == src and open(OUT).read() == data
        print("zigbee fixtures and schema copy are up to date" if ok else "STALE: run tests/gen_zigbee_fixtures.py")
        sys.exit(0 if ok else 1)
    open(COPY, "w").write(src)
    open(OUT, "w").write(data)
    d = json.loads(data)
    print(f"wrote {len(d['cases'])} messages of {len(set(c['type'] for c in d['cases']))} types, {len(d['any'])} envelopes")


if __name__ == "__main__":
    main()
