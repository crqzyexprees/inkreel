#!/usr/bin/env python3
"""inkreel-translate: turn a Japanese comic volume (CBZ or image folder) into an English copy.

For translating manga you have legally obtained, for personal reading. Don't share translated
pages without the rights holder's permission.

It works only on a book already on this computer, and never fetches, finds or shares manga.
The book is only ever read. The translated pages go to
  <Inkreel data>/profiles/<id>/translations/<book fingerprint>/en/
where Inkreel's reader finds them (toggle "EN" / key T).

Steps (each is a subcommand, `all` chains what can run unattended):
  read      find bubbles, captions and sound effects, read the Japanese          (local models)
  translate fill in English, using the series memory                             (backend: local | manual | service)
  render    erase the Japanese, repair the art, letter the English               (local)
  check     build side-by-side sheets + automatic checks for the second reader   (local; reader = backend)
State is kept in a work folder so every step can be resumed.
Models: ogkalu/comic-text-and-bubble-detector (Apache-2.0), mayocream/manga-ocr-onnx (Apache-2.0).
Fonts: Comic Neue, Bangers (SIL OFL 1.1).
"""
import argparse, hashlib, io, json, os, re, sys, time, zipfile
import numpy as np, cv2
from PIL import Image, ImageDraw, ImageFont

IMG = ('.jpg', '.jpeg', '.png', '.webp', '.gif', '.avif')
HERE = os.path.dirname(os.path.abspath(__file__))
ASSETS = os.environ.get('INKREEL_TRANSLATE_ASSETS', os.path.join(HERE, 'assets'))
F = lambda n: os.path.join(ASSETS, 'fonts', n)
FB, FI, FS = 'ComicNeue-Bold.ttf', 'ComicNeue-BoldItalic.ttf', 'Bangers-Regular.ttf'
NOTICE = ("For translating manga you have legally obtained, for personal reading. "
          "Don't share translated pages without the rights holder's permission.")
JA = re.compile(r'[\u3040-\u30ff\u3400-\u9fff]')
KANA_ONLY = re.compile(r'^[\u3040-\u30ff\u30fc!！?？…．.・〜~ッっー\s]+$')

# ---------------------------------------------------------------- the book (read-only)
class Volume:
    def __init__(s, path):
        s.path = os.path.abspath(path); s.zip = None
        if os.path.isdir(path):
            s.names = sorted(n for n in os.listdir(path) if n.lower().endswith(IMG))
        else:
            s.zip = zipfile.ZipFile(path)  # opened for reading only
            s.names = sorted(n for n in s.zip.namelist() if n.lower().endswith(IMG))
    def read(s, name):
        return s.zip.read(name) if s.zip else open(os.path.join(s.path, name), 'rb').read()
    def image(s, name): return Image.open(io.BytesIO(s.read(name)))
    def fingerprint(s):
        """Same value as inkreel_core::local::{file,folder}_fingerprint."""
        h = hashlib.sha256()
        if s.zip is None:
            for n in s.names:
                h.update(n.encode()); h.update(os.path.getsize(os.path.join(s.path, n)).to_bytes(8, 'little'))
        else:
            C = 64 * 1024; ln = os.path.getsize(s.path); h.update(ln.to_bytes(8, 'little'))
            with open(s.path, 'rb') as f:
                h.update(f.read(C))
                if ln > 2 * C: f.seek(ln - C); h.update(f.read(C))
        return h.hexdigest()[:32]

# ---------------------------------------------------------------- finding and reading
class Models:
    def __init__(s, threads=3):
        import onnxruntime as ort
        o = ort.SessionOptions(); o.intra_op_num_threads = threads
        S = lambda p: ort.InferenceSession(os.path.join(ASSETS, 'models', p), o, providers=['CPUExecutionProvider'])
        s.det, s.enc, s.dec = S('detector.onnx'), S('ocr/encoder_model.onnx'), S('ocr/decoder_model.onnx')
        s.vocab = open(os.path.join(ASSETS, 'models', 'ocr/vocab.txt'), encoding='utf8').read().split('\n')
    def detect(s, im, th=.4):
        a = np.asarray(im.convert('RGB').resize((640, 640), 2), np.float32).transpose(2, 0, 1)[None] / 255
        f = {i.name: (a if ('image' in i.name or 'pixel' in i.name) else np.array([[im.width, im.height]], np.int64)) for i in s.det.get_inputs()}
        d = dict(zip([x.name for x in s.det.get_outputs()], s.det.run(None, f)))
        if 'boxes' in d: L, B, C = d['labels'][0], d['boxes'][0], d['scores'][0]
        else:
            lg = 1 / (1 + np.exp(-d['logits'][0])); L = lg.argmax(1); C = lg.max(1); b = d['pred_boxes'][0]
            B = np.stack([(b[:, 0] - b[:, 2] / 2) * im.width, (b[:, 1] - b[:, 3] / 2) * im.height, (b[:, 0] + b[:, 2] / 2) * im.width, (b[:, 1] + b[:, 3] / 2) * im.height], 1)
        return [(int(l), float(c), [int(v) for v in x]) for l, c, x in zip(L, C, B) if c > th]
    def ocr(s, im, conf=False):
        a = (np.asarray(im.convert('L').convert('RGB').resize((224, 224), 2), np.float32) / 127.5 - 1).transpose(2, 0, 1)[None]
        h = s.enc.run(None, {s.enc.get_inputs()[0].name: a})[0]; ids = [2]; ps = []
        for _ in range(80):
            z = s.dec.run(None, {'input_ids': np.array([ids], np.int64), 'encoder_hidden_states': h})[0][0, -1]
            t = int(z.argmax()); z = z - z.max(); ps.append(float(1 / np.exp(z).sum()))
            if t == 3: break
            ids.append(t)
        txt = ''.join(s.vocab[i] for i in ids[1:] if i > 4).replace('##', '')
        return (txt, float(np.mean(ps))) if conf else txt

def inter(a, b): return max(0, min(a[2], b[2]) - max(a[0], b[0])) * max(0, min(a[3], b[3]) - max(a[1], b[1]))
def area(a): return max(1, (a[2] - a[0]) * (a[3] - a[1]))

SFX_OK = re.compile(r'^[\u3041-\u3096\u30a1-\u30fa\u30fc\u30c3\u3063…・.!?！？〜~ッっ]+$')
def faint_candidates(im, D, strong):
    """Places the detector only half-believes in (score .08 to .4). Drawn sound effects and tiny
    breath balloons live here, among a lot of rubbish (door frames, ties, shading)."""
    g = np.asarray(im.convert('L')); H, W = g.shape; out = []
    for l, c, b in sorted((d for d in D if d[0] != 0 and d[1] < .4), key=lambda d: -d[1]):
        b = [max(0, b[0]), max(0, b[1]), min(W, b[2]), min(H, b[3])]; w, h = b[2] - b[0], b[3] - b[1]
        if min(w, h) < 16 or max(w, h) > .45 * max(W, H) or max(w, h) / max(1, min(w, h)) > 4.5: continue
        ink = (g[b[1]:b[3], b[0]:b[2]] < 110).mean()
        if not .05 < ink < .6: continue
        if any(inter(b, q) > .3 * min(area(b), area(q)) for q in strong + [o[2] for o in out]): continue
        out.append((l, c, b))
    return out

def find_regions(M, im, sfx_tiles=False, faint=True, conf_min=.7):  # .6 in the round-2 measurement; .7 chosen afterwards from those pages (unconfirmed)
    """Bubbles and captions: what the detector is sure of. Sound effects and tiny balloons: what it
    half-believes, kept only if the reader then reads short kana there with confidence."""
    W, H = im.size; D = M.detect(im, th=.08); out = []
    bubbles = [b for l, c, b in D if l == 0 and c > .4]; weak_bub = [b for l, c, b in D if l == 0 and c <= .4]
    texts = [(l, c, b) for l, c, b in D if l != 0 and c > .4]
    for l, c, b in texts:
        b = [max(0, b[0]), max(0, b[1]), min(W, b[2]), min(H, b[3])]
        if b[2] - b[0] < 12 or b[3] - b[1] < 12: continue
        bub = max(bubbles, key=lambda q: inter(b, q), default=None)
        if bub is not None and inter(b, bub) < .6 * area(b): bub = None
        ja = M.ocr(im.crop((max(0, b[0] - 4), max(0, b[1] - 4), b[2] + 4, b[3] + 4)))
        if not JA.search(ja): continue
        kind = 'bubble' if bub is not None else ('sfx' if KANA_ONLY.match(ja) and len(ja) <= 9 else 'caption')
        out.append(dict(kind=kind, box=b, bubble=bub, score=round(c, 2), ja=ja, en=''))
    if faint:
        for l, c, b in faint_candidates(im, D, [t[2] for t in texts]):
            ja, p = M.ocr(im.crop((max(0, b[0] - 4), max(0, b[1] - 4), b[2] + 4, b[3] + 4)), conf=True)
            if p < conf_min or not SFX_OK.match(ja) or not 1 < len(ja) <= 7 or not JA.search(ja): continue
            bub = max(bubbles + weak_bub, key=lambda q: inter(b, q), default=None)
            if bub is not None and (inter(b, bub) < .6 * area(b) or area(bub) > 6 * area(b)): bub = None
            g = np.asarray(im.convert('L'))[b[1]:b[3], b[0]:b[2]]
            in_balloon = bub is not None and (g > 200).mean() > .6   # white inside: a small balloon, not art
            out.append(dict(kind='bubble' if in_balloon else 'sfx', box=b, bubble=bub if in_balloon else None,
                            score=round(c, 2), ja=ja, en='', faint=round(p, 2)))
    out.sort(key=lambda r: (r['box'][1] // (H // 6), -r['box'][2]))  # rough manga order: top band first, right to left
    for i, r in enumerate(out): r['id'] = i + 1
    return out

# ---------------------------------------------------------------- series memory
def load_memory(path):
    m = dict(series='', names={}, terms={}, voices={}, notes=[], sfx={}, volumes=[])
    if path and os.path.exists(path): m.update(json.load(open(path, encoding='utf8')))
    return m
def memory_issues(mem, regions):
    """A name or term the memory fixes must come out the same way every time."""
    bad = []
    for r in regions:
        for ja, en in {**mem['names'], **mem['terms']}.items():
            if ja in r['ja'] and r.get('en') and not any(e.lower() in r['en'].lower() for e in en.split('|')):
                bad.append(dict(id=r['id'], ja=ja, want=en, got=r['en']))
    return bad
ROMA = dict(zip('アイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワヲンガギグゲゴザジズゼゾダヂヅデドバビブベボパピプペポ',
    'a i u e o ka ki ku ke ko sa shi su se so ta chi tsu te to na ni nu ne no ha hi fu he ho ma mi mu me mo ya yu yo ra ri ru re ro wa o n ga gi gu ge go za ji zu ze zo da ji zu de do ba bi bu be bo pa pi pu pe po'.split()))
def romaji(s):
    """Fallback for a sound effect nobody translated: spell it out, never leave it blank."""
    o = ''
    for ch in s:
        if 'ぁ' <= ch <= 'ゖ': ch = chr(ord(ch) + 96)
        if ch in 'ッ': o += '-'
        elif ch == 'ー': o += o[-1:] if o else ''
        elif ch in 'ャュョ': o = o[:-1] + 'y' + ROMA[{'ャ': 'ヤ', 'ュ': 'ユ', 'ョ': 'ヨ'}[ch]][1:]
        else: o += ROMA.get(ch, '')
    return o.upper().strip('-') or '!'

# ---------------------------------------------------------------- erasing and art repair
def tone_fill(img, mask, T=36, ctx=20, R=150):
    """Repair dot shading: copy the nearby tile whose dots line up with the surroundings."""
    img = img.copy(); unk = mask > 0; H, W = img.shape
    ys, xs = np.where(unk); tiles = sorted({(y // T, x // T) for y, x in zip(ys, xs)})
    def known(t):
        y, x = t[0] * T, t[1] * T; return -(~unk[max(0, y - ctx):y + T + ctx, max(0, x - ctx):x + T + ctx]).mean()
    while tiles:
        tiles.sort(key=known); ty, tx = tiles.pop(0); y, x = ty * T, tx * T
        y0, y1, x0, x1 = max(0, y - ctx), min(H, y + T + ctx), max(0, x - ctx), min(W, x + T + ctx)
        need = np.zeros((y1 - y0, x1 - x0), np.uint8); need[y - y0:y - y0 + T, x - x0:x - x0 + T] = 1; need &= unk[y0:y1, x0:x1].astype(np.uint8)
        if not need.any(): continue
        k = (~unk[y0:y1, x0:x1]).astype(np.uint8)
        sy0, sy1, sx0, sx1 = max(0, y0 - R), min(H, y1 + R), max(0, x0 - R), min(W, x1 + R)
        S = img[sy0:sy1, sx0:sx1].astype(np.float32); U = unk[sy0:sy1, sx0:sx1].astype(np.float32)
        c = cv2.matchTemplate(S, img[y0:y1, x0:x1].astype(np.float32), cv2.TM_SQDIFF, mask=k.astype(np.float32))
        bad = cv2.matchTemplate(U, need.astype(np.float32), cv2.TM_CCORR) > .5
        c[bad] = 1e18; c[~np.isfinite(c)] = 1e18; _, _, (mx, my), _ = cv2.minMaxLoc(c)
        src = img[sy0 + my:sy0 + my + y1 - y0, sx0 + mx:sx0 + mx + x1 - x0]
        n = need > 0; img[y0:y1, x0:x1][n] = src[n]; unk[y0:y1, x0:x1][n] = False
    return img

def interior(img, bub, txt, pad=14):
    """The white inside of the bubble that holds text box `txt` (None if no white shape is there).
    Bubbles are often cut by a panel border or the page edge, so the search runs a little past the
    detector's bubble box (to meet the border line) and the result is clipped to that box."""
    H, W = img.shape; bx0, by0, bx1, by1 = bub
    x0, y0, x1, y1 = max(0, bx0 - pad), max(0, by0 - pad), min(W, bx1 + pad), min(H, by1 + pad); c = img[y0:y1, x0:x1]
    a, b, d, e = txt[0] - x0, txt[1] - y0, txt[2] - x0, txt[3] - y0
    w = (c > 190).astype(np.uint8); w[max(0, b + 4):e - 4, max(0, a + 4):d - 4] = 1
    cy, cx = min(w.shape[0] - 1, max(0, (b + e) // 2)), min(w.shape[1] - 1, max(0, (a + d) // 2))
    n, l = cv2.connectedComponents(w, connectivity=4); m = (l == l[cy, cx]).astype(np.uint8)
    clip = np.zeros_like(m); clip[max(0, by0 - 6 - y0):by1 + 6 - y0, max(0, bx0 - 6 - x0):bx1 + 6 - x0] = 1; m &= clip
    m = cv2.morphologyEx(m, cv2.MORPH_OPEN, np.ones((7, 7), np.uint8))
    cs, _ = cv2.findContours(m, cv2.RETR_EXTERNAL, cv2.CHAIN_APPROX_NONE)
    if not cs: return None
    g = np.zeros_like(m); cv2.drawContours(g, [max(cs, key=cv2.contourArea)], -1, 1, -1)
    if g.sum() < .5 * area(txt) or g.sum() > 1.2 * area(bub): return None
    # mostly art inside (a "bubble" that is really a caption drawn over the picture): not a white shape
    if (c[g > 0] > 190).mean() < .7: return None
    M = np.zeros(img.shape, np.uint8); M[y0:y1, x0:x1] = g; return M

def glyph_mask(orig, box, pad=10):
    H, W = orig.shape; x0, y0, x1, y1 = max(0, box[0] - pad), max(0, box[1] - pad), min(W, box[2] + pad), min(H, box[3] + pad)
    c = (orig[y0:y1, x0:x1] < 128).astype(np.uint8); k, l, st, _ = cv2.connectedComponentsWithStats(c, connectivity=8); g = np.zeros_like(c)
    lim = .95 * max(x1 - x0, y1 - y0)
    for i in range(1, k):
        touches = st[i, 0] == 0 or st[i, 1] == 0 or st[i, 0] + st[i, 2] == c.shape[1] or st[i, 1] + st[i, 3] == c.shape[0]
        if st[i, 4] >= 12 and max(st[i, 2], st[i, 3]) < lim and not touches: g[l == i] = 1  # art lines run out of the box; glyphs don't
    M = np.zeros(orig.shape, np.uint8); M[y0:y1, x0:x1] = cv2.dilate(g, np.ones((9, 9), np.uint8)); return M

# ---------------------------------------------------------------- lettering
PRO = {'I', "I'M", "I'VE", "I'LL", "I'D"}
def fix(w):  # serif I only for the pronoun, as letterers do
    core = w.strip('.,!?…—"'); return (w if core in PRO else w.replace('I', 'l')).replace("'", '’')
_fc = {}
def font(fp, px):
    if (fp, px) not in _fc: _fc[fp, px] = ImageFont.truetype(F(fp), px)
    return _fc[fp, px]
def word(w, fp, size, stroke=0, S=4, fixI=True):
    f = font(fp, size * S); t = fix(w) if fixI else w
    im = Image.new('L', (max(1, int(f.getlength(t)) + 2 * stroke * S + 8 + size * S // 4), int(size * S * 1.5)), 0)
    ImageDraw.Draw(im).text((stroke * S + 4, 0), t, fill=255, font=f, stroke_width=stroke * S); return im, S
def width(w, fp, size, sq): return font(fp, size * 4).getlength(fix(w)) / 4 * sq
def layout(words, m, fp, cap, sq=.9, mar=9, mn=20):
    """Largest size and most bubble-shaped line breaks that fit inside mask m. None if nothing fits."""
    d = cv2.distanceTransform(cv2.copyMakeBorder(m, 1, 1, 1, 1, cv2.BORDER_CONSTANT, value=0), cv2.DIST_L2, 5)[1:-1, 1:-1]; ok = d > mar
    if not ok.any(): return None
    ys, xs = np.where(ok); r = np.where(d > d.max() * .55); cx = .5 * np.mean(xs) + .5 * np.mean(r[1]); cy = .5 * (ys.min() + ys.max()) * .35 + np.mean(ys) * .65
    best = None; N = len(words); q = int(cx)
    for size in range(cap, mn - 1, -1):
        lh = size; ws = [width(w, fp, size, sq) for w in words]; sp = size * .27
        for k in range(1, min(N, 12) + 1):
            av = []
            for i in range(k):
                yc = cy + (i - (k - 1) / 2) * lh; a, b = int(yc - size * .36), int(yc + size * .36)
                if a < 0 or b >= ok.shape[0]: av.append(0); continue
                L = R = 1e9
                for y in range(a, b + 1, 3):
                    if not ok[y, q]: L = R = 0; break
                    z = np.where(~ok[y, :q])[0]; L = min(L, q - (z[-1] if len(z) else 0)); z = np.where(~ok[y, q:])[0]; R = min(R, z[0] if len(z) else ok.shape[1] - q)
                av.append(2 * min(L, R))
            if min(av) <= 0: continue
            INF = 1e18; D = [[INF] * (N + 1) for _ in range(k + 1)]; P = {}; D[0][0] = 0; tgt = sum(ws) + sp * (N - k); shape = np.array(av) / sum(av) * tgt
            for i in range(k):
                for s in range(N):
                    if D[i][s] >= INF: continue
                    w = -sp
                    for e in range(s + 1, N + 1):
                        w += ws[e - 1] + sp
                        if w > av[i]: break
                        c = D[i][s] + .45 * ((w - shape[i]) / size) ** 2
                        if words[e - 1] in ('A', 'THE', 'I', 'AN', 'TO', 'OF', 'FROM', 'MY') and e < N: c += 1.2
                        if e == s + 1 and len(words[s]) < 5 and k > 1: c += 1.6
                        if c < D[i + 1][e]: D[i + 1][e] = c; P[i + 1, e] = s
            if D[k][N] < INF:
                c = D[k][N] / k + k * .15 + abs(cap - size) * .42
                if best is None or c < best[0]:
                    e = N; ln = []
                    for i in range(k, 0, -1): s = P[i, e]; ln.insert(0, words[s:e]); e = s
                    best = (c, size, ln)
        if best and size < best[1] - 6: break
    return (best[1], best[2], cx, cy) if best else None
def setline(cv, ws, fp, size, cx, yc, sq=.9, halo=0):
    sp = size * .27; W = sum(width(w, fp, size, sq) for w in ws) + sp * (len(ws) - 1); asc = font(fp, 400).getbbox('H'); mid = (asc[1] + asc[3]) / 2 / 400 * size
    for col, st in ([(255, halo)] if halo else []) + [(0, 0)]:
        x = cx - W / 2
        for w in ws:
            im, S = word(w, fp, size, stroke=st); im = im.resize((max(1, round(im.width * sq / S)), round(im.height / S)), Image.LANCZOS)
            cv.paste(col, (round(x - (4 / S + st) * sq), round(yc - mid)), im); x += width(w, fp, size, sq) + sp
def draw_sfx(cv, t, box, dark_bg=False):
    """A sound effect, redrawn in a display face to fill the place the Japanese one had."""
    bw, bh = box[2] - box[0], box[3] - box[1]; tall = bh > 1.4 * bw; L, Wd = (bh, bw) if tall else (bw, bh)
    f = font(FS, 200); b = f.getbbox(t); tw, th = b[2] - b[0], b[3] - b[1]
    sc = min(L / tw, Wd / th, 1.6 * Wd / th if not tall else 9); sc = min(L / tw, max(sc, .0)); size = max(14, int(200 * sc))
    for col, st in [(0 if dark_bg else 255, max(2, size // 12)), (255 if dark_bg else 0, 0)]:
        f = font(FS, size * 2); b = f.getbbox(t, stroke_width=st * 2); im = Image.new('L', (b[2] - b[0] + 8, b[3] - b[1] + 8), 0)
        ImageDraw.Draw(im).text((4 - b[0], 4 - b[1]), t, fill=255, font=f, stroke_width=st * 2)
        im = im.resize((max(1, im.width // 2), max(1, im.height // 2)), Image.LANCZOS)
        if tall: im = im.rotate(-90, expand=True, resample=Image.BICUBIC)
        cv.paste(col, (round((box[0] + box[2]) / 2 - im.width / 2), round((box[1] + box[3]) / 2 - im.height / 2)), im)
    return size

def render_page(im, regions, mem=None):
    """Returns (English page, per-page facts). Touches pixels only inside the found text places."""
    t0 = time.time(); W, H = im.size; orig = np.asarray(im.convert('L')).copy(); img = orig.copy(); k = W / 1414
    cap, mn = round(44 * k), round(20 * k); jobs = []; M = np.zeros_like(img); touched = np.zeros_like(img); facts = dict(overflow=[], small=[], skipped=[], lettered=0, sfx=0)
    for r in regions:
        en = (r.get('en') or '').strip(); x0, y0, x1, y1 = r['box']
        if r['kind'] == 'sfx' and not en: en = (mem or {}).get('sfx', {}).get(r['ja']) or romaji(r['ja'])
        if en == '=' or not en: facts['skipped'].append(r['id']); continue  # '=' means: leave as drawn
        en = en.upper(); m = interior(orig, r['bubble'], r['box']) if r['kind'] == 'bubble' else None
        if m is not None:
            core = cv2.erode(m, np.ones((5, 5), np.uint8)); tb = np.zeros_like(m); tb[max(0, y0 - 8):y1 + 8, max(0, x0 - 8):x1 + 8] = 1; core &= tb
            img[core > 0] = 255; touched |= m; jobs.append((r, en, m, 0))
        else:
            g = glyph_mask(orig, r['box']); bx = [max(0, x0 - 14), max(0, y0 - 14), min(W, x1 + 14), min(H, y1 + 14)]
            bg = orig[bx[1]:bx[3], bx[0]:bx[2]][g[bx[1]:bx[3], bx[0]:bx[2]] == 0]
            white = bg.size == 0 or (bg > 215).mean() > .93; dark = bg.size and np.median(bg) < 90
            if white: img[g > 0] = 255
            elif dark: img[g > 0] = np.minimum(img[g > 0], int(np.percentile(bg, 20)))
            else: M |= g
            if dark: # white glyphs on black: erase those instead
                c = np.zeros_like(g); c[bx[1]:bx[3], bx[0]:bx[2]] = (orig[bx[1]:bx[3], bx[0]:bx[2]] > 160).astype(np.uint8); c = cv2.dilate(c, np.ones((7, 7), np.uint8)); img[c > 0] = int(np.percentile(bg, 30))
            rect = np.zeros_like(img); e = 0 if r['kind'] == 'sfx' else int((x1 - x0) * .2) + 10
            rect[bx[1]:bx[3], max(0, bx[0] - e):min(W, bx[2] + e)] = 1; touched |= rect; jobs.append((r, en, rect, 2 if dark else 1))
    if M.any(): img = tone_fill(img, M)
    t1 = time.time(); cv = Image.fromarray(img)
    for r, en, m, free in jobs:
        if r['kind'] == 'sfx' and free: draw_sfx(cv, en, r['box'], dark_bg=free == 2); facts['sfx'] += 1; continue
        ws = en.split(); fp = FI if free else FB
        lay = layout(ws, m, fp, cap, mn=mn, mar=4 if free else 9) or layout(ws, m, fp, mn - 1, mn=round(13 * k), mar=4)
        if lay is None:  # nothing fits: letter small across the widest part and report it, never drop the line
            facts['overflow'].append(r['id']); ys, xs = np.where(m > 0); size = round(13 * k); line = []; lines = [line]; maxw = xs.max() - xs.min()
            for w in ws:
                if line and sum(width(x, fp, size, .9) + size * .27 for x in line + [w]) > maxw: line = []; lines.append(line)
                line.append(w)
            lay = (size, lines, xs.mean(), ys.mean())
        if len(ws) == 1 and lay[0] < round(30 * k) and r['box'][3] - r['box'][1] > 2 * (r['box'][2] - r['box'][0]):
            draw_sfx(cv, en, r['box']); facts['lettered'] += 1; continue  # one long word in a tall thin bubble: turn it, as letterers do
        if lay[0] < round(17 * k) and r['id'] not in facts['overflow']: facts['small'].append(r['id'])
        s, ln, cx, cy = lay
        for i, l in enumerate(ln): setline(cv, l, fp, s, cx, cy + (i - (len(ln) - 1) / 2) * s, halo=round(4 * k) if free else 0)
        facts['lettered'] += 1
    out = np.asarray(cv); outside = cv2.dilate(touched, np.ones((25, 25), np.uint8)) == 0
    facts['changed_outside_px'] = int((np.abs(out.astype(int) - orig)[outside] > 24).sum()); facts['clean_s'] = round(t1 - t0, 2); facts['letter_s'] = round(time.time() - t1, 2)
    return cv, facts

# ---------------------------------------------------------------- translation backends
PROMPT = """You are lettering the official English edition of a manga. Attached: one page, with numbered boxes.
Series memory (names, terms and voices are fixed; use them exactly):
{memory}
Earlier lines for context:
{context}
Lines on this page as read by OCR (OCR drops and swaps characters: trust the picture over this text):
{lines}
Reply with JSON only: {{"lines": {{"<id>": "<English>"}}, "new_names": {{"<ja>": "<en>"}}, "voices": {{"<character>": "<how they talk>"}}}}.
Sound effects (kind sfx): one short English sound word. Use "=" for anything that must stay as drawn (logos, page numbers)."""
CHECK = """Two pictures: the original Japanese page and the finished English page. For every bubble, caption and sound effect,
read the Japanese in the picture yourself and compare it with the English lettered in its place.
Reply with JSON only: {{"fixes": {{"<id>": "<better English>"}}, "leftover_japanese": <count>, "overflow": [<ids>], "notes": "<short>"}}.
Fix only real errors of meaning, a wrong speaker's voice, a name that differs from the series memory, or text that does not fit.
Series memory:
{memory}
Current lines:
{lines}"""
def reply_json(t):
    """The JSON object in a model's reply (some models wrap it in prose or a code fence)."""
    return json.loads(t[t.index('{'):t.rindex('}') + 1])
def online_call(a, prompt, images):
    """One request to the online model the person chose (--api). Sends the page pictures and the prompt, nothing else.
    Returns (reply JSON, {"input_tokens", "output_tokens"})."""
    import base64
    b64 = [base64.standard_b64encode(b).decode() for b in images]
    if a.api == 'anthropic':
        # Anthropic's own SDK (pip install anthropic). Credentials as the SDK finds them: an `ant auth login`
        # sign-in or ANTHROPIC_API_KEY.
        import anthropic
        client = anthropic.Anthropic(**({'base_url': a.api_url} if a.api_url else {}))
        content = [dict(type='image', source=dict(type='base64', media_type='image/jpeg', data=d)) for d in b64] + [dict(type='text', text=prompt)]
        extra = {} if a.api_url else dict(betas=['server-side-fallback-2026-07-01'], fallbacks='default')  # a declined page is retried on a fallback model
        r = client.beta.messages.create(model=a.model, max_tokens=16000, output_config=dict(effort='medium'),
                                        messages=[dict(role='user', content=content)], **extra)
        if r.stop_reason == 'refusal':
            print('the model declined this page; its lines stay as drawn', file=sys.stderr); return dict(lines={}, fixes={}), {}
        t = ''.join(b.text for b in r.content if b.type == 'text')
        return reply_json(t), dict(input_tokens=r.usage.input_tokens, output_tokens=r.usage.output_tokens)
    # Any service or local server that speaks the common chat-completions format: POST <api-url>/chat/completions.
    import urllib.request
    key = os.environ.get(a.api_key_env or 'OPENAI_API_KEY', '')
    content = [dict(type='text', text=prompt)] + [dict(type='image_url', image_url=dict(url='data:image/jpeg;base64,' + d)) for d in b64]
    req = urllib.request.Request(a.api_url.rstrip('/') + '/chat/completions', json.dumps(dict(model=a.model, messages=[dict(role='user', content=content)])).encode(),
                                 {'content-type': 'application/json', **({'authorization': 'Bearer ' + key} if key else {})})
    r = json.load(urllib.request.urlopen(req, timeout=600)); u = r.get('usage') or {}
    return reply_json(r['choices'][0]['message']['content'] or ''), dict(input_tokens=u.get('prompt_tokens', 0), output_tokens=u.get('completion_tokens', 0))
def jpeg(im, w=1100):
    im = im.convert('L'); im = im.resize((w, round(im.height * w / im.width)), Image.LANCZOS); b = io.BytesIO(); im.save(b, 'JPEG', quality=80); return b.getvalue()
def numbered(im, regions, w=1100):
    im = im.convert('RGB'); d = ImageDraw.Draw(im); f = font(FB, max(22, im.width // 45))
    for r in regions:
        col = dict(bubble=(196, 22, 31), caption=(20, 90, 200), sfx=(0, 140, 60))[r['kind']]; b = r['box']; d.rectangle(b, outline=col, width=3)
        t = str(r['id']); tw = d.textlength(t, font=f); d.rectangle([b[0], b[1] - f.size, b[0] + tw + 8, b[1]], fill=col); d.text((b[0] + 4, b[1] - f.size - 2), t, fill='white', font=f)
    return im.resize((w, round(im.height * w / im.width)), Image.LANCZOS)

# ---------------------------------------------------------------- the translator plug-in point
# Every translator gets the same request and gives the same reply, one page at a time, in reading order:
#   request  {"format": 1, "series": str, "names": {ja: en}, "terms": {ja: en}, "voices": {who: how}, "notes": [str],
#             "sfx": {ja: en}, "context": [{"ja": str, "en": str}, ...up to 30 earlier lines],
#             "page": int, "lines": [{"id": int, "kind": "bubble|caption|sfx", "ja": str}],
#             "picture_jpeg_base64": str (only if the translator asks for the page picture)}
#   reply    {"lines": {"<id>": "<English>"}, "new_names": {ja: en} (optional), "voices": {...} (optional)}
# "=" as the English means: leave this place as drawn.
def translation_request(mem, ctx, page, regions):
    return dict(format=1, series=mem.get('series', ''), names=mem['names'], terms=mem['terms'], voices=mem['voices'], notes=mem['notes'], sfx=mem['sfx'],
                context=ctx[-30:], page=page, lines=[dict(id=r['id'], kind=r['kind'], ja=r['ja']) for r in regions])
class LocalTranslator:
    """Default. A model on this computer, run as a separate program (ADR 0007): it is started once, then gets one
    request per line on stdin and answers one reply per line on stdout. Nothing leaves the computer."""
    wants_picture = False
    def __init__(s, cmd):
        import shlex, subprocess
        cmd = cmd or os.environ.get('INKREEL_TRANSLATE_LOCAL')
        if not cmd: sys.exit('no local translator set: pass --translator "<command>" or set INKREEL_TRANSLATE_LOCAL (see README: Translator plug-in)')
        s.p = subprocess.Popen(shlex.split(cmd), stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, encoding='utf8', bufsize=1)
    def translate(s, req, picture=None):
        if picture: import base64; req = dict(req, picture_jpeg_base64=base64.b64encode(picture()).decode())
        s.p.stdin.write(json.dumps(req, ensure_ascii=False) + '\n'); s.p.stdin.flush(); line = s.p.stdout.readline()
        if not line: sys.exit('the local translator stopped without answering')
        out = json.loads(line); out['lines'] = {str(k): str(w) for k, w in out.get('lines', {}).items()}; return out
    def close(s): s.p.stdin.close(); s.p.wait(timeout=60)
class ServiceTranslator:
    """Opt-in. Sends the page picture, its lines and the series memory to the online model chosen with --api
    (anthropic, or any service speaking the common chat-completions format). Anthropic path NEVER RUN (no key in the trial)."""
    wants_picture = True
    def __init__(s, a): s.a = a; s.use = dict(input_tokens=0, output_tokens=0)
    def translate(s, req, picture=None):
        ms = json.dumps({k: req[k] for k in ('names', 'terms', 'voices', 'notes', 'sfx')}, ensure_ascii=False)
        out, u = online_call(s.a, PROMPT.format(memory=ms, context='\n'.join(f"{c['ja']} => {c['en']}" for c in req['context']),
                             lines='\n'.join(f"{l['id']} [{l['kind']}] {l['ja']}" for l in req['lines'])), [picture()] if picture else [])
        for k in s.use: s.use[k] += u.get(k, 0)
        return out
    def close(s): print('tokens', s.use)

# ---------------------------------------------------------------- commands
def pj(work, i): return os.path.join(work, 'pages', f'{i:04d}.json')
def sel(a, n):
    if not a.pages: return list(range(n))
    out = []
    for part in a.pages.split(','):
        lo, _, hi = part.partition('-'); out += range(int(lo), int(hi or lo) + 1)
    return [i for i in out if i < n]
def cmd_read(a):
    v = Volume(a.volume); os.makedirs(os.path.join(a.work, 'pages'), exist_ok=True); os.makedirs(os.path.join(a.work, 'sheets'), exist_ok=True); M = None
    json.dump(dict(volume=v.path, fingerprint=v.fingerprint(), pages=v.names), open(os.path.join(a.work, 'volume.json'), 'w'), ensure_ascii=False)
    for i in sel(a, len(v.names)):
        if os.path.exists(pj(a.work, i)) and not a.force: continue
        M = M or Models(a.threads); t0 = time.time(); im = v.image(v.names[i]); R = find_regions(M, im, a.sfx_zoom)
        json.dump(dict(index=i, name=v.names[i], size=im.size, read_s=round(time.time() - t0, 2), regions=R), open(pj(a.work, i), 'w'), ensure_ascii=False, indent=1)
        numbered(im, R).save(os.path.join(a.work, 'sheets', f'{i:04d}-ja.jpg'), quality=82)
        print(i, v.names[i], len(R), 'places', round(time.time() - t0, 1), 's', flush=True)
def cmd_translate(a):
    v = Volume(a.volume); mem = load_memory(a.memory); idx = sel(a, len(v.names))
    if a.backend == 'manual':  # a person, or an assistant standing in for the service, fills <work>/lines.json
        lf = os.path.join(a.work, 'lines.json')
        if not os.path.exists(lf):
            json.dump({f'{i:04d}': {str(r['id']): dict(kind=r['kind'], ja=r['ja'], en='') for r in json.load(open(pj(a.work, i)))['regions']} for i in idx if os.path.exists(pj(a.work, i))}, open(lf, 'w'), ensure_ascii=False, indent=1)
            print('wrote', lf, '- fill the "en" fields (sheets/*-ja.jpg show the numbered places), then run translate again'); return
        L = json.load(open(lf, encoding='utf8'))
        for k, lines in L.items():
            p = json.load(open(pj(a.work, int(k))))
            for r in p['regions']:
                e = lines.get(str(r['id']));
                if isinstance(e, dict): r['kind'] = e.get('kind', r['kind'])  # the reader may correct what a place is (e.g. caption -> sfx)
                if e is not None: r['en'] = e['en'] if isinstance(e, dict) else e
            p['memory_issues'] = memory_issues(mem, p['regions']); json.dump(p, open(pj(a.work, int(k)), 'w'), ensure_ascii=False, indent=1)
            if p['memory_issues']: print(k, 'memory:', p['memory_issues'])
        return
    tr = (LocalTranslator(a.translator) if a.backend == 'local' else ServiceTranslator(a)); ctx = []
    for i in idx:
        if not os.path.exists(pj(a.work, i)): continue   # page not read yet
        p = json.load(open(pj(a.work, i)))
        if not p['regions']: continue
        req = translation_request(mem, ctx, i, p['regions'])
        out = tr.translate(req, (lambda: jpeg(numbered(v.image(p['name']), p['regions']))) if tr.wants_picture or a.send_picture else None)
        for r in p['regions']:
            r['en'] = out['lines'].get(str(r['id']), ''); ctx.append(dict(ja=r['ja'], en=r['en']))
        mem['names'].update({k: w for k, w in out.get('new_names', {}).items() if k not in mem['names']}); mem['voices'].update(out.get('voices', {}))
        p['memory_issues'] = memory_issues(mem, p['regions']); json.dump(p, open(pj(a.work, i), 'w'), ensure_ascii=False, indent=1); print(i, len(out['lines']), 'lines', flush=True)
    tr.close()
    if a.memory: json.dump(mem, open(a.memory, 'w'), ensure_ascii=False, indent=1)
# Only into the Profile's own folder, where Inkreel's reader finds it: never a folder of the person's choosing.
def out_dir(a, fp): return os.path.join(a.data, 'profiles', str(a.profile), 'translations', fp, 'en')
def cmd_render(a):
    v = Volume(a.volume); mem = load_memory(a.memory); fp = v.fingerprint(); out = out_dir(a, fp); os.makedirs(out, exist_ok=True)
    assert not os.path.abspath(out).startswith(v.path + os.sep), 'refusing to write inside the book'
    man = dict(format=1, language='en', source_fingerprint=fp, source_pages=len(v.names), engine=a.engine, credit=mem.get('credit', ''), pages={})
    mf = os.path.join(out, 'manifest.json')
    if os.path.exists(mf): man['pages'] = json.load(open(mf)).get('pages', {})
    for i in sel(a, len(v.names)):
        if not os.path.exists(pj(a.work, i)): continue
        p = json.load(open(pj(a.work, i))); im = v.image(p['name']); t0 = time.time(); cv, facts = render_page(im, p['regions'], mem)
        name = f'{i + 1:04d}.jpg'; cv.save(os.path.join(out, name), quality=92); man['pages'][str(i)] = name
        p['render'] = facts; json.dump(p, open(pj(a.work, i), 'w'), ensure_ascii=False, indent=1)
        side = Image.new('RGB', (2200, round(im.height * 1100 / im.width)), 'white'); side.paste(numbered(im, p['regions']), (0, 0)); side.paste(cv.convert('RGB').resize((1100, side.height), Image.LANCZOS), (1100, 0))
        side.save(os.path.join(a.work, 'sheets', f'{i:04d}-check.jpg'), quality=80)
        print(i, name, facts, flush=True)
    json.dump(man, open(mf, 'w'), indent=1); print('translated copy:', out)
def cmd_check(a):
    """Second reader. manual: reads sheets/*-check.jpg and writes fixes into lines.json. claude: asks the service, applies fixes."""
    v = Volume(a.volume); mem = load_memory(a.memory); out = out_dir(a, v.fingerprint()); n = 0
    for i in sel(a, len(v.names)):
        if not os.path.exists(pj(a.work, i)): continue
        p = json.load(open(pj(a.work, i)))
        if a.backend == 'service' and p['regions']:
            lines = '\n'.join(f"{r['id']} [{r['kind']}] {r['en']}" for r in p['regions'])
            res, u = online_call(a, CHECK.format(memory=json.dumps(mem, ensure_ascii=False), lines=lines), [jpeg(numbered(v.image(p['name']), p['regions'])), open(os.path.join(out, f'{i + 1:04d}.jpg'), 'rb').read()])
            for r in p['regions']:
                if str(r['id']) in res.get('fixes', {}): r['en_first'] = r['en']; r['en'] = res['fixes'][str(r['id'])]; n += 1
            p['second_reader'] = res; json.dump(p, open(pj(a.work, i), 'w'), ensure_ascii=False, indent=1)
        f = p.get('render', {}); print(i, 'overflow', f.get('overflow'), 'small', f.get('small'), 'skipped', f.get('skipped'), 'memory', p.get('memory_issues'))
    print(n, 'lines changed by the second reader; run render again to letter them')
def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter); ap.add_argument('cmd', choices=['read', 'translate', 'render', 'check', 'all'])
    ap.add_argument('volume'); ap.add_argument('--work', required=True); ap.add_argument('--pages', help='e.g. 10-29 (0-based); default all')
    ap.add_argument('--data', default=os.environ.get('INKREEL_DATA_DIR', os.path.expanduser('~/.local/share/inkreel'))); ap.add_argument('--profile', default='1')
    ap.add_argument('--memory', help='series memory JSON, shared by every volume of the series'); ap.add_argument('--backend', default='local', choices=['local', 'manual', 'service'], help='local: a model on this computer (default); manual: fill lines.json by hand; service: an online model (--api), opt-in')
    ap.add_argument('--translator', help='command that runs the local translator (or set INKREEL_TRANSLATE_LOCAL)'); ap.add_argument('--send-picture', action='store_true', help='also give the local translator the page picture')
    ap.add_argument('--api', default='anthropic', choices=['anthropic', 'openai'], help='service: anthropic (default) or openai = any service or local server speaking the chat-completions format')
    ap.add_argument('--api-url', help='service: the API address (required with --api openai, e.g. https://api.openai.com/v1 or http://localhost:11434/v1)')
    ap.add_argument('--api-key-env', help='service with --api openai: the environment variable holding the key (default OPENAI_API_KEY; none needed for a local server)')
    ap.add_argument('--model', help='service: the model name (default claude-opus-5-6 with --api anthropic; required with --api openai)'); ap.add_argument('--engine', default=''); ap.add_argument('--threads', type=int, default=3); ap.add_argument('--force', action='store_true'); ap.add_argument('--sfx-zoom', action='store_true', help='second, zoomed pass that looks for drawn sound effects (6 more detector runs a page)')
    a = ap.parse_args(); a.engine = a.engine or a.backend
    if a.backend == 'service' and a.api == 'openai' and not (a.api_url and a.model): ap.error('--api openai needs --api-url and --model')
    a.model = a.model or ('claude-opus-5-6' if a.api == 'anthropic' else None)
    print('Note:', NOTICE, file=sys.stderr)
    for c in (['read', 'translate', 'render', 'check', 'render'] if a.cmd == 'all' else [a.cmd]): globals()['cmd_' + c](a)
if __name__ == '__main__': main()
