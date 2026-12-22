#!/usr/bin/env python3
"""Write a small EPUB 3 for checking the novel reader by hand or by autopilot.

    python3 -I dev/make-test-epub.py OUT.epub [--page-list]

Three chapters of generated filler text (nothing copyrighted): a plain one (with a centred scene
break and a right-aligned signature the publisher set), one with a very long title (for the running
head), and a vertical Japanese one with ruby. With --page-list the book also
has printed page numbers (a page-list in nav.xhtml and page breaks every 6 paragraphs) and,
before the chapters, a title page with no printed number (front matter, where it opens).
"""

import random
import sys
import zipfile

WORDS = (
    "the harbour lamp evening tide quiet road letter window garden river morning bell stone "
    "small house over under along beside slowly again never always and but with from into "
    "she he they walked waited listened remembered carried opened closed found kept turned "
    "light rain wind paper ink candle door table chair bread salt rope boat island hill"
).split()

LONG_TITLE = (
    "Chapter Two: In Which a Very Long Title Keeps Going Well Past the Point Where Any Sensible "
    "Running Head Could Ever Fit It"
)
JA = "これは縦書きの試験用の文章です。港の灯りが静かに揺れていた。"


def sentence(rng):
    words = [rng.choice(WORDS) for _ in range(rng.randint(8, 16))]
    return " ".join(words).capitalize() + "."


def paragraph(rng):
    return " ".join(sentence(rng) for _ in range(rng.randint(4, 7)))


def chapter(title, paragraphs, lang, vertical, page_list, page_no, extras=None):
    style = "<style>p.scene { text-align: center; }</style>"
    if vertical:
        style = "<style>html { writing-mode: vertical-rl; -epub-writing-mode: vertical-rl; }</style>"
    body = [f"<h1>{title}</h1>"]
    for i, p in enumerate(paragraphs):
        if page_list and i % 6 == 0:
            page_no += 1
            body.append(f'<span epub:type="pagebreak" id="p{page_no}" title="{page_no}"/>')
        body.append(f"<p>{p}</p>")
        if extras and i in extras:
            body.append(extras[i])
    doc = f"""<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" lang="{lang}" xml:lang="{lang}">
<head><meta charset="utf-8"/><title>{title}</title>{style}</head>
<body>
{chr(10).join(body)}
</body>
</html>
"""
    return doc, page_no


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    page_list = "--page-list" in sys.argv[1:]
    if len(args) != 1:
        sys.exit(__doc__)
    rng = random.Random(7)

    chapters = [
        ("Chapter One: The Harbour", [paragraph(rng) for _ in range(30)], "en", False),
        (LONG_TITLE, [paragraph(rng) for _ in range(30)], "en", False),
        ("第三章　縦書き", [JA * 4 + "<ruby>漢字<rt>かんじ</rt></ruby>を読む。" for _ in range(30)], "ja", True),
    ]
    docs, pages, page_no = [], [], 0
    extras = {
        2: '<p class="scene">* * *</p>',
        29: '<p class="attrib" style="text-align: right">— from the harbour log</p>',
    }
    for n, (title, paras, lang, vertical) in enumerate(chapters, 1):
        start = page_no
        doc, page_no = chapter(title, paras, lang, vertical, page_list, page_no, extras if n == 1 else None)
        docs.append((f"ch{n}.xhtml", title, doc))
        pages += [(f"ch{n}.xhtml#p{k}", k) for k in range(start + 1, page_no + 1)]

    toc = "\n".join(f'<li><a href="{f}">{t}</a></li>' for f, t, _ in docs)
    if page_list:
        title_page = """<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" lang="en" xml:lang="en">
<head><meta charset="utf-8"/><title>Book Look Test</title></head>
<body epub:type="frontmatter">
<h1 style="text-align: center">Book Look Test</h1>
<p style="text-align: center">A test book of generated filler text.</p>
</body>
</html>
"""
        docs.insert(0, ("title.xhtml", "Book Look Test", title_page))
    page_nav = ""
    if page_list:
        items = "\n".join(f'<li><a href="{href}">{k}</a></li>' for href, k in pages)
        page_nav = f'<nav epub:type="page-list" hidden=""><ol>\n{items}\n</ol></nav>'
    nav = f"""<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" lang="en" xml:lang="en">
<head><meta charset="utf-8"/><title>Contents</title></head>
<body>
<nav epub:type="toc"><ol>
{toc}
</ol></nav>
{page_nav}
</body>
</html>
"""
    manifest = "\n".join(
        f'<item id="c{n}" href="{f}" media-type="application/xhtml+xml"/>' for n, (f, _, _) in enumerate(docs, 1)
    )
    spine = "\n".join(f'<itemref idref="c{n}"/>' for n in range(1, len(docs) + 1))
    opf = f"""<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id" xml:lang="en">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
<dc:identifier id="id">urn:uuid:7b0c5f2e-6a8e-4d1b-9a43-book-look-test</dc:identifier>
<dc:title>Book Look Test</dc:title>
<dc:language>en</dc:language>
<meta property="dcterms:modified">2026-12-21T00:00:00Z</meta>
</metadata>
<manifest>
<item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
{manifest}
</manifest>
<spine>
{spine}
</spine>
</package>
"""
    container = """<?xml version="1.0" encoding="utf-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
<rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles>
</container>
"""
    with zipfile.ZipFile(args[0], "w") as z:
        z.writestr(zipfile.ZipInfo("mimetype"), "application/epub+zip", compress_type=zipfile.ZIP_STORED)
        z.writestr("META-INF/container.xml", container, compress_type=zipfile.ZIP_DEFLATED)
        z.writestr("OEBPS/content.opf", opf, compress_type=zipfile.ZIP_DEFLATED)
        z.writestr("OEBPS/nav.xhtml", nav, compress_type=zipfile.ZIP_DEFLATED)
        for f, _, doc in docs:
            z.writestr(f"OEBPS/{f}", doc, compress_type=zipfile.ZIP_DEFLATED)


if __name__ == "__main__":
    main()
