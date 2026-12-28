# CAT-Translate through llama.cpp, but tokenised with the model's own SentencePiece (Unigram) file.
# Reason: the public GGUF marks the tokenizer as 'llama' (merge-by-score); llama.cpp then splits text differently from training
# ("following" -> ' f','o','ll','o','wing' instead of '▁follow','ing'). usage: eval_gguf_spm.py <gguf> <tag> <cat|catctx>
import json,sys,time,resource,os
import sentencepiece as spm
from llama_cpp import Llama
NT=int(os.environ.get('NT','2')); gguf,tag,style=sys.argv[1:4]
sp=spm.SentencePieceProcessor(model_file='models/cat08/tokenizer.model')   # 0.8b and 1.4b share the sarashina2.2 vocabulary (checked: same size)
USER,ASSIST,EOS=sp.piece_to_id('<|user|>'),sp.piece_to_id('<|assistant|>'),2
NAMES="斉藤=Saito, 宮村=Miyamura, 赤城=Akagi, 永禄大学=Eiroku University, 永大=Eidai, 北三郎=Kita Saburo, 研修医=intern"
def prompt(r):
    p="Translate the following Japanese text into English."
    if style=='catctx':
        p+="\nThis is one line of manga dialogue. Names: "+NAMES
        if r['prev']: return p+"\nPrevious lines:\n"+"\n".join(r['prev'])+"\n\nLine to translate:\n"+r['ja']
        return p+"\n\n"+r['ja']
    return p+"\n\n"+r['ja']
m=Llama(gguf,n_ctx=1024,n_threads=NT,n_threads_batch=NT,verbose=False)
rows=[json.loads(l) for l in open('data/heldout.jsonl')]; out=[]; tt=0
for r in rows:
    t=time.time(); ids=[USER]+sp.encode(prompt(r))+[EOS,ASSIST]; o=[]; m.reset()
    for tk in m.generate(ids,temp=0.0,repeat_penalty=1.0):
        if tk==EOS or len(o)>=80: break
        o.append(tk)
    dt=time.time()-t; tt+=dt; h=sp.decode(o).strip().split('\n')[0].strip()
    out.append(dict(page=r['page'],id=r['id'],ja=r['ja'],hyp=h,s=round(dt,2)))
    if len(out)%10==0: print(tag,len(out),round(tt),flush=True)
ru=resource.getrusage(resource.RUSAGE_SELF)
json.dump(dict(tag=tag,threads=NT,cpu_s_per_line=(ru.ru_utime+ru.ru_stime)/len(rows),s_per_line=tt/len(rows),peak_rss_mb=ru.ru_maxrss/1024,lines=out),open(f'data/out_{tag}.json','w'),ensure_ascii=False,indent=1)
print(tag,'done',tt/len(rows))
