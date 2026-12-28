import re,sys
J='/tmp/claude-0/s/544548556366/scratchpad/big-bets/jobs/08'
log=open(J+'/sim-1M.log').read().strip().split('\n')
rows=[];runs=[]
for a,b in zip(log[0::2],log[1::2]):
    name=a.split(':')[0]; n=int(re.search(r': (\d+) schedules',a).group(1))
    g=lambda pat,s=b:int(re.search(pat,s).group(1))
    d=g(r'ended different: (\d+)');l=g(r'had seen: (\d+)');acc=g(r'accepted: (\d+)');nl=g(r'true time: (\d+)')
    runs.append((name,n,d,l,acc,nl,a))
    pc=lambda x:'%s (%.1f%%)'%(format(x,','),100*x/n) if x else '0'
    rows.append('<tr><td>%s</td><td class="n">%s</td><td class="n">%s</td><td class="n">%s</td><td class="n">%s</td><td class="n">%s</td></tr>'%(name,format(n,','),pc(d),pc(l),pc(acc),pc(nl)))
m=runs[0]; a=m[6]
f=lambda pat:format(int(re.search(pat,a).group(1)),',')
faults='In the main run: %s changes, %s syncs, %s crashes, %s files skipped (another Profile\'s, cut-off, damaged or half-written), %s restores of an old copy.'%(f(r'(\d+) changes'),f(r'(\d+) syncs'),f(r'(\d+) crashes'),f(r'(\d+) bad'),f(r'(\d+) restores'))
head='In %s random schedules with crashes, wrong clocks and broken files, every device ended the same and no change was lost to one its author had already seen.'%format(m[1],',') if m[2]==m[3]==m[4]==0 else 'The sync core failed %d of %s random schedules.'%(m[2]+m[3]+m[4],format(m[1],','))
t=open(J+'/page/index.tmpl.html').read()
import os,glob
bridge=open(J+'/bridge-test.log').read().replace('<','&lt;')
shots=sorted(glob.glob(J+'/page/*.jpg'))
sh='<h3>The real app, two computers, one folder, nobody presses Sync</h3><p>Driven by the app\'s own autopilot under a virtual display. Computer A: folder and key set, app closed (that syncs). A chapter is read to page 13 on A and the title is changed with Edit info. A is opened and closed again. Computer B, a new empty Profile with the same key, is closed and opened: it shows the Library, the edited title and the place. Last, B\'s folder is made unreachable: the Profile opens as usual and Settings says why the sync failed.</p>'+''.join('<figure style="margin:10px 0"><img style="max-width:100%%;border:1px solid var(--line);border-radius:8px" src="%s"><figcaption class="mut">%s</figcaption></figure>'%(os.path.basename(x),os.path.basename(x)[:-4].replace('-',' ')) for x in shots) if shots else '<p><b>No screenshots this round:</b> the rebuilt app did not finish building in time. Script: <code>jobs/08/drive3/run.sh</code>.</p>'
nd='' if shots else '<li>The run of the real app with screenshots (build did not finish in time).</li>'
t=t.replace('__BRIDGE__',bridge).replace('__SHOTS__',sh).replace('__NOTDONE__',nd).replace('__NL__','%.1f%%'%(100*m[5]/m[1]))
t=t.replace('__WIN__',open(J+'/win.txt').read().strip()).replace('__APPTESTS__',open(J+'/apptests.txt').read().strip())
t=t.replace('__HEADLINE__',head).replace('__N__',format(m[1],',')).replace('__DIV__',str(m[2])).replace('__LOST__',str(m[3])).replace('__ROWS__','\n'.join(rows)).replace('__FAULTS__',faults)
open(J+'/page/index.html','w').write(t)
s=open(J+'/STATUS.md').read()
if 'SIMRESULTS' in s:
    s=s.replace('SIMRESULTS','`<job dir>/sync_sim_bin 1000000 3` (= `cargo run --release -p inkreel-core --example sync_sim -- 1000000 3`), full output in `sim-1M.log`:\nSIMLOG')
s=re.sub(r'SIMLOG.*?(?=\n\n10,000-manga)','SIMLOG\n'+'\n'.join('- '+x for x in log),s,flags=re.S)

open(J+'/STATUS.md','w').write(s)
print(head); print(len(t))
