import json,sys
def panel(i,total,p):
    out=f"Panel {i+1} of {total}."
    if p.get('description','').strip(): out+=' '+p['description'].strip()
    for l in p['lines']:
        t=l['text'].strip()
        if not t: continue
        w=(l.get('speaker') or '').strip(); k=l.get('kind','')
        lead={'caption':'Caption:','sound':'Sound:','sign':'Written:'}.get(k) or (f"{w} thinks:" if k=='thought' and w else "A thought:" if k=='thought' else f"{w} says:" if w else "Someone says:")
        out+=f" {lead} {t}"
        if t[-1] not in '.!?…': out+='.'
    return out
def page_text(d,p):
    ps=d['pages'][str(p)]['panels']
    return f"Page {p}.\n"+"\n".join(panel(i,len(ps),x) for i,x in enumerate(ps))
if __name__=='__main__':
    d=json.load(open(sys.argv[1]))
    print("\n\n".join(page_text(d,p) for p in sorted(map(int,d['pages']))))
