import json,base64,os,html,subprocess,sys
sys.path.insert(0,os.path.dirname(__file__))
from say import panel as say_panel
B='/tmp/claude-0/s/544548556366/scratchpad/big-bets'; J=B+'/jobs/06'
from PIL import Image
import io
def img_uri(path,w,q=62):
    im=Image.open(path).convert('RGB'); im=im.resize((w,int(im.height*w/im.width)))
    b=io.BytesIO(); im.save(b,'JPEG',quality=q); return 'data:image/jpeg;base64,'+base64.b64encode(b.getvalue()).decode()
def file_uri(path,mime): return f'data:{mime};base64,'+base64.b64encode(open(path,'rb').read()).decode()
R=json.load(open(J+'/results.json'))
ceil=json.load(open(J+'/heldout/ceiling/narration.json'))['pages']
loc=json.load(open(J+'/heldout/local/narration.json'))['pages'] if os.path.exists(J+'/heldout/local/narration.json') else {}
judge=json.load(open(J+'/heldout/desc_judgement.json')) if os.path.exists(J+'/heldout/desc_judgement.json') else {}
e=html.escape
try_panels=[say_panel(i,len(ceil['17']['panels']),p) for i,p in enumerate(ceil['17']['panels'])]
shots=''
for name,cap in [('p3-panel5.png','Inkreel itself, driven by script: page 3 of the held-out book, panel 5 being read. The words being spoken are also shown in large type at the foot of the page.'),('p4-panel2.png','Stepping past the last panel turned the page and went on with panel 1 of page 4.')]:
    if os.path.exists(J+'/drive/'+name): shots+=f'<figure><img src="{img_uri(J+"/drive/"+name,900,60)}" alt="{e(cap)}"><figcaption>{e(cap)}</figcaption></figure>'
if not shots: shots='<p class="warn">'+e(R.get('app_note','The app screenshots are missing: the build did not finish in this round.'))+'</p>'
shots2=''
for name,cap in [('local-cursor.png','Round 2, spoken screens: the Local list after F8, Ctrl+3 and Down. Nothing new is drawn; the app spoke the screen name and the book under the keyboard cursor (log below).')]:
    if os.path.exists(J+'/drive2/'+name): shots2+=f'<figure><img src="{img_uri(J+"/drive2/"+name,900,60)}" alt="{e(cap)}"><figcaption>{e(cap)}</figcaption></figure>'
if os.path.exists(J+'/drive2/spoken.log'):
    shots2+='<pre>'+e(open(J+'/drive2/spoken.log').read().replace('\n<<<','').strip())+'</pre>'
rows=''
for p in sorted(loc,key=int):
    for i,pn in enumerate(loc[p]['panels']):
        v=judge.get(f'{p}.{i+1}','')
        cls={'right':'ok','partly':'mid','wrong':'bad'}.get(v,'')
        rows+=f'<tr><td>{p}.{i+1}</td><td>{e(pn["description"])}</td><td class="{cls}">{e(v)}</td></tr>'
local17=''
if '17' in loc:
    local17='\n'.join(e(say_panel(i,len(loc['17']['panels']),p)) for i,p in enumerate(loc['17']['panels']))
def big(n,l): return f'<div class="big"><b>{n}</b><span>{l}</span></div>'
H=f'''<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Job 6: comics that blind readers can hear</title>
<style>
:root{{--bg:#fff;--fg:#0c0c0e;--dim:#5b5b62;--line:#e4e4e8;--red:#c4161f;--card:#f6f6f8}}
@media(prefers-color-scheme:dark){{:root{{--bg:#0c0c0e;--fg:#f3f3f5;--dim:#a3a3ad;--line:#2a2a30;--card:#17171b}}}}
*{{box-sizing:border-box}}body{{margin:0;background:var(--bg);color:var(--fg);font:17px/1.55 Inter,system-ui,-apple-system,Segoe UI,Roboto,sans-serif}}
main{{max-width:900px;margin:0 auto;padding:28px 18px 80px}}h1{{font-size:clamp(26px,5vw,40px);line-height:1.15;margin:.2em 0 .4em}}h2{{margin:2em 0 .5em;font-size:24px;border-top:3px solid var(--red);padding-top:.5em}}
.kicker{{color:var(--red);font-weight:700;letter-spacing:.04em;text-transform:uppercase;font-size:13px}}
.bigs{{display:grid;grid-template-columns:repeat(auto-fit,minmax(160px,1fr));gap:12px;margin:18px 0}}.big{{background:var(--card);border-radius:12px;padding:14px}}.big b{{display:block;font-size:34px;line-height:1.1;color:var(--red)}}.big span{{font-size:14px;color:var(--dim)}}
img{{max-width:100%;height:auto;border:1px solid var(--line);border-radius:8px}}figure{{margin:14px 0}}figcaption{{font-size:14px;color:var(--dim)}}
table{{border-collapse:collapse;width:100%;font-size:15px;table-layout:fixed}}td,th{{overflow-wrap:anywhere}}td,th{{border-bottom:1px solid var(--line);padding:7px 8px;text-align:left;vertical-align:top}}
.ok{{color:#1a7f37;font-weight:700}}.mid{{color:#9a6700;font-weight:700}}.bad{{color:var(--red);font-weight:700}}
pre{{background:var(--card);padding:12px;border-radius:8px;overflow-x:auto;font-size:13.5px;white-space:pre-wrap}}code{{font-size:.92em}}
button{{font:inherit;font-weight:700;padding:10px 16px;border-radius:10px;border:2px solid var(--fg);background:var(--bg);color:var(--fg);cursor:pointer;margin:4px 6px 4px 0}}button.primary{{background:var(--red);border-color:var(--red);color:#fff}}button:focus-visible{{outline:3px solid var(--red);outline-offset:2px}}
#now{{background:#0c0c0e;color:#fff;font-size:21px;padding:16px 18px;border-radius:10px;min-height:5em;margin:10px 0}}
.two{{display:grid;grid-template-columns:1fr 1fr;gap:16px}}@media(max-width:640px){{.two{{grid-template-columns:1fr}}}}
.warn{{border-left:4px solid var(--red);padding:6px 12px;background:var(--card)}}small,.dim{{color:var(--dim)}}audio{{width:100%}}
</style><main>
<div class="kicker">Inkreel big bets · job 6 · rounds 1 and 2 · 23 Dec 2026</div>
<h1>{e(R['headline'])}</h1>
<p>{R['lede']}</p>
<div class="bigs">{''.join(big(n,l) for n,l in R['bigs'])}</div>

{R.get('extra','')}
{shots2}
<h2>Try it: hear one page</h2>
<p>This is held-out page 17 as Inkreel reads it with the narration Claude wrote from the page (the ceiling, not the local helper). Press <b>N</b> to read the page, <b>.</b> for the next panel, <b>,</b> for the one before: the same keys as in the reader. The buttons use your browser's own voice; the recording below is the free system voice a Linux reader would get by default.</p>
<div class="two"><div><img src="{img_uri(B+'/jobs/01/heldout_locked/ja/p-017.jpg',520,58)}" alt="A manga page: a young doctor bows to a woman on a park bench and asks to borrow money."><figcaption>Give My Regards to Black Jack, vol. 2 © Shuho Sato, used under the author's free-use terms (densho810.com/free). Japanese original; the English lines are job 1's.</figcaption></div>
<div><button class="primary" id="bn">Read page (N)</button><button id="bp">Previous (,)</button><button id="bx">Next (.)</button><button id="bs">Stop</button>
<div id="now" aria-live="polite">Press N.</div>
<p><small>Recording made with eSpeak NG, the usual default voice behind Speech Dispatcher, run directly; 68 seconds:</small></p><audio controls src="{file_uri(J+'/audio/p17_ceiling.mp3','audio/mpeg')}"></audio></div></div>
<script>
const P={json.dumps(try_panels)};let i=-1,all=false;const now=document.getElementById('now');
function say(k,cont){{if(k<0||k>=P.length){{now.textContent=k<0?'Start of the page.':'End of the page.';return}}i=k;all=cont;now.textContent=P[k];if(window.speechSynthesis){{speechSynthesis.cancel();const u=new SpeechSynthesisUtterance((k==0?'Page 17. ':'')+P[k]);u.lang='en';u.onend=()=>{{if(all&&i==k&&k+1<P.length)say(k+1,true)}};speechSynthesis.speak(u)}}}}
function stop(){{all=false;if(window.speechSynthesis)speechSynthesis.cancel()}}
bn.onclick=()=>say(0,true);bx.onclick=()=>say(i+1,false);bp.onclick=()=>say(i-1,false);bs.onclick=stop;
addEventListener('keydown',e=>{{if(e.key=='n')say(0,true);if(e.key=='.')say(i+1,false);if(e.key==',')say(i-1,false);if(e.key=='Escape')stop()}});
</script>

<h2>Round 1: what was measured</h2>
<p>{R['setup']}</p>
<table><tr><th>Measure</th><th>All on the reader's computer</th><th>Claude looking at the page (ceiling)</th></tr>
{''.join(f"<tr><td>{a}</td><td>{b}</td><td>{c}</td></tr>" for a,b,c in R['table'])}</table>
<p class="dim">{R['blind']}</p>

<h2>The same page, as the local helper reads it</h2>
<pre>{local17 or 'The local run of this page did not finish in this round.'}</pre>
<figure><img src="{img_uri(J+'/heldout/local_nodesc/overlay/0017.jpg',520,58) if os.path.exists(J+'/heldout/local_nodesc/overlay/0017.jpg') else ''}" alt="The same page with the panels the helper found outlined and numbered in reading order."><figcaption>Panels the local helper found, numbered in the order it reads them. On this page it merged the two faces in the middle row and split the bottom row badly.</figcaption></figure>

<h2>Every local picture description on the held-out pages</h2>
<p>{R['desc_note']}</p>
<table><tr><th>Page.panel</th><th>What the small local model said</th><th>Checked against the picture</th></tr>{rows}</table>

<h2>In the app</h2>{shots}
<p>{R['app']}</p>

<h2>Run it</h2><pre>{e(R['run'])}</pre>
<h2>Licences</h2><p>{R['licences']}</p>
<h2>Not done</h2><ul>{''.join(f'<li>{x}</li>' for x in R['notdone'])}</ul>
<h2>Needed from the owner</h2><ul>{''.join(f'<li>{x}</li>' for x in R['needs'])}</ul>
</main></html>'''
open(J+'/page/index.html','w').write(H); print(len(H)//1024,'KB')
