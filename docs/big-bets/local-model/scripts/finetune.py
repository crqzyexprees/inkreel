"""Fine-tune a small MIT/Apache translation model on manga line pairs with a LoRA adapter (PEFT).

GPU (the full run, what the owner should run; ~1-2 h on one 24 GB card):
  pip install torch transformers peft sentencepiece sacrebleu
  python scripts/finetune.py --base cyberagent/CAT-Translate-1.4b --train data/train.jsonl --out runs/cat14-manga \
      --epochs 2 --batch 16 --lr 2e-4 --rank 16 --max-len 320 --bf16
  python scripts/finetune.py --base cyberagent/CAT-Translate-1.4b --adapter runs/cat14-manga --eval data/heldout.jsonl --bf16   # scores
  python scripts/finetune.py --base cyberagent/CAT-Translate-1.4b --adapter runs/cat14-manga --merge runs/cat14-manga-merged
  # then, with llama.cpp:  python convert_hf_to_gguf.py runs/cat14-manga-merged --outtype f16 --outfile cat14-manga-f16.gguf
  #                        llama-quantize cat14-manga-f16.gguf cat14-manga-q4.gguf Q4_K_M
CPU smoke test (what was run here): --base models/cat08 --max-train 16 --epochs 1 --batch 2 --threads 2

Each training record: {"ja": str, "en": str, "prev": [str | {"ja":..,"en":..}], "names": "斉藤=Saito, ..." (optional)}.
The prompt is the one in build_prompt(); the app must send the same one. Loss is taken on the English answer only."""
import argparse,json,random,sys,time
ap=argparse.ArgumentParser()
ap.add_argument('--base',required=True); ap.add_argument('--train'); ap.add_argument('--out'); ap.add_argument('--adapter'); ap.add_argument('--eval'); ap.add_argument('--merge')
ap.add_argument('--epochs',type=float,default=2); ap.add_argument('--batch',type=int,default=16); ap.add_argument('--lr',type=float,default=2e-4); ap.add_argument('--rank',type=int,default=16)
ap.add_argument('--max-len',type=int,default=320); ap.add_argument('--max-train',type=int,default=0); ap.add_argument('--threads',type=int,default=0); ap.add_argument('--bf16',action='store_true'); ap.add_argument('--seed',type=int,default=0)
ap.add_argument('--memory',help='series memory JSON (names, titles, terms): names are written into the Japanese before training and scoring, as the shipped translator does'); ap.add_argument('--attn-only',action='store_true',help='smaller adapter: attention projections only'); ap.add_argument('--max-eval',type=int,default=0); ap.add_argument('--max-minutes',type=float,default=0,help='stop training after this long and save (the lr schedule is then cut short: say so when reporting)'); ap.add_argument('--eval-out')
a=ap.parse_args()
import torch
if a.threads: torch.set_num_threads(a.threads)
from transformers import AutoTokenizer,AutoModelForCausalLM
from peft import LoraConfig,get_peft_model,PeftModel
dev='cuda' if torch.cuda.is_available() else 'cpu'; dt=torch.bfloat16 if a.bf16 else torch.float32
tok=AutoTokenizer.from_pretrained(a.base); model=AutoModelForCausalLM.from_pretrained(a.base,dtype=dt).to(dev)
if tok.pad_token is None: tok.pad_token=tok.eos_token
import os as _os; sys.path.insert(0,_os.path.dirname(_os.path.abspath(__file__)))
MEM=json.load(open(a.memory)) if a.memory else None
if MEM: import catlib
def PRE(t): return catlib.pre(t,MEM['names'],MEM.get('titles'),MEM.get('terms')) if MEM else t
def build_prompt(r):
    r=dict(r,ja=PRE(r['ja']),prev=[PRE(x['ja'] if isinstance(x,dict) else x) for x in r.get('prev',[])])
    """With no context and no names this is exactly CAT-Translate's own prompt, so the untuned model is not disadvantaged."""
    p="Translate the following Japanese text into English."
    prev=[(x['ja'] if isinstance(x,dict) else x) for x in r.get('prev',[])]
    if r.get('names') or prev:
        p+="\nThis is one line of manga dialogue."
        if r.get('names'): p+=" Names: "+r['names']
        if prev: p+="\nPrevious lines:\n"+"\n".join(prev)+"\n\nLine to translate:"
        else: p+="\n"
        return p+"\n"+r['ja']
    return p+"\n\n"+r['ja']
# CAT-Translate / sarashina2.2: tokenise with the SentencePiece file itself. transformers 5.27.1's LlamaTokenizer splits this
# Unigram vocabulary character by character (seen here), which silently ruins training and scoring.
import os,sentencepiece as spm
spf=os.path.join(a.base,'tokenizer.model') if os.path.isdir(a.base) else __import__('huggingface_hub').hf_hub_download(a.base,'tokenizer.model')
sp=spm.SentencePieceProcessor(model_file=spf); USER,ASSIST,EOS,PAD=sp.piece_to_id('<|user|>'),sp.piece_to_id('<|assistant|>'),2,3
assert sp.encode("Translate the following",out_type=str)==['Translat','e','▁the','▁follow','ing'], 'unexpected vocabulary: this script is written for CAT-Translate'
def p_ids(r): return [USER]+sp.encode(build_prompt(r))+[EOS,ASSIST]
def gen(m,r):
    x=torch.tensor([p_ids(r)]).to(dev)
    with torch.no_grad(): y=m.generate(input_ids=x,attention_mask=torch.ones_like(x),max_new_tokens=80,do_sample=False,eos_token_id=EOS,pad_token_id=PAD)
    o=sp.decode([t for t in y[0,x.shape[1]:].tolist() if t not in (EOS,PAD)]).strip().split('\n')[0]
    return catlib.post(o,MEM['names'],MEM.get('titles')) if MEM else o
if a.adapter: model=PeftModel.from_pretrained(model,a.adapter)
if a.merge: model=model.merge_and_unload(); model.save_pretrained(a.merge); tok.save_pretrained(a.merge); print('copy tokenizer.model next to it before converting to GGUF'); sys.exit(0)
if a.eval:
    import sacrebleu
    rows=[json.loads(l) for l in open(a.eval)]; rows=rows[:a.max_eval] if a.max_eval else rows; rows=[dict(r,prev=[]) for r in rows]   # scored line by line
    model.eval(); t=time.time(); hyp=[gen(model,r) for r in rows]
    for k in ('official','claude'):
        if k in rows[0]: print('chrF vs',k,round(sacrebleu.corpus_chrf([h.lower() for h in hyp],[[r[k].lower() for r in rows]]).score,1))
    print('s/line',round((time.time()-t)/len(rows),2)); json.dump([dict(ja=r['ja'],hyp=h) for r,h in zip(rows,hyp)],open(a.eval_out or ((a.adapter or 'base').rstrip('/')+'.heldout.json'),'w'),ensure_ascii=False,indent=1); sys.exit(0)
random.seed(a.seed); torch.manual_seed(a.seed)
rows=[json.loads(l) for l in open(a.train)]; random.shuffle(rows)
if a.max_train: rows=rows[:a.max_train]
model=get_peft_model(model,LoraConfig(r=a.rank,lora_alpha=2*a.rank,lora_dropout=0.05,task_type='CAUSAL_LM',
    target_modules=['q_proj','k_proj','v_proj','o_proj']+([] if a.attn_only else ['gate_proj','up_proj','down_proj']))); model.print_trainable_parameters()
def batchify(rs):
    ids=[];lab=[]
    for r in rs:
        p=p_ids(r); t=sp.encode(r['en'])+[EOS]
        x=(p+t)[:a.max_len]; ids.append(x); lab.append(([-100]*len(p)+t)[:a.max_len])
    n=max(map(len,ids)); pad=PAD
    return (torch.tensor([x+[pad]*(n-len(x)) for x in ids]),torch.tensor([[1]*len(x)+[0]*(n-len(x)) for x in ids]),torch.tensor([x+[-100]*(n-len(x)) for x in lab]))
opt=torch.optim.AdamW([p for p in model.parameters() if p.requires_grad],lr=a.lr,weight_decay=0.0)
steps=int(len(rows)*a.epochs/a.batch); warm=max(1,steps//20)
sched=torch.optim.lr_scheduler.LambdaLR(opt,lambda s:min(1,(s+1)/warm)*max(0.0,1-s/max(1,steps)))
model.train(); t0=time.time()
for s in range(steps):
    b=[rows[(s*a.batch+i)%len(rows)] for i in range(a.batch)]; i,m,l=[x.to(dev) for x in batchify(b)]
    loss=model(input_ids=i,attention_mask=m,labels=l).loss; loss.backward(); torch.nn.utils.clip_grad_norm_(model.parameters(),1.0); opt.step(); sched.step(); opt.zero_grad()
    if s%10==0 or s==steps-1: print(f'step {s+1}/{steps} loss {loss.item():.3f} {time.time()-t0:.0f}s',flush=True)
    if a.max_minutes and time.time()-t0>a.max_minutes*60: print('stopped by --max-minutes at step',s+1,flush=True); break
model.save_pretrained(a.out); print('saved',a.out)
