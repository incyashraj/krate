#!/usr/bin/env python3
"""Judge the iOS Player's own measurements of a page (IC-1014).

The Player launched with `-measure -screen <page>` prints, three seconds
after the page is up, one `measure[<page>]: ...` line per key view: the
window, every identified view's frame in window points, each tap target's
touch size, any one-line label too narrow for its own text, and the large
titles. This reads those lines (a console log, from stdin or files) and
fails on what a person would see as broken:

  - a box that runs past the screen's left or right edge (one in a row
    that scrolls sideways, marked "sideways", is meant to);
  - a tap target smaller than Apple's 44 x 44 points;
  - a one-line label cut short (its text needs more width than it has);
  - a large title that runs off the screen;
  - a list's last row hidden under the tab bar when the list is scrolled
    to its end (`-bottom` prints `lastrow` beside `tabbar`);
  - a list cell off the large title's leading edge (one leading edge);
  - sign-in sheet parts (`sheet:*`, `tap:sheet-*`) that do not share one
    leading edge (the mark and the done mark are centred on purpose);
  - a sheet part or the fine print that runs below the screen.

Usage:
  xcrun simctl launch --console-pty <device> tech.krate.player -measure \\
      -screen account ... | python3 scripts/check-ios-layout.py
  python3 scripts/check-ios-layout.py console-se.txt console-pro.txt
  python3 scripts/check-ios-layout.py --self-test
"""

import re
import sys

LINE = re.compile(r"measure\[(?P<page>[^\]]*)\]: (?P<rest>.*)")
NUM = r"(-?\d+(?:\.\d+)?)"
BOX = re.compile(rf"^(?P<id>\S+) {NUM} {NUM} {NUM} {NUM}(?: hit {NUM} {NUM})?(?: sideways)?(?: text .*)?$")
MIN_TAP = 44.0
SLACK = 0.5


def judge(lines):
    """Findings, one string each, for the measure lines in `lines`."""
    found = []
    screens = {}
    heights = {}
    titles = {}
    cells = {}
    tabbar = {}
    lastrow = {}
    sheet = {}
    for raw in lines:
        m = LINE.search(raw)
        if not m:
            continue
        page, rest = m.group("page"), m.group("rest")
        if rest.startswith("screen "):
            parts = rest.split()
            screens[page] = float(parts[1])
            heights[page] = float(parts[2])
            continue
        width = screens.get(page)
        if rest.startswith("clipped "):
            text = rest.split(" text ", 1)[-1]
            found.append(f"{page}: \"{text}\" is cut short ({rest.split(' text ')[0]})")
            continue
        if rest.startswith("bar "):
            continue
        b = BOX.match(rest)
        if not b:
            continue
        ident = b.group("id")
        x, y, w, h = (float(b.group(i)) for i in range(2, 6))
        if ident == "cell":
            cells.setdefault(page, []).append((x, y))
            continue
        if ident == "tabbar":
            tabbar[page] = y
            continue
        if ident == "lastrow":
            lastrow[page] = y + h
            continue
        if ident == "title":
            titles.setdefault(page, x)
        if (ident.startswith(("sheet:", "tap:sheet-")) and ident not in ("sheet:mark", "sheet:done")) or ident == "fineprint":
            sheet.setdefault(page, []).append((ident, x, y + h))
        sideways = rest.endswith(" sideways")
        if width is not None and ident != "title" and not sideways and (x < -SLACK or x + w > width + SLACK):
            found.append(f"{page}: {ident} runs past the screen (x {x:.1f}, width {w:.1f}, screen {width:.1f})")
        if ident == "title" and width is not None and x + w > width + SLACK:
            found.append(f"{page}: the title runs off the screen ({rest})")
        if b.group(6) is not None:
            hw, hh = float(b.group(6)), float(b.group(7))
            if hw < MIN_TAP - SLACK or hh < MIN_TAP - SLACK:
                found.append(f"{page}: {ident} is {hw:.0f} x {hh:.0f} to tap, under {MIN_TAP:.0f} x {MIN_TAP:.0f}")
    for page, bottom in lastrow.items():
        if page in tabbar and bottom > tabbar[page] + SLACK:
            found.append(f"{page}: the last row ends at {bottom:.1f}, under the tab bar at {tabbar[page]:.1f}")
    for page, xs in cells.items():
        if page in titles:
            off = sorted({round(x, 1) for x, _ in xs if abs(x - titles[page]) > 1.0})
            if off:
                found.append(f"{page}: cells at x {off} are off the title's leading edge {titles[page]:.1f}")
    for page, parts in sheet.items():
        edges = {}
        for ident, x, bottom in parts:
            if ident != "fineprint":
                edges.setdefault(round(x), []).append(ident)
            if page in heights and bottom > heights[page] + SLACK:
                found.append(f"{page}: {ident} ends at {bottom:.1f}, below the screen ({heights[page]:.1f})")
        if len(edges) > 1:
            found.append(f"{page}: sheet parts sit on {len(edges)} leading edges: " + "; ".join(f"x {k}: {', '.join(v)}" for k, v in sorted(edges.items())))
    return found, sorted(screens)


def self_test():
    good = [
        "measure[account]: screen 375.0 667.0 margin 16.0",
        "measure[account]: tap:signin 16.0 300.0 343.0 50.0 hit 343.0 50.0",
        "measure[account]: title 16.0 96.0 200.0 41.0 text Account",
    ]
    found, pages = judge(good)
    assert found == [] and pages == ["account"], found
    bad = good + [
        "measure[account]: tap:small 16.0 400.0 30.0 30.0 hit 30.0 30.0",
        "measure[account]: card 10.0 500.0 380.0 80.0",
        "measure[account]: clipped 16.0 600.0 100.0 20.0 need 140.0 text Delete account",
        "noise that is not a measure line",
    ]
    found, _ = judge(bad)
    assert len(found) == 3, found
    assert any("tap:small is 30 x 30" in f for f in found), found
    assert any("card runs past the screen" in f for f in found), found
    assert any('"Delete account" is cut short' in f for f in found), found
    # A chip in a row that scrolls sideways may run past the edge.
    found, _ = judge(good + ["measure[account]: chip:media 353.0 300.0 71.5 44.0 hit 71.5 44.0 sideways"])
    assert found == [], found
    # A large title that runs off the screen.
    found, _ = judge(good + ["measure[account]: title 16.0 96.0 400.0 41.0 text A very long title"])
    assert len(found) == 1 and "title runs off" in found[0], found
    # A line from a page whose screen line never came is still read.
    found, _ = judge(["measure[x]: tap:a 0.0 0.0 20.0 20.0 hit 20.0 20.0"])
    assert len(found) == 1, found
    # The last row under the tab bar, and clear of it.
    found, _ = judge(good + ["measure[account]: tabbar 0.0 584.0 375.0 83.0", "measure[account]: lastrow 16.0 560.0 343.0 53.0"])
    assert len(found) == 1 and "under the tab bar" in found[0], found
    found, _ = judge(good + ["measure[account]: tabbar 0.0 584.0 375.0 83.0", "measure[account]: lastrow 16.0 500.0 343.0 53.0"])
    assert found == [], found
    # A cell off the title's leading edge.
    found, _ = judge(good + ["measure[account]: cell 16.0 200.0 343.0 44.0", "measure[account]: cell 20.0 250.0 335.0 44.0"])
    assert len(found) == 1 and "off the title's leading edge" in found[0], found
    # Sheet parts on two edges, the centred mark ignored, and fine print below the screen.
    sheet = good + ["measure[account]: sheet:mark 160.0 280.0 54.0 54.0", "measure[account]: sheet:title 20.0 350.0 335.0 25.0",
                    "measure[account]: tap:sheet-email 20.0 500.0 335.0 50.0 hit 335.0 50.0"]
    found, _ = judge(sheet)
    assert found == [], found
    found, _ = judge(sheet + ["measure[account]: tap:sheet-github 28.0 560.0 319.0 50.0 hit 319.0 50.0",
                              "measure[account]: fineprint 20.0 650.0 335.0 30.0"])
    assert len(found) == 2, found
    assert any("2 leading edges" in f for f in found) and any("fineprint ends at 680.0" in f for f in found), found
    print("check-ios-layout self-test: ok")


def main(argv):
    if argv[1:] == ["--self-test"]:
        self_test()
        return 0
    lines = []
    if len(argv) > 1:
        for path in argv[1:]:
            with open(path, errors="replace") as f:
                lines.extend(f)
    else:
        lines = sys.stdin.readlines()
    found, pages = judge(lines)
    if not pages:
        print("check-ios-layout: no measure lines (launch the Player with -measure -screen <page>)")
        return 2
    for f in found:
        print(f)
    print(f"check-ios-layout: {len(pages)} page(s), {len(found)} finding(s)")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
