"""CAT-Translate through llama.cpp with the model's own SentencePiece tokenizer, plus the names pre-pass and tidy post-pass.
Used by eval_ctx.py and translator.py."""
import os,re
import sentencepiece as spm
HERE=os.path.dirname(os.path.abspath(__file__)); ROOT=os.path.dirname(HERE)
class Cat:
    def __init__(s,gguf=None,spfile=None,threads=2):
        from llama_cpp import Llama
        s.sp=spm.SentencePieceProcessor(model_file=spfile or os.path.join(ROOT,'models/cat08/tokenizer.model'))
        s.U,s.A,s.EOS=s.sp.piece_to_id('<|user|>'),s.sp.piece_to_id('<|assistant|>'),2
        s.m=Llama(gguf or os.path.join(ROOT,'models/cat08-q4.gguf'),n_ctx=1024,n_threads=threads,n_threads_batch=threads,verbose=False)
    def raw(s,text,max_new=120,prompt=None):
        ids=[s.U]+s.sp.encode(prompt or ("Translate the following Japanese text into English.\n\n"+text))+[s.EOS,s.A]; o=[]
        for tk in s.m.generate(ids,temp=0.0,repeat_penalty=1.0):   # no reset(): llama.cpp reuses the shared prompt prefix
            if tk==s.EOS or len(o)>=max_new: break
            o.append(tk)
        return s.sp.decode(o).strip()
# ---- names pre-pass: write the agreed English name into the Japanese before the model sees it
HON=[('先生','Dr. '),('さん','{t}'),('君',''),('くん',''),('ちゃん','')]
def pre(ja,names,titles=None,terms=None):
    """names: {ja: 'English|alt'}; titles: {English: 'Mr.'|'Ms.'|'Dr.'} (who is addressed how); terms: {ja: en}."""
    titles=titles or {}
    for j in sorted(names,key=len,reverse=True):
        e=names[j].split('|')[0]
        for h,t in HON:
            if j+h in ja:
                ti=t.format(t=(titles.get(e,'')+' ') if titles.get(e) else '')
                ja=ja.replace(j+h,(ti+e) if (ti or h!='さん') else e+'-san')
        ja=ja.replace(j,e)
    for j,e in (terms or {}).items(): ja=ja.replace(j,e.split('|')[0])
    return ja
def post(en,names,titles=None):
    en=en.strip().strip('"“”「」').strip(); titles=titles or {}
    for e in {v.split('|')[0] for v in names.values()}:
        t=titles.get(e)
        en=re.sub(rf'\b{re.escape(e)}[- ‑](san|sensei|kun)\b',(t+' '+e) if t else e,en)
        if t: en=re.sub(rf'\b(Mr|Ms|Mrs|Miss|Dr|Professor)\.? {re.escape(e)}\b',t+' '+e,en)
    return re.sub(r'\s+',' ',en).replace('‑','-')
def doc(c,ja,prev,names,titles=None,terms=None,k=3):
    """Translate the line together with the k lines before it as one short passage (the model was trained on passages),
    and keep the last output line. Falls back to the line alone if the line count does not match."""
    src=[pre(x,names,titles,terms) for x in prev[-k:]]+[pre(ja,names,titles,terms)]
    if len(src)>1:
        out=[l for l in c.raw('\n'.join(src)).split('\n') if l.strip()]
        if len(out)==len(src): return post(out[-1],names,titles),'doc'
    return post(c.raw(src[-1]).split('\n')[0],names,titles),'line'
