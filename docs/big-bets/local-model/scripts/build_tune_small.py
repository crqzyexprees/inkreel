# data/tune_small.jsonl for the CPU-sized run: every Black Jack pair so far (never vol. 2 pp. 11-42), line only (no previous lines),
# Japanese up to 45 characters, English up to 20 words, de-duplicated. usage: build_tune_small.py
import json,glob,random
random.seed(0); seen=set(); out=[]
for f in sorted(glob.glob('data/pairs_bj_v*.jsonl')):
    if 'test' in f: continue
    for l in open(f):
        try: r=json.loads(l)
        except ValueError: continue
        k=(r['ja'],r['en'])
        if k in seen or len(r['ja'])>45 or len(r['en'].split())>20: continue
        seen.add(k); out.append(dict(ja=r['ja'],en=r['en'],prev=[],src=r['src']))
random.shuffle(out); open('data/tune_small.jsonl','w').write('\n'.join(json.dumps(x,ensure_ascii=False) for x in out)+'\n'); print(len(out))
