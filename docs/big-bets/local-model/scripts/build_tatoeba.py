# Tatoeba JA-EN pairs. Licence: CC BY 2.0 FR (some sentences CC0) -> commercial use allowed with attribution "tatoeba.org".
# Source: https://downloads.tatoeba.org/exports/per_language/{jpn,eng}/..., jpn/jpn-eng_links.tsv.bz2
import bz2,json,re,random
T='data/tatoeba/'
ja={};en={}
for l in bz2.open(T+'jpn.tsv.bz2','rt',encoding='utf8'):
    p=l.rstrip('\n').split('\t'); ja[p[0]]=p[2]
links=[l.split() for l in bz2.open(T+'jpn-eng_links.tsv.bz2','rt')]
need={b for a,b in links}
for l in bz2.open(T+'eng.tsv.bz2','rt',encoding='utf8'):
    p=l.rstrip('\n').split('\t')
    if p[0] in need: en[p[0]]=p[2]
seen=set(); out=[]
for a,b in links:
    if a in ja and b in en and a not in seen:   # one English per Japanese sentence
        j,e=ja[a],en[b]
        if 2<=len(j)<=60 and 1<=len(e.split())<=25 and not re.search(r'[ぁ-んァ-ン一-龥]',e):
            seen.add(a); out.append(dict(ja=j,en=e,src='tatoeba',licence='CC BY 2.0 FR',prev=[]))
random.seed(0); random.shuffle(out)
open('data/pairs_tatoeba.jsonl','w').write('\n'.join(json.dumps(x,ensure_ascii=False) for x in out)+'\n'); print(len(out)); print(out[:5])
