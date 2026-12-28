# data/train.jsonl = every Black Jack pair (x3, with previous lines and the names list) + N Tatoeba pairs (no context).
# usage: build_train.py [N_tatoeba=30000] ; reads data/pairs_bj_*.jsonl (never volume 2 pages 11-42) and data/pairs_tatoeba.jsonl
import json,glob,random,sys
N=int(sys.argv[1]) if len(sys.argv)>1 else 30000; random.seed(0)
NAMES="斉藤=Saito, 宮村=Miyamura, 赤城=Akagi, 永禄大学=Eiroku University, 永大=Eidai, 北三郎=Kita Saburo, 研修医=intern"
bj=[json.loads(l) for f in sorted(glob.glob('data/pairs_bj_*.jsonl')) if 'test' not in f for l in open(f)]
seen=set(); bj=[r for r in bj if (r['src'],r['ja']) not in seen and not seen.add((r['src'],r['ja']))]   # two builders may have covered the same page
for r in bj: r['names']=NAMES
tat=[json.loads(l) for l in open('data/pairs_tatoeba.jsonl')][:N]
out=bj*3+tat; random.shuffle(out)
open('data/train.jsonl','w').write('\n'.join(json.dumps(dict(ja=r['ja'],en=r['en'],prev=r.get('prev',[]),**({'names':r['names']} if 'names' in r else {})),ensure_ascii=False) for r in out)+'\n')
print('black jack pairs',len(bj),'tatoeba',len(tat),'records',len(out))
