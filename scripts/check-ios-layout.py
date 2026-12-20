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
    leading edge (the mark and the done mark are centred on purpose; a
    row of buttons side by side starts at its first);
  - a sheet part or the fine print that runs below the screen;
  - a store picture drawn at another shape than it was taken in (`ratio`
    is the picture's own width over height; 2% is allowed);
  - one gallery row (`gallery:<kind>:<n>`) whose pictures differ in height
    or top;
  - a store shelf (`shelf:<id>:<n>`) whose first column is off the page's
    margin, or whose next column does not peek in from the right;
  - words guideline 4.7 rules out on a button or a heading: an app is
    opened, never got, bought or installed, and nothing has a price, a
    chart or a rank.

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
BOX = re.compile(rf"^(?P<id>\S+) {NUM} {NUM} {NUM} {NUM}(?P<tail>(?: .*)?)$")
RATIO_SLACK = 0.02
# Guideline 4.7: what a store of mini apps must never say on a control.
# "Get started" starts the Player, it acquires nothing, so it is allowed.
NOT_47 = re.compile(r"\b(get(?!\s+started\b)|buy|install|purchase|free|top charts?|trending|best ?sellers?)\b|#\s?\d|[$\u20ac\u00a3]\s?\d|\d+[.,]\d\d\s?(usd|eur|chf|gbp)", re.I)


def tokens(tail):
    """The words after a box, in any order: sideways, hit w h, ratio r, text ..."""
    out = {}
    words = tail.split()
    i = 0
    while i < len(words):
        w = words[i]
        if w == "sideways":
            out["sideways"] = True
        elif w == "hit" and i + 2 < len(words):
            out["hit"] = (float(words[i + 1]), float(words[i + 2]))
            i += 2
        elif w == "ratio" and i + 1 < len(words):
            out["ratio"] = float(words[i + 1])
            i += 1
        elif w == "text":
            out["text"] = tail.split(" text ", 1)[-1] if " text " in tail else ""
            break
        i += 1
    return out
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
    margins = {}
    gallery = {}
    shelves = {}
    rows = {}
    for raw in lines:
        m = LINE.search(raw)
        if not m:
            continue
        page, rest = m.group("page"), m.group("rest")
        if rest.startswith("screen "):
            parts = rest.split()
            screens[page] = float(parts[1])
            heights[page] = float(parts[2])
            if len(parts) > 4 and parts[3] == "margin":
                margins[page] = float(parts[4])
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
        t = tokens(b.group("tail"))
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
        rows.setdefault(page, []).append((x, y))
        if (ident.startswith(("sheet:", "tap:sheet-")) and ident not in ("sheet:mark", "sheet:done")) or ident == "fineprint":
            sheet.setdefault(page, []).append((ident, x, y, y + h))
        sideways = t.get("sideways", False)
        if "ratio" in t and h > 0:
            drawn, own = w / h, t["ratio"]
            if abs(drawn - own) / own > RATIO_SLACK:
                found.append(f"{page}: {ident} is drawn at {drawn:.3f} wide to tall, taken at {own:.3f}")
        g = re.match(r"^gallery:([^:]+):\d+$", ident)
        if g:
            gallery.setdefault((page, g.group(1)), []).append((ident, y, h))
        sh = re.match(r"^shelf:(.+):\d+$", ident)
        if sh:
            shelves.setdefault((page, sh.group(1)), []).append((x, w))
        if "text" in t and (ident.startswith(("tap:", "chip:", "header", "title", "hero")) or ident == "title"):
            bad = NOT_47.search(t["text"])
            if bad:
                found.append(f"{page}: {ident} says \"{t['text']}\" (guideline 4.7: \"{bad.group(0)}\")")
        if width is not None and ident != "title" and not sideways and (x < -SLACK or x + w > width + SLACK):
            found.append(f"{page}: {ident} runs past the screen (x {x:.1f}, width {w:.1f}, screen {width:.1f})")
        if ident == "title" and width is not None and x + w > width + SLACK:
            found.append(f"{page}: the title runs off the screen ({rest})")
        if "hit" in t:
            hw, hh = t["hit"]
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
        for ident, x, top, bottom in parts:
            # A row of buttons side by side (GitHub beside Google, Continue
            # beside the email field) starts at the row's first box.
            later = any(abs(oy - top) < 1 and ox < x - 1 for ox, oy in rows.get(page, []))
            if ident != "fineprint" and not later:
                edges.setdefault(round(x), []).append(ident)
            if page in heights and bottom > heights[page] + SLACK:
                found.append(f"{page}: {ident} ends at {bottom:.1f}, below the screen ({heights[page]:.1f})")
        if len(edges) > 1:
            found.append(f"{page}: sheet parts sit on {len(edges)} leading edges: " + "; ".join(f"x {k}: {', '.join(v)}" for k, v in sorted(edges.items())))
    for (page, kind), parts in gallery.items():
        tops = {round(y) for _, y, _ in parts}
        tall = {round(h) for _, _, h in parts}
        if len(tops) > 1 or len(tall) > 1:
            found.append(f"{page}: the {kind} gallery's pictures are not one row (tops {sorted(tops)}, heights {sorted(tall)})")
    for (page, sid), parts in shelves.items():
        width, margin = screens.get(page), margins.get(page)
        if width is None or margin is None:
            continue
        columns = sorted({round(x, 1): w for x, w in parts}.items())
        first_x, first_w = columns[0]
        # A shelf at its start: its first column on the margin.
        if first_x >= -SLACK and abs(first_x - margin) > 1.0:
            found.append(f"{page}: shelf {sid} starts at x {first_x}, off the margin {margin:.1f}")
        if len(columns) == 1 and first_x + first_w > width - margin + SLACK:
            found.append(f"{page}: shelf {sid}'s column runs into the right margin with nothing peeking in")
        if len(columns) > 1 and columns[1][0] > width - margin:
            found.append(f"{page}: shelf {sid}'s next column starts at x {columns[1][0]}, too far right to be seen")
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
    # Buttons side by side in one row share the row's leading edge.
    found, _ = judge(sheet + ["measure[account]: tap:sheet-github 20.0 420.0 160.0 50.0 hit 160.0 50.0",
                              "measure[account]: tap:sheet-google 190.0 420.0 165.0 50.0 hit 165.0 50.0",
                              "measure[account]: email:field 20.0 560.0 200.0 50.0",
                              "measure[account]: tap:sheet-continue 230.0 560.0 125.0 50.0 hit 125.0 50.0"])
    assert found == [], found
    # Words in any order after the box: hit before or after sideways.
    found, _ = judge(good + ["measure[account]: tap:x 353.0 300.0 30.0 30.0 sideways hit 30.0 30.0"])
    assert len(found) == 1 and "30 x 30" in found[0], found
    # A store picture at its own shape, and one squashed.
    store = ["measure[page]: screen 375.0 667.0 margin 16.0"]
    found, _ = judge(store + ["measure[page]: gallery:phone:0 16.0 300.0 207.0 450.0 sideways ratio 0.460"])
    assert found == [], found
    found, _ = judge(store + ["measure[page]: gallery:phone:0 16.0 300.0 250.0 450.0 sideways ratio 0.460"])
    assert len(found) == 1 and "taken at 0.460" in found[0], found
    # One gallery row: the same top and height.
    found, _ = judge(store + ["measure[page]: gallery:phone:0 16.0 300.0 207.0 450.0 sideways ratio 0.460",
                              "measure[page]: gallery:phone:1 233.0 310.0 207.0 450.0 sideways ratio 0.460"])
    assert len(found) == 1 and "not one row" in found[0], found
    # A shelf on the margin with the next column peeking in, then one off the margin.
    shelf = store + ["measure[store]: screen 375.0 667.0 margin 16.0",
                     "measure[store]: shelf:new:0 16.0 300.0 315.0 80.0 sideways", "measure[store]: shelf:new:3 347.0 300.0 315.0 80.0 sideways"]
    found, _ = judge(shelf)
    assert found == [], found
    found, _ = judge(store + ["measure[store]: screen 375.0 667.0 margin 16.0", "measure[store]: shelf:new:0 24.0 300.0 343.0 80.0"])
    assert len(found) == 2 and any("off the margin" in f for f in found) and any("nothing peeking" in f for f in found), found
    # Guideline 4.7: Open is right, Get and a price are not, and a long description is not a control.
    found, _ = judge(store + ["measure[store]: tap:open 300.0 300.0 60.0 30.0 hit 60.0 44.0 text Open",
                              "measure[store]: page:about 16.0 300.0 343.0 80.0 text Get out of the house before day five"])
    assert found == [], found
    found, _ = judge(store + ["measure[store]: tap:go 300.0 300.0 60.0 30.0 hit 60.0 44.0 text Get started"])
    assert found == [], found
    for words in ["Get", "Get it", "Buy for $1.99", "Top Charts", "#1 in Games", "Install"]:
        found, _ = judge(store + [f"measure[store]: tap:open 300.0 300.0 60.0 30.0 hit 60.0 44.0 text {words}"])
        assert len(found) == 1 and "4.7" in found[0], (words, found)
    found, _ = judge(store + ["measure[store]: header 16.0 100.0 300.0 30.0 text Trending now"])
    assert len(found) == 1 and "4.7" in found[0], found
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
