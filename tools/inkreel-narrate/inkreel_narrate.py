#!/usr/bin/env python3
"""inkreel-narrate: make the spoken edition of a comic (a trial helper, Apache-2.0).

Input: the page pictures and the lines already found and read on them by inkreel-translate
(its --work folder: pages/NNNN.json with regions {box, kind, ja, en}).
Output: narration.json (format "inkreel-narration", version 1): for every page, the panels in
reading order, each with a short description of the picture and its lines (speaker, kind, text).

Steps, all on this computer:
  panels   find the panels on each page (flood-fill of the white gutters) and order them
  describe optional: a small picture-describing model writes one sentence per panel
  write    put it together; `--say` prints what the reader would hear
"""
import argparse, json, os, sys, time
from pathlib import Path


def find_panels(img_gray, min_frac=0.015):
    """Panels = what is left when the page-white connected to the page edge is taken away."""
    import cv2, numpy as np
    h, w = img_gray.shape
    scale = 800.0 / h
    small = cv2.resize(img_gray, (int(w * scale), 800), interpolation=cv2.INTER_AREA)
    sh, sw = small.shape
    white = (small > 225).astype(np.uint8)
    # close hairline gaps in panel borders so the gutter can't leak into a panel
    ink = cv2.dilate(1 - white, np.ones((3, 3), np.uint8))
    white = 1 - ink
    pad = cv2.copyMakeBorder(white, 2, 2, 2, 2, cv2.BORDER_CONSTANT, value=1)
    mask = np.zeros((pad.shape[0] + 2, pad.shape[1] + 2), np.uint8)
    cv2.floodFill(pad, mask, (0, 0), 2)
    fg = (pad[2:-2, 2:-2] != 2).astype(np.uint8)
    # gutters thinner than 5 px (at 800 high) still separate panels: erode a little before labelling
    fg = cv2.morphologyEx(fg, cv2.MORPH_OPEN, np.ones((5, 5), np.uint8))
    n, lab, stats, _ = cv2.connectedComponentsWithStats(fg, 8)
    boxes = []
    for i in range(1, n):
        x, y, bw, bh, area = stats[i]
        if bw * bh < min_frac * sw * sh or bw < 0.06 * sw or bh < 0.04 * sh:
            continue
        boxes.append([int(x / scale), int(y / scale), int((x + bw) / scale), int((y + bh) / scale)])
    # drop boxes mostly inside a bigger one
    boxes.sort(key=lambda b: -(b[2] - b[0]) * (b[3] - b[1]))
    keep = []
    for b in boxes:
        a = (b[2] - b[0]) * (b[3] - b[1])
        inside = False
        for k in keep:
            ix = max(0, min(b[2], k[2]) - max(b[0], k[0])); iy = max(0, min(b[3], k[3]) - max(b[1], k[1]))
            if ix * iy > 0.7 * a:
                inside = True
        if not inside:
            keep.append(b)
    if not keep:
        keep = [[0, 0, w, h]]
    out = []
    for b in keep:
        out.extend(split_by_rules(img_gray, b, 2))
    return out


def split_by_rules(gray, box, depth):
    """Panels that share a drawn border (a thin straight line right across the box, no white
    gutter) are cut apart at that line."""
    import numpy as np
    x0, y0, x1, y1 = box
    sub = gray[y0:y1, x0:x1]
    hh, ww = sub.shape
    if depth == 0 or hh < 80 or ww < 80:
        return [box]
    dark = sub < 110
    for axis in (1, 0):  # 1: vertical lines (cut columns), 0: horizontal lines
        frac = dark.mean(axis=0) if axis == 1 else dark.mean(axis=1)
        n = len(frac)
        full = frac > 0.93
        i = int(0.1 * n)
        while i < int(0.9 * n):
            if full[i]:
                j = i
                while j < n and full[j]:
                    j += 1
                # a ruled line is thin and has lighter picture on both sides
                if j - i <= 9 and frac[max(0, i - 6):i].mean() < 0.75 and frac[j:j + 6].mean() < 0.75:
                    c = (i + j) // 2
                    if axis == 1:
                        a, b = [x0, y0, x0 + c, y1], [x0 + c, y0, x1, y1]
                    else:
                        a, b = [x0, y0, x1, y0 + c], [x0, y0 + c, x1, y1]
                    return split_by_rules(gray, a, depth - 1) + split_by_rules(gray, b, depth - 1)
                i = j
            i += 1
    return [box]


def order_boxes(boxes, rtl=True, tol=0.0):
    """Reading order by cutting: rows top to bottom first, then columns (right to left for manga)."""
    idx = list(range(len(boxes)))

    def cut(ids, axis):
        # split ids into groups separated by a clear gap on this axis (allowing a small overlap)
        lo, hi = (1, 3) if axis == 'y' else (0, 2)
        ids = sorted(ids, key=lambda i: boxes[i][lo])
        groups, cur, end = [], [], None
        for i in ids:
            b = boxes[i]
            size = b[hi] - b[lo]
            if cur and b[lo] >= end - 0.15 * size:
                groups.append(cur); cur = []; end = None
            cur.append(i)
            end = b[hi] if end is None else max(end, b[hi])
        if cur:
            groups.append(cur)
        return groups

    def rec(ids):
        if len(ids) <= 1:
            return ids
        rows = cut(ids, 'y')
        if len(rows) > 1:
            return [j for r in rows for j in rec(r)]
        cols = cut(ids, 'x')
        if len(cols) > 1:
            if rtl:
                cols = cols[::-1]
            return [j for c in cols for j in rec(c)]
        # tangled: fall back to top-right first
        return sorted(ids, key=lambda i: (boxes[i][1], -boxes[i][2] if rtl else boxes[i][0]))

    return [boxes[i] for i in rec(idx)]


def assign_lines(panels, regions, rtl=True):
    """Each line goes to the panel holding its centre (else the nearest); inside a panel, lines
    are read from the top corner where reading starts (top right for manga)."""
    out = [[] for _ in panels]
    for r in regions:
        x0, y0, x1, y1 = r['box']
        cx, cy = (x0 + x1) / 2, (y0 + y1) / 2
        best, bd = 0, 1e18
        for i, p in enumerate(panels):
            dx = max(p[0] - cx, 0, cx - p[2]); dy = max(p[1] - cy, 0, cy - p[3])
            d = dx * dx + dy * dy
            if d < bd:
                best, bd = i, d
        out[best].append(r)
    for i, p in enumerate(panels):
        pw, ph = max(1, p[2] - p[0]), max(1, p[3] - p[1])
        def key(r):
            x0, y0, x1, y1 = r['box']
            fx = ((p[2] - (x0 + x1) / 2) if rtl else ((x0 + x1) / 2 - p[0])) / pw
            fy = ((y0 + y1) / 2 - p[1]) / ph
            return fx + fy
        out[i].sort(key=key)
    return out


KIND = {'bubble': 'speech', 'caption': 'caption', 'sfx': 'sound', 'sign': 'sign', 'text': 'speech'}


class Describer:
    """A small picture-describing model on the CPU (SmolVLM-500M-Instruct, Apache-2.0)."""
    def __init__(self, model_dir, threads=2, tiles=False):
        import torch
        from transformers import AutoProcessor, AutoModelForImageTextToText
        torch.set_num_threads(threads)
        self.torch = torch
        # tiles=False: the model sees each panel once at 512 px (fast); True: also in up to 16 close-up tiles (slow)
        self.proc = AutoProcessor.from_pretrained(model_dir, do_image_splitting=tiles)
        self.model = AutoModelForImageTextToText.from_pretrained(model_dir, torch_dtype=torch.float32).eval()

    def describe(self, pil, max_new_tokens=48):
        msgs = [{"role": "user", "content": [{"type": "image"}, {"type": "text", "text":
                 "This is one panel of a black and white comic. In one short sentence, say what the drawing shows: who is there and what they are doing. Do not read out any text."}]}]
        prompt = self.proc.apply_chat_template(msgs, add_generation_prompt=True)
        inputs = self.proc(text=prompt, images=[pil], return_tensors="pt")
        with self.torch.no_grad():
            ids = self.model.generate(**inputs, max_new_tokens=max_new_tokens, do_sample=False)
        text = self.proc.batch_decode(ids[:, inputs['input_ids'].shape[1]:], skip_special_tokens=True)[0].strip()
        return text.split('\n')[0].strip()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('work', help="inkreel-translate --work folder (pages/NNNN.json)")
    ap.add_argument('images', help="folder with the page pictures named as in the page files")
    ap.add_argument('--out', required=True)
    ap.add_argument('--pages', default='', help="page indexes, e.g. 2,3,5")
    ap.add_argument('--ltr', action='store_true', help="western reading direction")
    ap.add_argument('--describe', default='', help="folder of the describing model; empty = no descriptions")
    ap.add_argument('--threads', type=int, default=2)
    ap.add_argument('--tiles', action='store_true', help="describe from close-up tiles too (much slower)")
    ap.add_argument('--text', default='en', help="which field of a region to speak")
    ap.add_argument('--overlay', default='', help="folder for pictures with the panel order drawn on")
    a = ap.parse_args()
    import cv2
    from PIL import Image
    want = {int(x) for x in a.pages.split(',') if x.strip()}
    desc = Describer(a.describe, a.threads, a.tiles) if a.describe else None
    pages, timing = {}, {}
    for f in sorted(Path(a.work, 'pages').glob('*.json')):
        pj = json.loads(f.read_text())
        if want and pj['index'] not in want:
            continue
        t0 = time.time()
        path = str(Path(a.images, pj['name']))
        gray = cv2.imread(path, cv2.IMREAD_GRAYSCALE)
        panels = order_boxes(find_panels(gray), rtl=not a.ltr)
        regions = [r for r in pj.get('regions', []) if (r.get(a.text) or '').strip() not in ('', '=')]
        per = assign_lines(panels, regions, rtl=not a.ltr)
        t1 = time.time()
        out = []
        pil = Image.open(path).convert('RGB') if desc else None
        for p, lines in zip(panels, per):
            d = desc.describe(pil.crop(tuple(p))) if desc else ''
            out.append({'box': p, 'description': d,
                        'lines': [{'id': r.get('id'), 'speaker': None, 'kind': KIND.get(r.get('kind'), 'speech'),
                                   'text': ' '.join(r[a.text].split()), 'box': r['box']} for r in lines]})
        pages[str(pj['index'])] = {'size': pj.get('size'), 'panels': out}
        timing[str(pj['index'])] = {'panels_s': round(t1 - t0, 2), 'describe_s': round(time.time() - t1, 2)}
        print(pj['index'], len(panels), 'panels', timing[str(pj['index'])], file=sys.stderr, flush=True)
        if a.overlay:
            os.makedirs(a.overlay, exist_ok=True)
            img = cv2.imread(path)
            for i, pn in enumerate(out):
                x0, y0, x1, y1 = pn['box']
                cv2.rectangle(img, (x0, y0), (x1, y1), (31, 22, 196), 6)
                cv2.putText(img, str(i + 1), (x0 + 12, y0 + 70), cv2.FONT_HERSHEY_SIMPLEX, 2.4, (31, 22, 196), 7)
                for k, l in enumerate(pn['lines']):
                    bx = l['box']
                    cv2.putText(img, f"{i + 1}.{k + 1}", (bx[0], bx[1] - 6), cv2.FONT_HERSHEY_SIMPLEX, 1.0, (200, 90, 0), 3)
            cv2.imwrite(str(Path(a.overlay, f"{pj['index']:04d}.jpg")), cv2.resize(img, None, fx=0.5, fy=0.5), [cv2.IMWRITE_JPEG_QUALITY, 70])
    Path(a.out).parent.mkdir(parents=True, exist_ok=True)
    Path(a.out).write_text(json.dumps({'format': 'inkreel-narration', 'version': 1, 'language': a.text,
                                       'made_by': 'inkreel-narrate (local)', 'timing': timing, 'pages': pages}, ensure_ascii=False, indent=1))


if __name__ == '__main__':
    main()
