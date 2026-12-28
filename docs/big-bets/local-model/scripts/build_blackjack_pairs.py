"""Aligned Japanese/English line pairs from 'Give My Regards to Black Jack' (SHUHO SATO; free to translate/adapt,
https://densho810.com/free/). NEVER run this on volume 2 pages 11-42 (job 1's held-out and fresh sets).

  python build_blackjack_pairs.py --ja DIR --en DIR --out pairs.jsonl [--read-cache DIR] [--helper path/to/inkreel_translate.py]

--ja/--en: folders with the same page numbers, files ja-NNN.jpg / en-NNN.jpg (pdfimages -j of the two editions).
Steps per page: 1 find and read the Japanese places (job 1's helper: ogkalu detector + manga-ocr, both Apache-2.0), or reuse
job 1's pages/NNNN.json from --read-cache; 2 register the English scan onto the Japanese one (affine ECC, as in
big-bets/notes/translate.md; skip the page if correlation < .90); 3 crop each Japanese bubble's place out of the registered
English page and read it with RapidOCR (PP-OCR models, Apache-2.0); 4 keep clean pairs and attach the previous 3 Japanese
lines and their English as context. """
import argparse,glob,json,os,re,sys
import cv2,numpy as np
from PIL import Image
ap=argparse.ArgumentParser(); ap.add_argument('--ja',required=True); ap.add_argument('--en',required=True); ap.add_argument('--out',required=True)
ap.add_argument('--volume',default='1'); ap.add_argument('--read-cache'); ap.add_argument('--helper'); ap.add_argument('--pages',default=''); ap.add_argument('--threads',type=int,default=2); ap.add_argument('--vocab',help='English text file; pairs with a word not seen there are dropped (catches OCR damage)'); ap.add_argument('--names',default='Saito,Eiroku,Eidai,Miyamura,Akagi,Kita,Saburo,Japan,Tokyo,Dr,Mr,Ms,Mrs')
a=ap.parse_args()
cv2.setNumThreads(a.threads); os.environ.setdefault('OMP_NUM_THREADS',str(a.threads))
from rapidocr_onnxruntime import RapidOCR
EN=RapidOCR(intra_op_num_threads=a.threads,inter_op_num_threads=1)
M=None
def ja_regions(idx,path):
    global M
    c=a.read_cache and os.path.join(a.read_cache,f'{idx:04d}.json')
    if c and os.path.exists(c):
        try: return [r for r in json.load(open(c))['regions']]
        except ValueError: os.remove(c)   # half-written cache (disk filled once): read the page again
    if not a.helper: return []
    if M is None:
        import importlib.util
        sp=importlib.util.spec_from_file_location('it',a.helper); it=importlib.util.module_from_spec(sp); sp.loader.exec_module(it)
        M=(it,it.Models(a.threads))
    it,mod=M; regs=it.find_regions(mod,Image.open(path).convert('RGB'),faint=False)
    if c:
        with open(c+'.tmp','w') as f: json.dump(dict(index=idx,regions=regs),f,ensure_ascii=False)
        os.replace(c+'.tmp',c)
    return regs
def register(ja,en):
    if ja.shape!=en.shape: en=cv2.resize(en,(ja.shape[1],ja.shape[0]))
    f=lambda q:cv2.GaussianBlur(cv2.resize(q,None,fx=.5,fy=.5,interpolation=cv2.INTER_AREA),(0,0),4).astype(np.float32)
    s,t=f(ja),f(en);(dx,dy),_=cv2.phaseCorrelate(s,t);W=np.float32([[1,0,dx],[0,1,dy]])
    try: cc,W=cv2.findTransformECC(s,t,W,cv2.MOTION_AFFINE,(3,120,1e-5),None,5)
    except cv2.error: return None,0
    W=W.copy();W[:,2]*=2
    return cv2.warpAffine(en,W,(ja.shape[1],ja.shape[0]),flags=cv2.INTER_LINEAR|cv2.WARP_INVERSE_MAP,borderValue=255),cc
def read_en(img,box,pad=12):
    x0,y0,x1,y1=box; x0=max(0,x0-pad);y0=max(0,y0-pad);x1=min(img.shape[1],x1+pad);y1=min(img.shape[0],y1+pad)
    crop=cv2.cvtColor(cv2.resize(img[y0:y1,x0:x1],None,fx=1.5,fy=1.5,interpolation=cv2.INTER_CUBIC),cv2.COLOR_GRAY2BGR)
    res,_=EN(crop)
    if not res: return '',0
    res=sorted(res,key=lambda r:(min(p[1] for p in r[0])))
    txt=' '.join(r[1].strip() for r in res); txt=re.sub(r'-\s+(?=[A-Za-z])','',txt)   # undo line-break hyphens
    return re.sub(r'\s+',' ',txt).strip(), sum(float(r[2]) for r in res)/len(res)
def clean(ja,en,conf):
    if conf<.72 or not en or not ja: return False
    if re.search(r'[ぁ-んァ-ヶ一-龥]',en): return False
    al=sum(c.isalpha() for c in en)
    if al<2 or al/len(en)<.55: return False
    r=len(en)/max(1,len(ja))
    return .5<=r<=6
def sentence_case(e):
    if not e.isupper(): return e
    e=re.sub(r'(^|[.!?]\s+)([a-z])',lambda m:m.group(1)+m.group(2).upper(),e.lower())
    e=re.sub(r"\bi\b",'I',e)
    return re.sub(r"[A-Za-z]+",lambda m:NAMES.get(m.group(0).lower(),m.group(0)),e)
NAMES={n.lower():n for n in a.names.split(',')}
VOC=None
if a.vocab:
    VOC=set(re.findall(r"[a-z']+",open(a.vocab,encoding='utf8').read().lower()))|set(NAMES)
def known(e): return VOC is None or all(w in VOC or w.strip("'") in VOC for w in re.findall(r"[a-z']+",e.lower()))
want=None
if a.pages: lo,hi=a.pages.split('-'); want=range(int(lo),int(hi)+1)
n=k=bad=0
donef=a.out+'.done'; done=set(open(donef).read().split()) if os.path.exists(donef) else set()   # resumable: finished pages are skipped
if not done and os.path.exists(a.out): os.remove(a.out)
out=open(a.out,'a')
for jp in sorted(glob.glob(os.path.join(a.ja,'ja-*.jpg'))):
    idx=int(re.search(r'(\d+)\.jpg',jp).group(1)); ep=os.path.join(a.en,f'en-{idx:03d}.jpg')
    if (want and idx not in want) or not os.path.exists(ep) or str(idx) in done: continue
    if int(a.volume)==2 and 10<=idx<=41: continue   # volume 2 PDF pages 11-42 (0-based 10-41) are held out: never read
    regs=[r for r in ja_regions(idx,jp) if r['kind'] in('bubble','caption') and r.get('ja')]
    if not regs: open(donef,'a').write(f'{idx}\n'); continue
    ja=cv2.imread(jp,0); en,cc=register(ja,cv2.imread(ep,0))
    if en is None or cc<.9: bad+=1; print('page',idx,'not registered',round(cc,3),flush=True); open(donef,'a').write(f'{idx}\n'); continue
    prev=[]
    for r in regs:
        n+=1; e,conf=read_en(en,r.get('bubble') or r['box'])
        if clean(r['ja'],e,conf) and known(e):
            k+=1; e=sentence_case(e)   # edition is lettered in capitals
            out.write(json.dumps(dict(ja=r['ja'],en=e,prev=prev[-3:],src=f'blackjack-v{a.volume}-p{idx}',conf=round(conf,2),
                licence='densho810.com/free: translation/adaptation allowed, credit SHUHO SATO'),ensure_ascii=False)+'\n'); out.flush()
            prev.append(dict(ja=r['ja'],en=e))
        else: prev.append(dict(ja=r['ja'],en=''))
    open(donef,'a').write(f'{idx}\n'); print('page',idx,'places',n,'pairs',k,flush=True)
print('places',n,'clean pairs',k,'pages not registered',bad)
