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
        out.extend(split_by_rules(img_gray, b, 3))
    # slivers left by a cut are not panels
    big = [b for b in out if (b[2] - b[0]) * (b[3] - b[1]) >= 0.012 * w * h and b[2] - b[0] >= 0.05 * w]
    return big or out


def split_by_rules(gray, box, depth):
    """Panels that share a drawn border (a thin straight line across the box, no white gutter)
    are cut apart at that line. The line may be crossed by a balloon (so it need not be dark all
    the way) and may lean a little (the box is tried sheared by up to about 4 degrees)."""
    import numpy as np, cv2
    x0, y0, x1, y1 = box
    sub = gray[y0:y1, x0:x1]
    hh, ww = sub.shape
    if depth == 0 or hh < 80 or ww < 80:
        return [box]
    dark0 = (sub < 110).astype(np.uint8)
    best = None  # (score, axis, position)
    for axis in (1, 0):  # 1: lines running down (cut columns), 0: lines running across
        length = hh if axis == 1 else ww
        for lean in (0, -0.035, 0.035, -0.07, 0.07):
            if lean == 0:
                dark = dark0
            else:
                m = np.float32([[1, lean, -lean * hh / 2], [0, 1, 0]]) if axis == 1 else np.float32([[1, 0, 0], [lean, 1, -lean * ww / 2]])
                dark = cv2.warpAffine(dark0, m, (ww, hh), flags=cv2.INTER_NEAREST)
            frac = dark.mean(axis=0) if axis == 1 else dark.mean(axis=1)
            n = len(frac)
            full = frac > 0.78
            i = int(0.12 * n)
            while i < int(0.88 * n):
                if full[i]:
                    j = i
                    while j < n and full[j]:
                        j += 1
                    peak = frac[i:j].max()
                    around = max(frac[max(0, i - 8):max(1, i - 1)].mean(), frac[j + 1:j + 8].mean() if j + 1 < n else 0)
                    # a ruled line is thin and stands out from the picture on both sides
                    if j - i <= 9 and around < 0.62 and peak - around > 0.3 and length > 120:
                        score = peak - around
                        if best is None or score > best[0]:
                            best = (score, axis, (i + j) // 2)
                    i = j
                i += 1
    if best is None:
        return [box]
    _, axis, c = best
    if axis == 1:
        a, b = [x0, y0, x0 + c, y1], [x0 + c, y0, x1, y1]
    else:
        a, b = [x0, y0, x1, y0 + c], [x0, y0 + c, x1, y1]
    return split_by_rules(gray, a, depth - 1) + split_by_rules(gray, b, depth - 1)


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


class Faces:
    """Faces on a page (YuNet, MIT, a detector made for photographs: it finds most faces drawn
    front-on and misses profiles and extreme close-ups) and who they are (nearest face on the
    series' cast sheet, compared with the describing model's picture encoder)."""
    def __init__(self, detector, model_dir=None, cast=None, threads=2, shared=None):
        import cv2
        self.cv2 = cv2
        self.det = cv2.FaceDetectorYN.create(detector, '', (320, 320), 0.4, 0.3, 5000)
        self.cast = json.loads(Path(cast).read_text()) if cast else None
        self.enc = None
        if shared is not None and self.cast:
            import torch
            self.torch = torch
            self.enc = shared.model.model.vision_model   # one copy of the model for both jobs
        elif model_dir and self.cast:
            import torch
            from transformers import AutoModelForImageTextToText
            torch.set_num_threads(threads)
            self.torch = torch
            self.enc = AutoModelForImageTextToText.from_pretrained(model_dir, dtype=torch.float32).eval().model.vision_model

    def detect(self, bgr, regions):
        h, w = bgr.shape[:2]
        s = 1000.0 / h
        small = self.cv2.resize(bgr, (int(w * s), 1000))
        self.det.setInputSize((small.shape[1], small.shape[0]))
        _, found = self.det.detect(small)
        out = []
        for r in ([] if found is None else found):
            x, y, fw, fh = [float(v) / s for v in r[:4]]
            box = [int(x), int(y), int(x + fw), int(y + fh)]
            # lettering is often taken for a face: drop boxes that sit on text
            on_text = False
            for t in regions:
                tb = t.get('bubble') or t['box']
                ix = max(0, min(box[2], tb[2]) - max(box[0], tb[0])); iy = max(0, min(box[3], tb[3]) - max(box[1], tb[1]))
                if ix * iy > 0.3 * fw * fh:
                    on_text = True
            if not on_text and fw > 0.03 * w:
                out.append({'box': box, 'score': round(float(r[14]), 2)})
        return out

    def embed(self, bgr, box):
        import numpy as np
        x0, y0, x1, y1 = box
        mx, my = int(0.25 * (x1 - x0)), int(0.3 * (y1 - y0))   # take the hair in too
        crop = bgr[max(0, y0 - my):y1 + my // 2, max(0, x0 - mx):x1 + mx]
        crop = self.cv2.cvtColor(self.cv2.resize(crop, (256, 256)), self.cv2.COLOR_BGR2RGB).astype('float32') / 127.5 - 1.0
        with self.torch.no_grad():
            hs = self.enc(pixel_values=self.torch.from_numpy(crop.transpose(2, 0, 1))[None]).last_hidden_state[0]
        v = hs.mean(0).numpy()
        return (v / (np.linalg.norm(v) + 1e-9)).tolist()

    def name(self, emb):
        import numpy as np
        # faces all look alike to a general picture encoder: compare what differs from the cast's average
        if not hasattr(self, 'mean'):
            allr = np.array([r for refs in self.cast.values() for r in refs])
            self.mean = allr.mean(0)
            unit = lambda v: (v - self.mean) / (np.linalg.norm(v - self.mean) + 1e-9)
            self.refs = {who: [unit(np.array(r)) for r in refs] for who, refs in self.cast.items()}
        e = np.array(emb) - self.mean
        e = e / (np.linalg.norm(e) + 1e-9)
        best, bs = None, -2
        for who, refs in self.refs.items():
            sc = max(float(np.dot(e, r)) for r in refs)
            if sc > bs:
                best, bs = who, sc
        return best, round(bs, 3)


def nearest_face(line_box, faces):
    """The face nearest a balloon (edge to edge)."""
    best, bd = None, 1e18
    for f in faces:
        b = f['box']
        dx = max(b[0] - line_box[2], 0, line_box[0] - b[2]); dy = max(b[1] - line_box[3], 0, line_box[1] - b[3])
        d = dx * dx + dy * dy
        if d < bd:
            best, bd = f, d
    return best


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

    def describe(self, pil, max_new_tokens=28):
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
    ap.add_argument('--faces', default='', help="YuNet face detector (.onnx); with --cast and --describe/--encoder, names the speaker")
    ap.add_argument('--cast', default='', help="the series' cast sheet (make_cast.py)")
    ap.add_argument('--encoder', default='', help="model folder for comparing faces (default: the --describe one)")
    ap.add_argument('--overlay', default='', help="folder for pictures with the panel order drawn on")
    a = ap.parse_args()
    import cv2
    from PIL import Image
    want = {int(x) for x in a.pages.split(',') if x.strip()}
    desc = Describer(a.describe, a.threads, a.tiles) if a.describe else None
    share = desc if desc and (not a.encoder or a.encoder == a.describe) else None
    faces = Faces(a.faces, a.encoder or a.describe, a.cast, a.threads, share) if a.faces else None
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
        page_faces = []
        if faces:
            bgr = cv2.imread(path)
            page_faces = faces.detect(bgr, pj.get('regions', []))
            for f in page_faces:
                cx, cy = (f['box'][0] + f['box'][2]) / 2, (f['box'][1] + f['box'][3]) / 2
                f['panel'] = next((i for i, p in enumerate(panels) if p[0] <= cx <= p[2] and p[1] <= cy <= p[3]), None)
                if f['panel'] is not None:
                    p, fb = panels[f['panel']], f['box']
                    inside = max(0, min(fb[2], p[2]) - max(fb[0], p[0])) * max(0, min(fb[3], p[3]) - max(fb[1], p[1]))
                    if inside < 0.8 * (fb[2] - fb[0]) * (fb[3] - fb[1]):
                        f['panel'] = None      # a "face" lying across two panels is not one
            page_faces = [f for f in page_faces if f['panel'] is not None]
            for f in page_faces:
                if faces.enc is not None:
                    f['name'], f['match'] = faces.name(faces.embed(bgr, f['box']))
        t_faces = time.time() - t1
        t1 = time.time()
        out = []
        pil = Image.open(path).convert('RGB') if desc else None
        for p, lines in zip(panels, per):
            d = desc.describe(pil.crop(tuple(p))) if desc else ''
            here = [f for f in page_faces if f.get('panel') == len(out)]
            ls = []
            for r in lines:
                kind = KIND.get(r.get('kind'), 'speech')
                f = nearest_face(r.get('bubble') or r['box'], here) if kind == 'speech' else None
                ls.append({'id': r.get('id'), 'speaker': f.get('name') if f else None, 'kind': kind,
                           'text': ' '.join(r[a.text].split()), 'box': r['box']})
            out.append({'box': p, 'description': d, 'faces': here, 'lines': ls})
        pages[str(pj['index'])] = {'size': pj.get('size'), 'panels': out}
        timing[str(pj['index'])] = {'panels_s': round(t1 - t0 - t_faces, 2), 'faces_s': round(t_faces, 2), 'describe_s': round(time.time() - t1, 2)}
        print(pj['index'], len(panels), 'panels', timing[str(pj['index'])], file=sys.stderr, flush=True)
        if a.overlay:
            os.makedirs(a.overlay, exist_ok=True)
            img = cv2.imread(path)
            for i, pn in enumerate(out):
                x0, y0, x1, y1 = pn['box']
                cv2.rectangle(img, (x0, y0), (x1, y1), (31, 22, 196), 6)
                for f in pn.get('faces', []):
                    fb = f['box']
                    cv2.rectangle(img, (fb[0], fb[1]), (fb[2], fb[3]), (0, 150, 0), 5)
                    cv2.putText(img, str(f.get('name') or ''), (fb[0], fb[3] + 40), cv2.FONT_HERSHEY_SIMPLEX, 1.4, (0, 120, 0), 4)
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
