#!/usr/bin/env python3
"""Generate krate.tech/reports/: one measured comparison, in the figures the
claim records vouch for, and what the app files weigh.

It runs no app and times nothing. How the run was made, its raw analysis and
the scripts to repeat it live with the benchmark on GitHub, linked from here.
"""
import argparse
import datetime
import pathlib
import re
import tomllib
import zipfile

from public_facts import ROOT, benchmark_claims, bundle_inventory, load_facts, source_url
import site_kit as K  # the header, phone menu and footer every kit page shares

def add_contents(page):
    """Give every report section's <h2> an id and list them in the side
    contents (the kit's .toc, which marks where the reader is).

    This page is ten screens and more on a phone; without a contents list the
    only way to reach the last section was to scroll past every other one.
    Derived from the headings themselves, so a renamed or reordered section
    cannot leave a contents link pointing at something that is gone.
    """
    heads = []

    def slug(text):
        s = re.sub(r"<[^>]+>", "", text)
        s = s.replace("&ndash;", "-").replace("&nbsp;", " ").replace("&amp;", "&")
        s = re.sub(r"[^a-z0-9]+", "-", s.lower()).strip("-")
        return s[:48] or "section"

    def tag(m):
        inner = m.group(1)
        base = slug(inner)
        ident = base
        n = 2
        while ident in [h[0] for h in heads]:
            ident, n = f"{base}-{n}", n + 1
        label = re.sub(r"<[^>]+>", "", inner)
        label = label.replace("&ndash;", "-").replace("&nbsp;", " ").replace("&amp;", "&")
        heads.append((ident, label.strip().rstrip(".")))
        return f'<h2 id="{ident}">{inner}</h2>'

    page = re.sub(r"<h2>(.*?)</h2>", tag, page, flags=re.S)
    items = "\n".join(f'      <a href="#{i}">{html_escape(t)}</a>' for i, t in heads)
    return page.replace("<!--TOC-->", items, 1)


def first(pattern, text, what):
    m = re.search(pattern, text)
    if not m:
        raise SystemExit(f"build-reports-page: cannot read {what} from the claim record: {text!r}")
    return m.group(1)


def quantity(text, unit, what):
    return first(rf"^([0-9.,]+ {unit})", text, what)


def number(text):
    return float(text.split()[0].replace(",", ""))


def comparison_rows(claims):
    """The table, each number read from the claim record and never typed into
    the page. A record whose wording no longer yields a number fails the build
    rather than showing a stale one."""
    by = {c["id"]: c for c in claims}
    rows = []
    for name, label, unit in (("warm-start-50k", "Opening a 50,000-line document", "ms"),
                              ("memory-50k", "Memory with it open", "MiB"),
                              ("memory-5k", "Memory with 5,000 lines open", "MiB"),
                              ("app-file-size", "The app itself", "(?:KiB|MiB)")):
        claim = by[name]
        rows.append((label, quantity(claim["us"], unit, name), quantity(claim["them"], unit, name)))
    return rows


# Apps a person can open today, from the shelf krate.tech serves. The names
# are each app's own; the sizes are read from the files.
SHOWN = ("krate-nova", "krate-pulse", "krate-paint", "krate-weather", "krate-clocks", "krate-clip",
         "krate-contacts", "krate-fetch")


def app_sizes(inventory):
    by = {r["name"]: r for r in inventory if r["path"].startswith("evidence/store/")}
    rows = []
    for name in SHOWN:
        row = by[name]
        with zipfile.ZipFile(ROOT / row["path"]) as bundle:
            app = tomllib.loads(bundle.read("manifest.toml").decode())["app"]
        rows.append((app["name"], row["bundle_bytes"]))
    return sorted(rows, key=lambda r: -r[1])


def html_escape(s):
    return s.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")



def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--no-run", action="store_true", help="Compatibility flag; generation never benchmarks")
    parser.add_argument("--output", type=pathlib.Path, default=ROOT / "docs/landing/reports.html")
    args = parser.parse_args()
    facts = load_facts()
    claims = benchmark_claims()
    rows = comparison_rows(claims)
    opened, memory = rows[0], rows[1]
    times_less = round(number(memory[2]) / number(memory[1]))
    by = {c["id"]: c for c in claims}
    size_note = by["app-file-size"]["caveat"]
    runtime = first(r"installed once at ([0-9.,]+ MiB)", size_note, "the shared runtime size")
    disk = first(r"first-app disk ratio ([0-9.]+)x", size_note, "the first-app disk ratio")
    benchmark_rows = "\n".join(
        f'<tr><td>{html_escape(a)}</td><td>{html_escape(us)}</td><td>{html_escape(them)}</td></tr>'
        for a, us, them in rows)
    size_rows = "\n".join(
        f'<tr><td>{html_escape(n)}</td><td class="num">{b / 1000:.1f} KB</td></tr>'
        for n, b in app_sizes(bundle_inventory()))
    measured = datetime.date.fromisoformat(claims[0]["measured_on"])
    measured = f"{measured.day} {measured:%B %Y}"
    analysis_url = source_url(claims[0]["source"])
    kit_url = source_url("evidence/benchmarks/marktext-vs-krate/README.md")
    html = f"""<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<meta name="description" content="A Krate app and an Electron app doing the same job on the same Mac: {opened[1]} against {opened[2]} to open, {memory[1]} against {memory[2]} of memory.">
<link rel="canonical" href="https://krate.tech/reports/">
<meta property="og:title" content="Krate next to Electron, measured">
<meta property="og:description" content="The same job on the same Mac: {opened[1]} against {opened[2]} to open, and {times_less}x less memory.">
<meta property="og:type" content="website">
<meta property="og:url" content="https://krate.tech/reports/">
<meta property="og:image" content="https://krate.tech/og-v2.png">
<meta name="twitter:card" content="summary_large_image">
<title>Krate next to Electron, measured</title>
<link rel="icon" href="/krate-favicon.png">
<link rel="apple-touch-icon" href="/krate-favicon.png">
<meta name="theme-color" content="#fbfbfd" media="(prefers-color-scheme: light)">
<meta name="theme-color" content="#08080a" media="(prefers-color-scheme: dark)">
{K.HEAD_THEME}
{K.KIT_LINKS}
<style>
.rsec + .rsec {{ margin-top: 96px; }}
.prose h2 {{ font-size: clamp(26px, 2.6vw, 32px); letter-spacing: -.035em; scroll-margin-top: calc(var(--hd) + 20px); }}
.prose .tblw, .prose .ev {{ margin-top: 24px; }}
.method {{ font-size: 14px; line-height: 1.65; color: var(--ink-3); }}
.prose .tbl code {{ padding: 0; background: none; color: var(--accent); font-size: 12.5px; white-space: nowrap; }}
.prose .tbl td:first-child {{ white-space: nowrap; }}
.tbl.cmp td:first-child {{ white-space: normal; min-width: 180px; }}
.tbl.cmp {{ min-width: 540px; }}
.tbl.cmp th:first-child {{ width: 40%; }}
.prose .tbl th {{ white-space: nowrap; }}
.tbl.cmp td:nth-child(2) {{ color: var(--ink); }}
.ev {{ display: flex; flex-wrap: wrap; gap: 8px; }}
.prose a.btn {{ text-decoration: none; }}
.prose a.btn.ghost {{ color: var(--ink); }}
.pl {{ margin-top: 56px; padding-top: 28px; border-top: 1px solid var(--line); display: flex; flex-wrap: wrap; align-items: center; gap: 12px 14px; }}
@media (max-width: 680px) {{ .tbl.cmp {{ min-width: 0; font-size: 14px; }} .tbl.cmp td:first-child {{ min-width: 0; }} .tbl.cmp th, .tbl.cmp td {{ padding-left: 10px; padding-right: 10px; }} }}
@media (max-width: 680px) {{ .prose .tbl:not(.cmp) {{ font-size: 14px; }} .prose .tbl:not(.cmp) th {{ white-space: normal; padding: 10px 8px; }} .prose .tbl:not(.cmp) td {{ padding: 12px 8px; }} .prose .tbl:not(.cmp) th:first-child, .prose .tbl:not(.cmp) td:first-child {{ padding-left: 14px; }} .prose .tbl:not(.cmp) td:first-child {{ white-space: normal; }} .prose .tbl:not(.cmp) code {{ white-space: normal; overflow-wrap: anywhere; font-size: 13px; }} }}
</style>
</head>
<body>
{K.HEADER}
{K.MNAV}

<main>
<section class="ph wrap n">
  <h1>The same job, on the same Mac.</h1>
  <p class="lede">We opened a 50,000-line document in Krate's notes app and in MarkText, an editor built on Electron. Krate opened it in {opened[1]} and used {times_less}x less memory.</p>
</section>

<div class="sec t wrap">
  <div class="doc">
    <nav class="toc" aria-label="On this page">
      <h6>On this page</h6>
<!--TOC-->
    </nav>

    <div>
      <section class="prose rsec">
        <h2>Krate and Electron.</h2>
        <div class="tblw">
          <table class="tbl cmp">
            <thead><tr><th></th><th>Krate</th><th>MarkText</th></tr></thead>
            <tbody>{benchmark_rows}</tbody>
          </table>
        </div>
        <p class="method">Measured on {measured} on an Apple M4 Mac with MarkText 0.17.1. Opening time is the middle of ten runs, up to a window you can see. Memory counts every process the app started.</p>
        <div class="ev">
          <a class="btn ghost sm" href="{kit_url}">How we measured it <span class="ext">↗</span></a>
          <a class="btn ghost sm" href="{analysis_url}">Every number from the run <span class="ext">↗</span></a>
        </div>
      </section>

      <section class="prose rsec">
        <h2>Why the gap is this big.</h2>
        <p>An Electron app brings its own copy of Chromium and Node.js. Ten of them on a computer means ten browsers.</p>
        <p>A Krate app brings only itself. The part every app needs is Krate, installed once at {runtime}. With it counted, the first app still takes about a third of the disk space, and every app after that adds only its own file.</p>
      </section>

      <section class="prose rsec">
        <h2>What an app weighs.</h2>
        <p>These are whole apps, the file you would send. Each opens on Mac, Windows and Linux.</p>
        <div class="tblw">
          <table class="tbl">
            <thead><tr><th>App</th><th class="num">File</th></tr></thead>
            <tbody>
{size_rows}
            </tbody>
          </table>
        </div>
        <p>An app with pictures, sounds or its source inside is bigger. Doom, with all its levels, is 2.8 MB. Every app's size is on its page in the <a href="/cloud/">gallery</a>.</p>
      </section>

      <section class="prose rsec">
        <h2>Try it on your own app.</h2>
        <p>Bring one over with <a href="/docs/porting.html"><code>krate port</code></a>, or describe it to <a href="/studio/">Studio</a>, and compare the two on your own computer.</p>
        <div class="pl">
          <a class="btn dark" href="/studio/">Make an app</a>
          <a class="btn ghost" href="/docs/quickstart.html">Quickstart</a>
          <a class="btn link" href="/krate-vs-electron.html">Krate and Electron side by side {K.ARROW}</a>
        </div>
      </section>
    </div>
  </div>
</div>
</main>

{K.FOOTER}
{K.KIT_SCRIPT}
</body>
</html>
"""
    html = add_contents(html)
    args.output.write_text(html)
    print(f"wrote {args.output}")


if __name__ == "__main__":
    main()
