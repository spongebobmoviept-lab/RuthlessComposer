#!/usr/bin/env python3
"""Stands in for iw and nmcli inside the made-up house, so that nothing there ever uses the real
Wi-Fi. Every name and address is made up. The strength moves a little with the time."""
import math, sys, time

now = time.time()
def dbm(base, n): return round(base + 2.5 * math.sin(now / 3 + n) + 1.5 * math.sin(now / 1.3 + 2 * n))
A = "24:5a:4c:20:00:0"; B = "d4:6a:91:20:01:0"
# mac, name, MHz, width, first and second middle, strength, joined, standard, security, busy of 255, devices
ALL = [
    (A + "1", "Example Home", 2412, 20, 0, 0, -46, 0, 6, "PSK SAE", 63, 9),
    ("26:5a:4c:20:00:01", "Example Devices", 2412, 20, 0, 0, -47, 0, 6, "PSK", 63, 21),
    (B + "3", "Example Home", 2462, 20, 0, 0, -63, 0, 6, "PSK SAE", 40, 4),
    ("10:59:32:20:00:02", "Neighbour", 2437, 40, "below", 0, -71, 0, 4, "PSK", 101, 7),
    ("30:cd:a7:20:00:05", "Printer setup", 2437, 20, 0, 0, -66, 0, 4, "", None, None),
    ("a8:5e:45:20:00:09", "Caf\\xc3\\xa9 Example", 2422, 20, 0, 0, -84, 0, 4, "PSK", None, None),
    ("aa:5e:45:20:00:0a", "\\x00\\x00\\x00\\x00", 2462, 20, 0, 0, -79, 0, 5, "PSK", None, None),
    (A + "5", "Example Home", 5180, 80, 42, 0, -52, 1, 6, "PSK SAE", 28, 14),
    (B + "5", "Example Home", 5745, 80, 155, 0, -68, 0, 6, "PSK SAE", 12, 3),
    ("10:59:32:20:00:06", "Neighbour", 5220, 80, 42, 0, -80, 0, 5, "PSK", None, None),
    ("a0:63:91:20:00:07", "Example Theater", 5500, 160, 106, 114, -70, 0, 5, "PSK", 5, 1),
    (A + "9", "Example Home", 6135, 160, 39, 47, -59, 0, 7, "SAE", 2, 2),
]
who, args = sys.argv[1], sys.argv[2:]
if who == "iw" and args == ["dev"]:
    print("phy#0\n\tUnnamed/non-netdev interface\n\t\twdev 0x2\n\tInterface wlan0\n\t\tifindex 3\n\t\ttype managed")
elif who == "iw" and args[2:4] == ["scan", "dump"]:
    for i, (mac, name, mhz, width, m1, m2, base, joined, std, sec, busy, count) in enumerate(ALL):
        o = [f"BSS {mac}(on wlan0){' -- associated' if joined else ''}", f"\tfreq: {mhz}.0", "\tcapability: ESS" + (" Privacy" if sec else ""), f"\tsignal: {dbm(base, i)}.00 dBm", "\tlast seen: 90 ms ago", f"\tSSID: {name}"]
        if sec: o += ["\tRSN:\t * Version: 1", f"\t\t * Authentication suites: {sec}"]
        if busy is not None: o += ["\tBSS Load:", f"\t\t * station count: {count}", f"\t\t * channel utilisation: {busy}/255"]
        o += ["\tHT capabilities:"] if mhz < 5925 else []
        if m1 == "below": o += ["\tHT operation:", "\t\t * secondary channel offset: below"]
        if 5000 < mhz < 5925: o += ["\tVHT capabilities:", "\tVHT operation:", f"\t\t * channel width: 1 (80 MHz)", f"\t\t * center freq segment 1: {m1}", f"\t\t * center freq segment 2: {m2}"]
        if std >= 6: o += ["\tHE capabilities:"]
        if mhz > 5925: o += ["\tHE Operation:", "\t\t6 GHz Operation Information: 0x", "\t\t\tChannel Width: 80+80 or 160 MHz", f"\t\t\tCenter Frequency Segment 0: {m1}", f"\t\t\tCenter Frequency Segment 1: {m2}"]
        if std >= 7: o += ["\tEHT capabilities:"]
        print("\n".join(o))
elif who == "nmcli" and "list" in args:
    for i, (mac, name, mhz, width, m1, m2, base, joined, std, sec, busy, count) in enumerate(ALL):
        mac = mac.upper().replace(":", "\\:")
        print(f"{'*' if joined else ' '}:{mac}:0:{mhz} MHz:{width} MHz:{max(0, min(100, 100 - round((-40 - dbm(base, i)) / 0.6)))}:{'WPA2' if sec else ''}:{'' if 'x00' in name else 'Example'}")
elif who == "nmcli" and args[:2] == ["radio", "wifi"]: print("enabled")
elif who == "nmcli" and "DEVICE,TYPE" in args: print("wlan0:wifi")
else: sys.exit(1)
