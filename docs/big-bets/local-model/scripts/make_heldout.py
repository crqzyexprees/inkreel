# Builds data/heldout.jsonl: one record per held-out line (ja as OCR'd by job 1, job 1's English, official English, 3 previous ja lines).
import json,glob,sys
sys.path.insert(0,'data'); from official_ref import REF
J='../01/heldout_run/w/pages/*.json'; out=[]
for f in sorted(glob.glob(J)):
    d=json.load(open(f)); prev=[]
    for r in d['regions']:
        ref=REF.get(d['index'],{}).get(r.get('id'))
        if ref and r.get('ja') and r.get('en') not in (None,'','='):
            out.append(dict(page=d['index'],id=r['id'],ja=r['ja'],claude=r['en'],official=ref,prev=prev[-3:]))
        if r.get('ja') and r['kind']!='sfx': prev=prev+[r['ja']]
open('data/heldout.jsonl','w').write('\n'.join(json.dumps(x,ensure_ascii=False) for x in out)+'\n'); print(len(out))
