"""Round 2: add the faint places (sound effects, tiny balloons) to pages already read in round 1.
Same result as a fresh `read` (the sure places are computed the same way), without re-reading them."""
import sys, json, glob, time, os
sys.path.insert(0, '/home/user/repo/.claude/worktrees/agent-a54799707405d03f4/tools/inkreel-translate')
import inkreel_translate as T
import numpy as np
vol, work = sys.argv[1:3]; M = T.Models(2); v = T.Volume(vol)
for f in sorted(glob.glob(work + '/pages/*.json')):
    p = json.load(open(f)); im = v.image(p['name']); t = time.time(); W, H = im.size
    if any('faint' in r for r in p['regions']) or p.get('faint_s'): continue
    D = M.detect(im, th=.08); bubbles = [b for l, c, b in D if l == 0 and c > .4]; weak = [b for l, c, b in D if l == 0 and c <= .4]
    strong = [b for l, c, b in D if l != 0 and c > .4]; nid = max([r['id'] for r in p['regions']], default=0); add = []
    for l, c, b in T.faint_candidates(im, D, strong):
        ja, pr = M.ocr(im.crop((max(0, b[0] - 4), max(0, b[1] - 4), b[2] + 4, b[3] + 4)), conf=True)
        if pr < .6 or not T.SFX_OK.match(ja) or not 1 < len(ja) <= 7 or not T.JA.search(ja): continue
        bub = max(bubbles + weak, key=lambda q: T.inter(b, q), default=None)
        if bub is not None and (T.inter(b, bub) < .6 * T.area(b) or T.area(bub) > 6 * T.area(b)): bub = None
        g = np.asarray(im.convert('L'))[b[1]:b[3], b[0]:b[2]]; inb = bub is not None and (g > 200).mean() > .6
        nid += 1; add.append(dict(kind='bubble' if inb else 'sfx', box=b, bubble=bub if inb else None, score=round(c, 2), ja=ja, en='', faint=round(pr, 2), id=nid))
    p['regions'] += add; p['faint_s'] = round(time.time() - t, 1); json.dump(p, open(f, 'w'), ensure_ascii=False, indent=1)
    print(p['index'], 'added', [(r['id'], r['kind'], r['ja'], r['faint']) for r in add], p['faint_s'], 's', flush=True)
