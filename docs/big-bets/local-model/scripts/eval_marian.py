import json,sys,time,resource,torch
torch.set_num_threads(1)
from transformers import MarianMTModel, MarianTokenizer
n='Helsinki-NLP/opus-mt-ja-en'; tok=MarianTokenizer.from_pretrained(n); m=MarianMTModel.from_pretrained(n).eval()
rows=[json.loads(l) for l in open('data/heldout.jsonl')]; out=[]; tt=0
for r in rows:
    t=time.time()
    with torch.no_grad(): o=tok.decode(m.generate(**tok([r['ja']],return_tensors='pt'),num_beams=4,max_new_tokens=80)[0],skip_special_tokens=True)
    dt=time.time()-t; tt+=dt; out.append(dict(page=r['page'],id=r['id'],ja=r['ja'],hyp=o,s=round(dt,2)))
ru=resource.getrusage(resource.RUSAGE_SELF)
json.dump(dict(tag='opusmt',threads=1,cpu_s_per_line=(ru.ru_utime+ru.ru_stime)/len(rows),s_per_line=tt/len(rows),peak_rss_mb=ru.ru_maxrss/1024,lines=out),open('data/out_opusmt.json','w'),ensure_ascii=False,indent=1); print('opusmt done',tt/len(rows))
