# usage: eval_ctx.py <tag> <mode: names|doc> [gguf]   -> data/out_<tag>.json, saved every 10 lines, resumes.
# inst = names + previous lines inside the instruction. names = line alone, with the names pre-pass and tidy post-pass. doc = same + previous 3 lines translated together.
import json,sys,time,resource,os
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__))); import catlib
tag,mode=sys.argv[1:3]; gguf=sys.argv[3] if len(sys.argv)>3 else None
mem=json.load(open(os.path.join(catlib.ROOT,'data/series_memory.json')))
rows=[json.loads(l) for l in open('data/heldout.jsonl')]; only=os.environ.get('ONLY'); 
if only: rows=[rows[int(i)] for i in only.split(',')]
f=f'data/out_{tag}.json'; d=json.load(open(f)) if os.path.exists(f) and not only else dict(tag=tag,lines=[],wall=0)
c=catlib.Cat(gguf,threads=int(os.environ.get('NT','1')))
for r in rows[len(d['lines']):]:
    t=time.time()
    if mode=='inst':   # round 1's unfinished form: names list and previous lines written into the instruction, Japanese untouched
        nm=", ".join(f"{j}={e}" for j,e in mem['names'].items())
        pr="Translate the following Japanese text into English.\nThis is one line of manga dialogue. Names: "+nm+(("\nPrevious lines:\n"+"\n".join(r['prev'])+"\n\nLine to translate:\n") if r['prev'] else "\n\n")+r['ja']
        h,how=c.raw('',prompt=pr).split('\n')[0].strip(),'inst'
    elif mode=='doc': h,how=catlib.doc(c,r['ja'],r['prev'],mem['names'],mem['titles'],mem['terms'])
    else: h,how=catlib.post(c.raw(catlib.pre(r['ja'],mem['names'],mem['titles'],mem['terms'])).split('\n')[0],mem['names'],mem['titles']),'line'
    d['wall']+=time.time()-t; d['lines'].append(dict(page=r['page'],id=r['id'],ja=r['ja'],hyp=h,how=how))
    if only: print(r['ja'],'=>',h,f'[{how}]',flush=True)
    if len(d['lines'])%10==0 or len(d['lines'])==len(rows):
        ru=resource.getrusage(resource.RUSAGE_SELF); d.update(threads=1,s_per_line=d['wall']/len(d['lines']),cpu_s_per_line=(ru.ru_utime+ru.ru_stime)/len(d['lines']),peak_rss_mb=ru.ru_maxrss/1024)
        if not only: json.dump(d,open(f,'w'),ensure_ascii=False,indent=1)
        print(tag,len(d['lines']),round(d['wall']),flush=True)
