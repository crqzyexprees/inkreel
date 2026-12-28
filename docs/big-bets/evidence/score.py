# Compare a narration with the hand key (heldout/ceiling/narration.json, made by Claude looking
# at each page BEFORE seeing the helper's output). Sounds are left out of the order score.
import json,sys,itertools
J='/tmp/claude-0/s/544548556366/scratchpad/big-bets/jobs/06'
key=json.load(open(J+'/heldout/ceiling/narration.json'))['pages']; out=json.load(open(sys.argv[1]))['pages']
tot=dict(pages=0,exact=0,pairs=0,pairs_ok=0,adj=0,adj_ok=0,lines=0,found=0,spk=0,spk_named=0,spk_ok=0,kp=0,op=0,panel_same=0,samepanel=0,samepanel_ok=0)
for p in sorted(key,key=int):
    k=[(l['id'],l['speaker'],l['kind'],i) for i,pn in enumerate(key[p]['panels']) for l in pn['lines']]
    o=[(l['id'],l.get('speaker'),i) for i,pn in enumerate(out[p]['panels']) for l in pn['lines']]
    kseq=[x[0] for x in k if x[2]!='sound']; oseq=[x[0] for x in o if x[0] in kseq]
    pos={i:n for n,i in enumerate(oseq)}
    tot['pages']+=1; tot['lines']+=len(kseq); tot['found']+=len(oseq)
    ex = oseq==kseq; tot['exact']+=ex
    for a,b in itertools.combinations(kseq,2):
        if a in pos and b in pos: tot['pairs']+=1; tot['pairs_ok']+=pos[a]<pos[b]
    for a,b in zip(kseq,kseq[1:]):
        tot['adj']+=1; tot['adj_ok']+= (a in pos and b in pos and pos[b]==pos[a]+1)
    ospk={x[0]:x[1] for x in o}; kpan={x[0]:x[3] for x in k}; opan={x[0]:x[2] for x in o}
    for i,s,kind,_ in k:
        if kind=='sound' or s is None: continue
        tot['spk']+=1; tot['spk_named']+= bool(ospk.get(i)); tot['spk_ok']+= ospk.get(i)==s
    # do two lines that share a panel in the key share one in the output, and the reverse?
    for a,b in itertools.combinations([x[0] for x in k],2):
        if a in opan and b in opan:
            tot['samepanel']+=1; tot['samepanel_ok']+= (kpan[a]==kpan[b])==(opan[a]==opan[b])
    kp,op=len(key[p]['panels']),len(out[p]['panels']); tot['kp']+=kp; tot['op']+=op; tot['panel_same']+= kp==op
    print(f"page {p}: key order {kseq} | got {oseq} | {'same' if ex else 'DIFFERENT'} | panels key {kp} got {op}")
print(json.dumps(tot))
t=tot
print(f"pages with every line in the right order: {t['exact']}/{t['pages']}; line pairs in the right order: {t['pairs_ok']}/{t['pairs']}; next-line right: {t['adj_ok']}/{t['adj']}; "
      f"speaker named {t['spk_named']}/{t['spk']}, right {t['spk_ok']}/{t['spk']}; panel count right on {t['panel_same']}/{t['pages']} pages ({t['op']} found vs {t['kp']} in key); line pairs grouped into panels as in key {t['samepanel_ok']}/{t['samepanel']}")
