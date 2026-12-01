"""Draw placeholder covers 0.jpg … 17.jpg for the demo backup (see crates/tachibk/examples/demo_backup.rs).

    python3 -I dev/demo-covers.py <out-dir>
"""
import colorsys, sys
from PIL import Image, ImageDraw, ImageFont

TITLES = ["Moonlit Cartographer", "The Last Ink Witch", "Paper Lantern Detectives", "Salt & Static",
    "Garden of Quiet Machines", "Ninth Floor Ghosts", "Comet Bakery", "A Sword Made of Spring",
    "Harbor City Couriers", "The Orchard at World's End", "Nightshift Familiar", "Glass Fox Academy",
    "Rust and Roses", "Tidewatch", "Small Gods of the Subway", "Kite Runners of Ember Bay",
    "The Clockwork Librarian", "Silent Thunder Dojo"]

out = sys.argv[1]
big = ImageFont.truetype("DejaVuSans-Bold.ttf", 44)
for i, title in enumerate(TITLES):
    w, h = 400, 600
    im = Image.new("RGB", (w, h))
    d = ImageDraw.Draw(im)
    hue = (i * 0.137) % 1.0
    for y in range(h):
        r, g, b = colorsys.hsv_to_rgb((hue + y / h * 0.12) % 1.0, 0.55, 0.95 - y / h * 0.6)
        d.line([(0, y), (w, y)], fill=(int(r * 255), int(g * 255), int(b * 255)))
    for k in range(6):
        cx, cy, rad = (i * 53 + k * 97) % w, (i * 31 + k * 151) % (h - 200) + 60, 30 + (k * 23) % 90
        d.ellipse([cx - rad, cy - rad, cx + rad, cy + rad], outline=(255, 255, 255), width=3)
    words, lines, line = title.split(), [], ""
    for word in words:
        if d.textlength(line + " " + word, font=big) > w - 60 and line:
            lines.append(line); line = word
        else:
            line = (line + " " + word).strip()
    lines.append(line)
    y = h - 60 - len(lines) * 52
    for ln in lines:
        d.text((30, y), ln, font=big, fill="white", stroke_width=2, stroke_fill=(0, 0, 0))
        y += 52
    im.save(f"{out}/{i}.jpg", quality=88)
