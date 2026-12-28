# usage: eval_gguf.py <gguf> <tag> <style: cat|qwen|catctx> [lora.gguf]
import json,sys,time,resource,os
NT=int(os.environ.get('NT','2'))
from llama_cpp import Llama
gguf,tag,style=sys.argv[1:4]; lora=sys.argv[4] if len(sys.argv)>4 else None
NAMES="斉藤=Saito, 宮村=Miyamura, 赤城=Akagi, 永禄大学=Eiroku University, 永大=Eidai, 北三郎=Kita Saburo, 研修医=intern"
def prompt(r):
    if style=='cat': return [{"role":"user","content":"Translate the following Japanese text into English.\n\n"+r['ja']}]
    if style=='catctx':
        ctx="\n".join(r['prev']) or "(none)"
        return [{"role":"user","content":f"Translate the following Japanese text into English.\nThis is one line of manga dialogue. Names: {NAMES}\nPrevious lines:\n{ctx}\n\nLine to translate:\n{r['ja']}"}]
    if style=='qwen':
        ctx="\n".join(r['prev']) or "(none)"
        return [{"role":"system","content":"You translate Japanese manga dialogue into natural English. Output only the English translation of the line, nothing else."},
                {"role":"user","content":f"Names: {NAMES}\nPrevious lines (context only):\n{ctx}\n\nTranslate this line:\n{r['ja']} /no_think"}]
t0=time.time(); m=Llama(gguf,n_ctx=1024,n_threads=NT,n_threads_batch=NT,verbose=False,lora_path=lora); load=time.time()-t0
rows=[json.loads(l) for l in open('data/heldout.jsonl')]; out=[]; tt=0
for r in rows:
    t=time.time()
    if style=='qwen':   # raw ChatML with an empty think block = Qwen3's documented non-thinking mode
        ms=prompt(r); raw=f"<|im_start|>system\n{ms[0]['content']}<|im_end|>\n<|im_start|>user\n{ms[1]['content'].replace(' /no_think','')}<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n"
        o=m.create_completion(raw,max_tokens=80,temperature=0.0,stop=['<|im_end|>'])['choices'][0]['text']
    else: o=m.create_chat_completion(prompt(r),max_tokens=80,temperature=0.0)['choices'][0]['message']['content']
    dt=time.time()-t; tt+=dt
    o=o.split('</think>')[-1].strip().split('\n')[0].strip()
    out.append(dict(page=r['page'],id=r['id'],ja=r['ja'],hyp=o,s=round(dt,2)))
    if len(out)%10==0: print(tag,len(out),round(tt),repr(o),flush=True)
ru=resource.getrusage(resource.RUSAGE_SELF)
json.dump(dict(tag=tag,threads=NT,cpu_s_per_line=(ru.ru_utime+ru.ru_stime)/len(rows),load_s=load,s_per_line=tt/len(rows),peak_rss_mb=resource.getrusage(resource.RUSAGE_SELF).ru_maxrss/1024,lines=out),open(f'data/out_{tag}.json','w'),ensure_ascii=False,indent=1)
print(tag,'s/line',tt/len(rows),'rss',resource.getrusage(resource.RUSAGE_SELF).ru_maxrss/1024)
