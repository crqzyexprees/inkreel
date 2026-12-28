# Build the blind pack for round 2 (8 new pages nobody on job 6 has looked at).
import json,cv2,os,sys
sys.path.insert(0,os.path.dirname(__file__))
from say import page_text
B='/tmp/claude-0/s/544548556366/scratchpad/big-bets'; J=B+'/jobs/06'
PAGES=[1,4,6,7,9,11,15,18]
os.makedirs(J+'/blind/pages',exist_ok=True); os.makedirs(J+'/blind_key',exist_ok=True)
lines=[]
for p in PAGES:
    pj=json.load(open(f'{B}/jobs/01/heldout_run/w/pages/{p:04d}.json'))
    img=cv2.imread(f'{B}/jobs/01/heldout_locked/ja/'+pj['name'])
    lines.append(f'PAGE {p}')
    for r in pj['regions']:
        en=(r.get('en') or '').strip()
        if en in ('','='): continue
        x0,y0,x1,y1=r['box']
        cv2.rectangle(img,(x0,y0),(x1,y1),(0,140,255),3)
        cv2.rectangle(img,(x0-4,y0-50),(x0+70,y0),(255,255,255),-1)
        cv2.putText(img,str(r['id']),(x0,y0-8),cv2.FONT_HERSHEY_SIMPLEX,1.6,(31,22,196),5)
        lines.append(f"  {r['id']}: {' '.join(en.split())}")
    cv2.imwrite(f'{J}/blind/pages/page-{p:02d}.jpg',cv2.resize(img,(1061,1500)),[cv2.IMWRITE_JPEG_QUALITY,82])
open(J+'/blind/lines.txt','w').write('\n'.join(lines)+'\n')
open(J+'/blind/INSTRUCTIONS_marker.txt','w').write('''You are marking 8 manga pages by hand. Use only the files in this folder (pages/page-NN.jpg and lines.txt). Do not open anything else.
The manga is Japanese: panels are read top to bottom and, within a row, RIGHT TO LEFT. Each numbered orange box on a page is one balloon or caption; lines.txt gives its English words by page and number.
Cast you may meet: Saito (young doctor, dark hair, white coat or shirt and patterned tie); Akagi (young woman, short light hair; a nurse); Miyamura (a patient, older man with a moustache); "The senior doctor" (tall man with glasses). Anyone else: give a short label such as "A nurse".
Write one file, key.json:
{"pages": {"<page number>": {"panels": [   <- panels in reading order
    {"lines": [{"id": <number>, "speaker": "<name from the cast, or your label, or null for narration>", "kind": "speech|thought|caption|sound"}]}  <- lines in the order a reader takes them; a panel with no numbered line has "lines": []
  ]}}},
 "questions": [{"page": <n>, "q": "...", "a": "...", "needs": "picture|words|speaker"}]}   <- exactly 3 per page: one that needs the picture, one the words, one who is speaking
Questions must be answerable by someone who can see the page, in a few words, and must not contain the answer.
If an order or a speaker is genuinely arguable, add "unsure": true to that line.
''')
open(J+'/blind/INSTRUCTIONS_listener.txt','w').write('''You are a listener. Use only spoken_local.txt (what a blind reader heard for 8 separate pages) and the questions you are given (the "q" fields of key.json's questions, WITHOUT the answers). Do not open the pictures or any other file.
Answer each question in at most 15 words. If what was heard does not tell you, answer exactly: can't tell. Do not guess.
Write answers.json: [{"page": n, "q": "...", "answer": "..."}]. A third party then grades them against the "a" fields.
''')
loc=json.load(open(J+'/heldout2/local/narration.json'))
open(J+'/blind/spoken_local.txt','w').write("\n\n".join(page_text(loc,p) for p in PAGES)+'\n')
os.system(f'cp {J}/heldout2/local/narration.json {J}/blind_key/local_narration.json')
open(J+'/blind_key/README.txt','w').write('''Not for the marker or the listener.
local_narration.json = what the local helper produced for the 8 pages (frozen before anyone looked at them).
Score once the marker has written blind/key.json:
    python3 ../score_blind.py ../blind/key.json local_narration.json
''')
print('pack ready')
