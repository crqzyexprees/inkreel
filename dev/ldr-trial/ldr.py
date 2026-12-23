"""LDR: lines + dot recipe coder/decoder (Python reference).
File = recipe (dot lattice frequencies + coarse amplitude/phase maps, lzma) + an AVIF of the page with the dots taken out.
Decoder: decode AVIF, add the dots back from the recipe."""
import numpy as np, io, lzma, struct, cv2
from PIL import Image
import pillow_avif  # noqa
CELL=16; SIG=6.0; BLK=64; MAXK=8

def find_freqs(a, maxk=MAXK, minr=0.12, thr=6.0):
    """peaks of the page-average block power spectrum = dot lattice frequencies (cycles/px)"""
    H,W=a.shape; w=np.hanning(BLK)[:,None]*np.hanning(BLK)[None,:]
    ys=range(0,H-BLK+1,BLK//2); xs=range(0,W-BLK+1,BLK//2)
    blocks=np.stack([a[y:y+BLK,x:x+BLK] for y in ys for x in xs]).astype(np.float32)
    blocks-=blocks.mean(axis=(1,2),keepdims=True)
    P=np.abs(np.fft.fft2(blocks*w))**2
    S=P.mean(0)                       # average power
    fy=np.fft.fftfreq(BLK)[:,None]; fx=np.fft.fftfreq(BLK)[None,:]
    r=np.hypot(fx,fy)
    S=S.copy(); S[r<minr]=0
    med=np.median(S[r>=minr])+1e-9
    half=(fx>0)|((fx==0)&(fy>0))|((np.abs(fx)==.5))   # one of each +-f pair
    out=[]; S2=np.where(half,S,0)
    for _ in range(maxk):
        i=np.unravel_index(np.argmax(S2),S2.shape)
        if S2[i]<thr*med: break
        # sub-bin refinement by centroid over 3x3 (wrapping)
        acc=0; sy=0; sx=0
        for dy in(-1,0,1):
            for dx in(-1,0,1):
                v=S[(i[0]+dy)%BLK,(i[1]+dx)%BLK]; acc+=v; sy+=v*dy; sx+=v*dx
        fyv=(np.fft.fftfreq(BLK)[i[0]]+sy/acc/BLK); fxv=(np.fft.fftfreq(BLK)[i[1]]+sx/acc/BLK)
        out.append((float(fxv),float(fyv),float(S2[i]/med)))
        for dy in range(-2,3):
            for dx in range(-2,3):
                S2[(i[0]+dy)%BLK,(i[1]+dx)%BLK]=0; S2[(-i[0]-dy)%BLK,(-i[1]-dx)%BLK]=0
    return out

def _carrier_phase(shape,fx,fy):
    H,W=shape; y=np.arange(H,dtype=np.float32)[:,None]; x=np.arange(W,dtype=np.float32)[None,:]
    return (2*np.pi*(fx*x+fy*y)).astype(np.float32)

GATE=0.5; ERODE=False
def analyse(a, freqs, amin=8.0):
    """for each lattice frequency: coarse complex amplitude map (quantised amp uint8, phase uint8/64 levels)"""
    H,W=a.shape; f=a.astype(np.float32); comps=[]
    gh,gw=(H+CELL-1)//CELL+1,(W+CELL-1)//CELL+1
    ys=np.minimum(np.arange(gh)*CELL,H-1); xs=np.minimum(np.arange(gw)*CELL,W-1)
    var=(cv2.GaussianBlur(f*f,(0,0),SIG)-cv2.GaussianBlur(f,(0,0),SIG)**2)[np.ix_(ys,xs)]
    raw=[]
    for fx,fy,_ in freqs:
        ph=_carrier_phase(a.shape,fx,fy)
        re=cv2.GaussianBlur(f*np.cos(ph),(0,0),SIG); im=cv2.GaussianBlur(-f*np.sin(ph),(0,0),SIG)
        c=(re[np.ix_(ys,xs)]+1j*im[np.ix_(ys,xs)])*2      # amplitude of cos term
        raw.append((fx,fy,c))
    expl=sum(np.abs(c)**2/2 for _,_,c in raw) if raw else 0
    gate=((expl>GATE*var)&(var>100)) if raw else None
    if ERODE and raw: gate=cv2.erode(gate.astype(np.uint8),np.ones((3,3),np.uint8)).astype(bool)
    for fx,fy,c in raw:
        amp=np.abs(c)*gate; q=np.clip(np.round(amp),0,255).astype(np.uint8); q[amp<amin]=0
        p=np.round(np.angle(c)/(2*np.pi)*64).astype(np.int32)%64; p[q==0]=0
        if q.any(): comps.append((fx,fy,q,p.astype(np.uint8)))
    return comps

def render(shape, comps):
    """the dots: sum of the lattice waves with interpolated amplitude/phase"""
    H,W=shape; out=np.zeros(shape,np.float32)
    for fx,fy,q,p in comps:
        c=q.astype(np.float32)*np.exp(1j*p.astype(np.float32)*(2*np.pi/64))
        gh,gw=q.shape
        M=np.float32([[1/CELL,0,0],[0,1/CELL,0]])
        re=cv2.warpAffine(np.ascontiguousarray(c.real.astype(np.float32)),M,(W,H),flags=cv2.INTER_LINEAR|cv2.WARP_INVERSE_MAP,borderMode=cv2.BORDER_REPLICATE)
        im=cv2.warpAffine(np.ascontiguousarray(c.imag.astype(np.float32)),M,(W,H),flags=cv2.INTER_LINEAR|cv2.WARP_INVERSE_MAP,borderMode=cv2.BORDER_REPLICATE)
        ph=_carrier_phase(shape,fx,fy)
        out+=re*np.cos(ph)-im*np.sin(ph)
    return out

def pack_recipe(shape,comps):
    b=struct.pack('<4sHHB',b'LDR1',shape[1],shape[0],len(comps))
    body=b''
    for fx,fy,q,p in comps:
        b+=struct.pack('<ffHH',fx,fy,q.shape[1],q.shape[0])
        dp=(np.diff(p.astype(np.int16),axis=1,prepend=0)%64).astype(np.uint8); dp[q==0]=0
        body+=q.tobytes()+dp.tobytes()
    return b+lzma.compress(body,format=lzma.FORMAT_RAW,filters=[{'id':lzma.FILTER_LZMA2,'preset':9}])

def unpack_recipe(b):
    _,W,H,n=struct.unpack_from('<4sHHB',b,0); o=9; hd=[]
    for _ in range(n):
        fx,fy,gw,gh=struct.unpack_from('<ffHH',b,o); o+=12; hd.append((fx,fy,gw,gh))
    body=lzma.decompress(b[o:],format=lzma.FORMAT_RAW,filters=[{'id':lzma.FILTER_LZMA2,'preset':9}]); o=0; comps=[]
    for fx,fy,gw,gh in hd:
        q=np.frombuffer(body,np.uint8,gw*gh,o).reshape(gh,gw); o+=gw*gh
        dp=np.frombuffer(body,np.uint8,gw*gh,o).reshape(gh,gw); o+=gw*gh
        # phase was delta-coded along rows but zeroed where amp==0: rebuild
        p=np.zeros((gh,gw),np.uint8)
        prev=np.zeros(gh,np.int16)
        for x in range(gw):
            cur=(prev+dp[:,x])%64; cur=np.where(q[:,x]==0,0,cur); p[:,x]=cur; prev=cur
        comps.append((fx,fy,q,p))
    return (H,W),comps

def _delta_fix(comps):
    """make encoder phase deltas consistent with decoder rule (prev = 0 where amp==0)"""
    return comps  # p is already 0 where q==0, and delta is taken against that p

def encode(a, q=60, speed=6, maxk=MAXK):
    """a: uint8 grey page. returns bytes"""
    freqs=find_freqs(a,maxk)
    comps=analyse(a,freqs)
    rec=pack_recipe(a.shape,comps)
    shape,comps2=unpack_recipe(rec)
    dots=render(a.shape,comps2)
    flat=np.clip(np.round(a.astype(np.float32)-dots),0,255).astype(np.uint8)
    bio=io.BytesIO(); Image.fromarray(flat).save(bio,'AVIF',quality=q,speed=speed,subsampling='4:0:0')
    av=bio.getvalue()
    return struct.pack('<I',len(rec))+rec+av

def decode(b):
    n=struct.unpack_from('<I',b,0)[0]; shape,comps=unpack_recipe(b[4:4+n])
    flat=np.asarray(Image.open(io.BytesIO(b[4+n:])).convert('L'),np.float32)
    return np.clip(np.round(flat+render(shape,comps)),0,255).astype(np.uint8)

if __name__=='__main__':
    import sys
    if sys.argv[1]=='enc':
        a=np.asarray(Image.open(sys.argv[2]).convert('L')); open(sys.argv[3],'wb').write(encode(a,int(sys.argv[4]) if len(sys.argv)>4 else 60))
    else:
        Image.fromarray(decode(open(sys.argv[2],'rb').read())).save(sys.argv[3])
