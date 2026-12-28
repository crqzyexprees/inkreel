import json
J='/tmp/claude-0/s/544548556366/scratchpad/big-bets/jobs/06'
key=json.load(open(J+'/heldout/ceiling/narration.json'))['pages']; out=json.load(open(J+'/dev/r2s/narration.json'))['pages']
n=named=ok=0
for p in ['14','17','19']:
    k={l['id']:l['speaker'] for pn in key[p]['panels'] for l in pn['lines'] if l['kind']!='sound' and l['speaker']}
    o={l['id']:l['speaker'] for pn in out[p]['panels'] for l in pn['lines']}
    for i,s in k.items():
        n+=1; named+=bool(o.get(i)); ok+=o.get(i)==s
        print(p,i,s,'->',o.get(i))
    for pn in out[p]['panels']:
        for f in pn['faces']: print('   face',p,f['box'],f.get('name'),f.get('match'))
print('lines',n,'named',named,'right',ok)
