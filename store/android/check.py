#!/usr/bin/env python3
"""Count the Play listing's fields in listing.md against Play's limits, and
check the graphics are the sizes Play takes. Exits 1 on anything over."""
import re
import struct
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
LIMITS = {"App name": 30, "Short description": 80, "Full description": 4000}
# The founder's writing rules: no em or en dashes anywhere public.
BANNED = ["\u2014", "\u2013"]


def fields(text):
    out = {}
    for name in LIMITS:
        m = re.search(r"## " + re.escape(name) + r".*?\n```\n(.*?)\n```", text, re.S)
        if not m:
            sys.exit(f"listing.md has no {name} block")
        out[name] = m.group(1)
    return out


def png_size(path):
    with open(path, "rb") as f:
        head = f.read(33)
    if head[:8] != b"\x89PNG\r\n\x1a\n":
        sys.exit(f"{path} is not a PNG")
    w, h = struct.unpack(">II", head[16:24])
    return w, h, head[25]


def main():
    bad = False
    for name, value in fields((HERE / "listing.md").read_text()).items():
        n = len(value)
        ok = n <= LIMITS[name]
        bad |= not ok
        print(f"{'ok ' if ok else 'OVER'} {name}: {n}/{LIMITS[name]}")
        for d in BANNED:
            if d in value:
                bad = True
                print(f"OVER {name}: has a dash the style rules forbid")
    want = {"graphics/icon-512.png": (512, 512), "graphics/feature-graphic-1024x500.png": (1024, 500)}
    for rel, size in want.items():
        w, h, colour = png_size(HERE / rel)
        ok = (w, h) == size and (rel.endswith("icon-512.png") is False or colour == 6)
        bad |= not ok
        print(f"{'ok ' if ok else 'BAD '} {rel}: {w}x{h}")
    shots = sorted((HERE / "screenshots").glob("phone-*.png"))
    for s in shots:
        w, h, _ = png_size(s)
        long, short = max(w, h), min(w, h)
        # Play: each side 320 to 3840 px, the long side at most twice the short.
        ok = 320 <= short and long <= 3840 and long <= 2 * short
        bad |= not ok
        print(f"{'ok ' if ok else 'BAD '} {s.name}: {w}x{h}")
    if not 2 <= len(shots) <= 8:
        bad = True
        print(f"BAD  {len(shots)} phone screenshots (Play takes 2 to 8)")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
