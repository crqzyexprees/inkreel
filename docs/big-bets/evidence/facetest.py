import cv2,sys,glob,json
J='/tmp/claude-0/s/544548556366/scratchpad/big-bets/jobs/06'
yn=cv2.FaceDetectorYN.create(J+'/models/face/yunet.onnx','',(320,320),0.3,0.3,5000)
for p in [2,3,5,8,10,14,17,19]:
    img=cv2.imread(f'/tmp/claude-0/s/544548556366/scratchpad/big-bets/jobs/01/heldout_locked/ja/p-{p:03d}.jpg')
    g=cv2.equalizeHist(cv2.cvtColor(img,cv2.COLOR_BGR2GRAY))
    a=[]
    h,w=img.shape[:2]; s=1000/h; sm=cv2.resize(img,(int(w*s),1000)); yn.setInputSize((sm.shape[1],sm.shape[0]))
    _,f=yn.detect(sm); f=[] if f is None else f
    print(p,'anime',len(a),'yunet',len(f))
    for (x,y,ww,hh) in a: cv2.rectangle(img,(x,y),(x+ww,y+hh),(0,0,255),6)
    for r in f:
        x,y,ww,hh=[int(v/s) for v in r[:4]]; cv2.putText(img,'%.2f'%r[14],(x,y-8),cv2.FONT_HERSHEY_SIMPLEX,1.5,(0,120,0),4); cv2.rectangle(img,(x,y),(x+ww,y+hh),(0,160,0),6)
    cv2.imwrite(f'{J}/dev/face_{p:02d}.jpg',cv2.resize(img,(424,600)))
