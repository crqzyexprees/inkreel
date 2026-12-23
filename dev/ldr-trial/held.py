# held-out gate: pages 40..208 step 7 of GMRTBJ vol 1 (never used for tuning). usage: held.py part nparts
import ldr,numpy as np,io,struct,cv2,sys,json
from PIL import Image
import pillow_jxl
from skimage.metrics import structural_similarity as ssim
part,nparts=int(sys.argv[1]),int(sys.argv[2]); ldr.GATE=0.5
def enc(a,fmt,q):
    bio=io.BytesIO(); im=Image.fromarray(a)
    if fmt=='AVIF': im.save(bio,'AVIF',quality=q,speed=6,subsampling='4:0:0')
    elif fmt=='JXL': im.save(bio,'JXL',quality=q,effort=7)
    elif fmt=='WEBP': im.convert('RGB').save(bio,'WEBP',quality=q,method=4)
    else: im.save(bio,'JPEG',quality=q,optimize=True)
    return bio.getvalue()
def at(a,fmt,q,cache):
    if q not in cache:
        b=enc(a,fmt,q); cache[q]=(len(b),ssim(a,np.asarray(Image.open(io.BytesIO(b)).convert('L'))))
    return cache[q]
def size_at(a,fmt,T):
    c={}; lo,hi=1,{'JPEG':95,'JXL':99}.get(fmt,100)
    if at(a,fmt,hi,c)[1]<T: return None
    while hi-lo>1:
        m=(lo+hi)//2
        if at(a,fmt,m,c)[1]>=T: hi=m
        else: lo=m
    (s0,t0),(s1,t1)=at(a,fmt,lo,c),at(a,fmt,hi,c)
    if t0>=T: return s0
    return s0+(s1-s0)*(T-t0)/(t1-t0)
pages=list(range(40,209,7))[part::nparts]
for n in pages:
    f=f'data/ja/p-{n:03d}.jpg'; a=np.asarray(Image.open(f).convert('L'))
    b=ldr.encode(a,60); d=ldr.decode(b); rl=struct.unpack_from('<I',b,0)[0]; T=ssim(a,d)
    comps=ldr.unpack_recipe(b[4:4+rl])[1]
    gate=np.zeros(((a.shape[0]+15)//16+1,(a.shape[1]+15)//16+1),bool)
    for c in comps: gate|=c[2]>0
    m=cv2.resize(gate.astype(np.uint8),(gate.shape[1]*16,gate.shape[0]*16),interpolation=cv2.INTER_NEAREST)[8:8+a.shape[0],8:8+a.shape[1]].astype(bool)
    ideal=np.where(m,cv2.GaussianBlur(a,(0,0),6),a)
    r=dict(page=n,src=__import__('os').path.getsize(f),ldr=len(b),recipe=rl,ssim=T,tone=float(m.mean()),maxerr=int(np.abs(a.astype(int)-d).max()),
           psnr=float(10*np.log10(255**2/((a.astype(float)-d)**2).mean())),avif60=len(enc(a,'AVIF',60)),oracle60=len(enc(ideal,'AVIF',60)))
    for fmt in ('AVIF','JXL','WEBP','JPEG'): r[fmt]=size_at(a,fmt,T)
    print(json.dumps(r),flush=True)
