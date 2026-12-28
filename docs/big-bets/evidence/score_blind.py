# Score the local narration against an independent marker's key (blind/key.json).
import json,sys,itertools
key=json.load(open(sys.argv[1]))['pages']; out=json.load(open(sys.argv[2]))['pages']
t=dict(pages=0,exact=0,pairs=0,pairs_ok=0,spk=0,named=0,ok=0,kp=0,op=0,same=0)
for p in key:
    k=[(l['id'],l.get('speaker'),l.get('kind','speech')) for pn in key[p]['panels'] for l in pn['lines']]
    o=[(l['id'],l.get('speaker')) for pn in out[p]['panels'] for l in pn['lines']]
    kseq=[x[0] for x in k if x[2]!='sound']; oseq=[x[0] for x in o if x[0] in kseq]; pos={i:n for n,i in enumerate(oseq)}
    t['pages']+=1; t['exact']+= oseq==kseq
    for a,b in itertools.combinations(kseq,2):
        if a in pos and b in pos: t['pairs']+=1; t['pairs_ok']+=pos[a]<pos[b]
    os_=dict(o)
    for i,s,kind in k:
        if kind in('sound','caption') or not s: continue
        t['spk']+=1; t['named']+=bool(os_.get(i)); t['ok']+= (os_.get(i) or '').lower()==s.lower()
    t['kp']+=len(key[p]['panels']); t['op']+=len(out[p]['panels']); t['same']+=len(key[p]['panels'])==len(out[p]['panels'])
    print(p,'key',kseq,'got',oseq)
print(f"pages all in order {t['exact']}/{t['pages']}; line pairs {t['pairs_ok']}/{t['pairs']}; speaker named {t['named']}/{t['spk']}, right {t['ok']}/{t['spk']}; panels {t['op']} vs key {t['kp']}, count right on {t['same']}/{t['pages']} pages")
