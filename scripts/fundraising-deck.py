#!/usr/bin/env python3
"""Put the investor deck on krate.tech/fundraising/.

    python3 scripts/fundraising-deck.py ~/Downloads/Krate.pdf
    python3 scripts/fundraising-deck.py --page-only   (page text changed, deck did not)

Renders every page of the PDF to two WebP sizes (pdftoppm + cwebp), copies
the PDF beside them for download, and writes docs/landing/fundraising/
index.html: a scrolling viewer with a page counter, keys, swipe and a
present mode. Links in the PDF stay clickable on the slide images. The page
is a utility root in scripts/site-seo.py, so it is noindex and kept out of
the sitemap; cloud/site/_headers sends noindex for the images and the PDF.
Run it again whenever the deck changes, then ship the site.
"""
import html
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "docs/landing/fundraising"
PDF_NAME = "Krate.pdf"


def run(*cmd):
    subprocess.run(cmd, check=True)


def page_facts(pdf):
    """Title lines and link rectangles (percent of the page) per page."""
    import pypdf

    reader = pypdf.PdfReader(str(pdf))
    pages = []
    for number, page in enumerate(reader.pages, 1):
        width, height = float(page.mediabox.width), float(page.mediabox.height)
        text = subprocess.run(
            ["pdftotext", "-f", str(number), "-l", str(number), str(pdf), "-"],
            check=True, capture_output=True, text=True).stdout
        lines = [" ".join(line.split()) for line in text.splitlines() if line.strip()]
        links = []
        for annot in page.get("/Annots") or []:
            annot = annot.get_object()
            uri = (annot.get("/A") or {}).get("/URI")
            if not uri:
                continue
            x0, y0, x1, y1 = (float(v) for v in annot["/Rect"])
            links.append({
                "href": str(uri),
                "left": round(100 * x0 / width, 2), "top": round(100 * (height - y1) / height, 2),
                "width": round(100 * (x1 - x0) / width, 2), "height": round(100 * (y1 - y0) / height, 2),
            })
        pages.append({"lines": lines[:3], "links": links, "ratio": f"{width:g} / {height:g}"})
    return pages


def render(pdf, count):
    slides = OUT / "slides"
    if slides.exists():
        shutil.rmtree(slides)
    slides.mkdir(parents=True)
    with tempfile.TemporaryDirectory() as tmp:
        run("pdftoppm", "-r", "144", "-png", str(pdf), f"{tmp}/p")
        for png in sorted(Path(tmp).glob("p-*.png")):
            n = int(png.stem.split("-")[1])
            run("cwebp", "-quiet", "-q", "84", "-resize", "1920", "0", str(png), "-o", str(slides / f"{n:02d}.webp"))
            run("cwebp", "-quiet", "-q", "80", "-resize", "960", "0", str(png), "-o", str(slides / f"{n:02d}-960.webp"))
    made = len(list(slides.glob("??.webp")))
    if made != count:
        sys.exit(f"fundraising-deck: rendered {made} slides, the PDF has {count}")


def alt(lines):
    # The first line is the slide's section label ("Problem"); the next two
    # are its headline. Slide 1 and the last slide have no label.
    return html.escape(" ".join(lines[:3]), quote=True)


def figure(n, facts, eager):
    external = ' target="_blank" rel="noopener"'
    links = "".join(
        f'<a class="hot" href="{html.escape(l["href"], quote=True)}"'
        f'{external if l["href"].startswith("http") else ""}'
        f' style="left:{l["left"]}%;top:{l["top"]}%;width:{l["width"]}%;height:{l["height"]}%"'
        f' aria-label="{html.escape(l["href"].replace("mailto:", ""), quote=True)}"></a>'
        for l in facts["links"])
    loading = 'fetchpriority="high"' if n == 1 else ('loading="eager"' if eager else 'loading="lazy"')
    return (
        f'<figure class="slide" id="{n}" data-n="{n}" style="aspect-ratio:{facts["ratio"]}">'
        f'<img src="slides/{n:02d}.webp" srcset="slides/{n:02d}-960.webp 960w, slides/{n:02d}.webp 1920w" '
        f'sizes="(max-width: 1180px) 100vw, 1120px" width="1920" height="1080" {loading} decoding="async" '
        f'alt="Slide {n}: {alt(facts["lines"])}">{links}</figure>')


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    # --page-only: the deck has not changed, only the page around it (the
    # quick answers, the round, the signals). Rebuild index.html from the PDF
    # already published, without re-rendering or re-copying the slides.
    page_only = sys.argv[1] == "--page-only"
    pdf = OUT / PDF_NAME if page_only else Path(sys.argv[1]).expanduser()
    facts = page_facts(pdf)
    if not page_only:
        render(pdf, len(facts))
        shutil.copyfile(pdf, OUT / PDF_NAME)
    size_mb = (OUT / PDF_NAME).stat().st_size / 1e6
    figures = "\n".join(figure(n, f, n <= 2) for n, f in enumerate(facts, 1))
    page = (Path(__file__).with_name("fundraising-deck.html").read_text()
            .replace("{{FIGURES}}", figures)
            .replace("{{COUNT}}", str(len(facts)))
            .replace("{{PDF}}", PDF_NAME)
            .replace("{{PDF_MB}}", f"{size_mb:.1f}"))
    (OUT / "index.html").write_text(page)
    print(f"fundraising-deck: {len(facts)} slides, {PDF_NAME} {size_mb:.1f} MB -> {OUT.relative_to(ROOT)}/")


if __name__ == "__main__":
    main()
