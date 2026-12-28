"""Answer key for 'text outside the sure bubbles/captions': places where the official English edition
changed the page. usage: key_sfx.py <ja dir> <en dir> <work dir with pages/NNNN.json> [--draw dir]
A key place = a changed blob (official differs from Japanese) not inside one of OUR sure text places
(score > .4, i.e. bubbles/captions that were lettered in round 1). Found = one of our faint/sfx places touches it."""
import sys, json, glob, os, numpy as np, cv2
ja_dir, en_dir, work = sys.argv[1:4]; draw = sys.argv[5] if len(sys.argv) > 5 else None
def inter(a, b): return max(0, min(a[2], b[2]) - max(a[0], b[0])) * max(0, min(a[3], b[3]) - max(a[1], b[1]))
tot = found = extra = ours_n = 0; rows = []
for f in sorted(glob.glob(work + '/pages/*.json')):
    p = json.load(open(f)); i = p['index']
    a = cv2.imread(f'{ja_dir}/p-{i:03d}.jpg', 0); b = cv2.imread(f'{en_dir}/p-{i:03d}.jpg', 0)
    if a is None or b is None or a.shape != b.shape: continue
    # the two editions are separate scans: lines sit a few pixels apart, so ink only counts as changed
    # when the other edition has no ink within 6 px of it
    ja, en = (a < 120).astype(np.uint8), (b < 120).astype(np.uint8); k = np.ones((13, 13), np.uint8)
    d = (en & (1 - cv2.dilate(ja, k))) | (ja & (1 - cv2.dilate(en, k)))
    d = cv2.morphologyEx(d, cv2.MORPH_OPEN, np.ones((3, 3), np.uint8)); raw = d.copy(); d = cv2.dilate(d, np.ones((41, 41), np.uint8))
    sure = [r for r in p['regions'] if 'faint' not in r and r['kind'] != 'sfx']
    for r in sure:
        q = r['bubble'] or r['box']; d[max(0, q[1] - 12):q[3] + 12, max(0, q[0] - 12):q[2] + 12] = 0
    n, lab, st, _ = cv2.connectedComponentsWithStats(d)
    keys = [[x + 20, y + 20, x + w - 20, y + h - 20] for j, (x, y, w, h, ar) in enumerate(st[1:], 1) if raw[lab == j].sum() > 120]
    ours = [r for r in p['regions'] if 'faint' in r or r['kind'] == 'sfx']
    pad = lambda q, m=25: [q[0] - m, q[1] - m, q[2] + m, q[3] + m]
    hit = [k for k in keys if any(inter(k, pad(r['box'])) > 0 for r in ours)]
    ex = [r for r in ours if not any(inter(k, pad(r['box'])) > 0 for k in keys)]
    tot += len(keys); found += len(hit); extra += len(ex); ours_n += len(ours); rows.append((i, len(keys), len(hit), len(ours), len(ex)))
    if draw:
        os.makedirs(draw, exist_ok=True); o = cv2.cvtColor(b, cv2.COLOR_GRAY2BGR)
        for k in keys: cv2.rectangle(o, (k[0], k[1]), (k[2], k[3]), (0, 160, 0) if k in hit else (0, 0, 255), 4)
        for r in ours: q = r['box']; cv2.rectangle(o, (q[0], q[1]), (q[2], q[3]), (255, 0, 0), 2)
        cv2.imwrite(f'{draw}/{i:03d}.jpg', cv2.resize(o, None, fx=.6, fy=.6), [cv2.IMWRITE_JPEG_QUALITY, 55])
for r in rows: print('page %2d  key %2d  found %2d  ours %2d  ours-not-in-key %2d' % r)
print(f'TOTAL key places {tot}, found {found} ({100 * found / max(1, tot):.0f}%); our places {ours_n}, not in key {extra}')
