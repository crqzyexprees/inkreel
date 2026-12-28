# chrF (sacrebleu default chrF2, lowercased, corpus level) of each system against the official English; prints a side-by-side sheet for judging.
import json,glob,sys,sacrebleu
rows=[json.loads(l) for l in open('data/heldout.jsonl')]
ref=[r['official'].lower() for r in rows]; cl=[r['claude'].lower() for r in rows]
c=lambda h,r: round(sacrebleu.corpus_chrf(h,[r]).score,1)
print('lines',len(rows)); print('claude(job1) vs official',c(cl,ref))
S={}
for f in sorted(glob.glob('data/out_*.json')):
    d=json.load(open(f)); h=[x['hyp'].lower() for x in d['lines']]; S[d['tag']]=d
    print(d['tag'],'chrF vs official',c(h,ref),'| vs claude',c(h,cl),'| wall s/line',round(d['s_per_line'],2),'cpu s/line',round(d.get('cpu_s_per_line',0),2),'threads',d.get('threads'),'rss MB',round(d['peak_rss_mb']))
if len(sys.argv)>1:
    for i,r in enumerate(rows):
        print(f"\n[{i}] p{r['page']}.{r['id']} {r['ja']}\n   OFF {r['official']}\n   CLA {r['claude']}")
        for t in sys.argv[1:]: print(f"   {t[:6]:6} {S[t]['lines'][i]['hyp']}")
