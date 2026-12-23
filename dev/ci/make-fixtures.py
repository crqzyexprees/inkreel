#!/usr/bin/env python3
"""Make the test books and the autopilot scripts for the Windows and macOS end-to-end run.

    python3 -I dev/ci/make-fixtures.py OUT_DIR

Writes into OUT_DIR (standard library only, nothing copyrighted):
  books/Ci Volume.cbz   6 generated pages (PNG)
  books/Ci Paper.pdf    3 pages
  books/Ci Novel.epub   from dev/make-test-epub.py
  run1.txt              autopilot: new Profile, add and read each book, start the engine, quit
  run2.txt              autopilot: open the same Profile again and continue (same place?)
  shots/                where the screenshots go
A CBR isn't made here: nothing openly licensed writes RAR files. If OUT_DIR/books/Ci Scan.cbr
exists when the app runs (CI can add one), the scripts read it too.
"""

import os
import struct
import subprocess
import sys
import zipfile
import zlib

out = os.path.abspath(sys.argv[1])
here = os.path.dirname(os.path.abspath(__file__))
books = os.path.join(out, "books")
shots = os.path.join(out, "shots")
os.makedirs(books, exist_ok=True)
os.makedirs(shots, exist_ok=True)


def png(width, height, page):
    """A grey page with a dark band whose position depends on the page number."""
    band = 40 + page * 90
    rows = bytearray()
    for y in range(height):
        rows.append(0)
        shade = 40 if band <= y < band + 60 else 235 - (y * 20 // height)
        rows.extend(bytes([shade]) * width)

    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    head = struct.pack(">IIBBBBB", width, height, 8, 0, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", head) + chunk(b"IDAT", zlib.compress(bytes(rows), 9)) + chunk(b"IEND", b"")


with zipfile.ZipFile(os.path.join(books, "Ci Volume.cbz"), "w", zipfile.ZIP_STORED) as z:
    for p in range(6):
        z.writestr(f"{p + 1:03}.png", png(800, 1200, p))


def pdf(pages):
    objs = [b"<< /Type /Catalog /Pages 2 0 R >>"]
    kids = " ".join(f"{4 + 2 * i} 0 R" for i in range(pages))
    objs.append(f"<< /Type /Pages /Kids [{kids}] /Count {pages} >>".encode())
    objs.append(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>")
    for i in range(pages):
        text = f"BT /F1 48 Tf 72 700 Td (Inkreel CI page {i + 1}) Tj ET".encode()
        objs.append(f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R >> >> /Contents {5 + 2 * i} 0 R >>".encode())
        objs.append(b"<< /Length %d >>\nstream\n" % len(text) + text + b"\nendstream")
    data = bytearray(b"%PDF-1.4\n")
    offsets = []
    for n, o in enumerate(objs, 1):
        offsets.append(len(data))
        data += b"%d 0 obj\n" % n + o + b"\nendobj\n"
    xref = len(data)
    data += b"xref\n0 %d\n0000000000 65535 f \n" % (len(objs) + 1)
    for off in offsets:
        data += b"%010d 00000 n \n" % off
    data += b"trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (len(objs) + 1, xref)
    return bytes(data)


with open(os.path.join(books, "Ci Paper.pdf"), "wb") as f:
    f.write(pdf(3))

subprocess.run(
    [sys.executable, "-I", os.path.join(here, "..", "make-test-epub.py"), os.path.join(books, "Ci Novel.epub")],
    check=True,
)


def p(*parts):
    return os.path.join(*parts)


def shot(name):
    return f"shot {p(shots, name)}.png"


cbr = p(books, "Ci Scan.cbr")
read_cbr = (
    [f"local-add {cbr}", "wait 3", "local-read Ci Scan", "wait 2", shot("07-cbr"), "key escape", "wait 1"]
    if os.path.exists(cbr)
    else []
)

run1 = [
    "wait 1",
    shot("00-picker"),
    "create CI",
    "wait 2",
    shot("01-home"),
    "nav library",
    "wait 1",
    shot("02-library"),
    f"local-add {p(books, 'Ci Volume.cbz')}",
    "wait 3",
    f"local-add {p(books, 'Ci Paper.pdf')}",
    "wait 3",
    f"local-add {p(books, 'Ci Novel.epub')}",
    "wait 3",
    shot("03-local"),
    "local-read Ci Volume",
    "wait 2",
    "key space",
    "wait 1",
    "key space",
    "wait 1",
    shot("04-cbz-page3"),
    "key escape",
    "wait 1",
    # The first PDF downloads the PDF engine (6 MB) unless the package ships it.
    "local-read Ci Paper",
    "wait 6",
    "key space",
    "wait 1",
    shot("05-pdf-page2"),
    "key escape",
    "wait 1",
    *read_cbr,
    "local-read Ci Novel",
    "waitfor novel",
    "wait 2",
    "novel key:ArrowRight",
    "wait 1",
    shot("06-novel"),
    "novel-close",
    "wait 1",
    # The engine: Java starts, answers, and must be gone after quit.
    "waitfor runner",
    "nav extensions",
    "wait 3",
    shot("08-extensions"),
    "nav settings",
    "wait 1",
    shot("09-settings"),
    "quit",
]

run2 = [
    "wait 1",
    "profile CI",
    "wait 2",
    shot("10-reopened-home"),
    "nav local",
    "wait 1",
    "local-read Ci Volume",
    "wait 2",
    shot("11-cbz-same-place"),
    "key escape",
    "wait 1",
    "quit",
]

for name, lines in (("run1.txt", run1), ("run2.txt", run2)):
    with open(os.path.join(out, name), "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines) + "\n")
print(f"wrote the books and scripts to {out}")
