import json,glob,base64,sys,os,statistics as st
J=os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
rows=sorted([json.loads(l) for f in glob.glob(J+'/py/held*.jsonl') for l in open(f) if l.strip()],key=lambda r:r['page'])
n=len(rows); S=lambda k:sum(r[k] for r in rows if r[k] is not None)
ok=lambda k:[r for r in rows if r[k] is not None]
ratio={k:sum(r[k] for r in ok(k))/sum(r['ldr'] for r in ok(k)) for k in('AVIF','JXL','WEBP','JPEG')}
oracle=S('avif60')/S('oracle60'); tone=100*st.mean(r['tone'] for r in rows)
pp=[r['AVIF']/r['ldr'] for r in rows]
rep=json.load(open(J+'/repack.json')) if os.path.exists(J+'/repack.json') else None
img=lambda f:'data:image/png;base64,'+base64.b64encode(open(J+'/page/'+f,'rb').read()).decode()
kb=lambda x:f'{x/1024:.0f}'
summary=dict(pages=n,ratio=ratio,oracle=oracle,tone=tone,min=min(pp),max=max(pp),ssim=st.mean(r['ssim'] for r in rows),psnr=st.mean(r['psnr'] for r in rows),ldr_kb=S('ldr')/n/1024,recipe_kb=S('recipe')/n/1024,src_kb=S('src')/n/1024,
  avg={k:sum(r[k] for r in ok(k))/len(ok(k))/1024 for k in('AVIF','JXL','WEBP','JPEG')})
json.dump(summary,open(J+'/gate.json','w'),indent=1); print(json.dumps(summary,indent=1))
trs=''.join(f"<tr><td>{r['page']}</td><td>{100*r['tone']:.0f}%</td><td>{kb(r['ldr'])}</td><td>{kb(r['AVIF'])}</td><td>{kb(r['JXL']) if r['JXL'] else '-'}</td><td>{kb(r['WEBP']) if r['WEBP'] else '-'}</td><td>{kb(r['JPEG']) if r['JPEG'] else '-'}</td><td><b>{r['AVIF']/r['ldr']:.2f}</b></td><td>{r['avif60']/r['oracle60']:.2f}</td></tr>" for r in rows)
import re
def med(f,key):
    try: return int(re.search(key+r": \d+ pages, median (\d+) ms",open(J+'/'+f).read()).group(1))
    except Exception: return None
import statistics
_p=[l.split() for l in open(J+'/time-pairs.log')] if os.path.exists(J+'/time-pairs.log') else []
_m=lambda k:[int(l[l.index('median')+1]) for l in _p if l[0]==k]
tj=int(statistics.median(_m('jpg'))) if _p else None; tx=int(statistics.median(_m('jxl'))) if _p else None
shot=J+'/page/reader.png'
saved=100*(1-rep['after']/rep['before'])
head=f"Inkreel can now make a copy of a book that is {saved:.1f}% smaller with nothing lost, and turn it back into the original files byte for byte. The new lines-plus-dots format failed its test and stops here."
timing=(f"Opening a page with the reader's own decoder (decode and scale to 1400 wide; 60 pages, three alternating runs, middle values): <b>{tx} ms</b> repacked against <b>{tj} ms</b> for the JPEG original, so {100*(tx/tj-1):.0f}% slower. The machine was running four other jobs (load about 17 on 4 cores), so both numbers are several times higher than on a quiet computer; the gap is what to read. The goal of no slower than JPEG is not met." if tj and tx else "Page-open timing not finished.")
pic=(f'<figure><img style="width:100%;border:1px solid var(--line)" src="{img("reader.png")}" alt="A repacked book open in the Inkreel reader"><figcaption>The repacked book open in the real Inkreel reader (driven by the app\'s autopilot).</figcaption></figure>' if os.path.exists(shot) else '<p>Screenshot of the repacked book in the reader: not finished.</p>')
tests=open(J+'/tests.txt').read().strip() if os.path.exists(J+'/tests.txt') else 'Tests: not finished.'
fb=f"""<div class=big><div><b>{saved:.1f}%</b><span>smaller, nothing lost<br>({rep['before']/1e6:.1f} MB &rarr; {rep['after']/1e6:.1f} MB)</span></div><div><b>{rep['repacked']}/{rep['pages']}</b><span>pages converted,<br>each checked byte for byte</span></div><div><b>{rep['restore_identical']}/{rep['pages']}</b><span>pages identical<br>after the way back</span></div></div>
<p>Measured on the real book: all {rep['pages']} JPEG pages of <i>Give My Regards to Black Jack</i> volume 1 (Japanese, 1414&times;2000), as one CBZ. Packing took {rep['pack_s']:.0f} s and the way back {rep['restore_s']:.0f} s on the busy machine. The original file's checksum was the same before and after.</p>
<p>{timing}</p>{pic}<p>{tests}</p>"""
html=f"""<!doctype html><html lang=en><meta charset=utf-8><meta name=viewport content="width=device-width,initial-scale=1"><title>Job 7: a smaller comic format</title>
<style>:root{{--bg:#fff;--fg:#0c0c0e;--mut:#5b5b66;--line:#e4e4ea;--red:#c4161f}}@media(prefers-color-scheme:dark){{:root{{--bg:#0c0c0e;--fg:#f4f4f6;--mut:#a0a0ab;--line:#2a2a31}}}}
*{{box-sizing:border-box}}body{{margin:0;background:var(--bg);color:var(--fg);font:16px/1.55 Inter,system-ui,-apple-system,Segoe UI,sans-serif}}main{{max-width:860px;margin:0 auto;padding:28px 18px 60px}}
h1{{font-size:clamp(22px,4.6vw,34px);line-height:1.2;margin:.2em 0 .6em}}h2{{margin:2em 0 .5em;font-size:21px;border-top:2px solid var(--fg);padding-top:.7em}}.tag{{color:var(--red);font-weight:700;letter-spacing:.06em;text-transform:uppercase;font-size:13px}}
.big{{display:grid;grid-template-columns:repeat(auto-fit,minmax(150px,1fr));gap:14px;margin:1em 0}}.big div{{border:1px solid var(--line);border-radius:10px;padding:14px}}.big b{{display:block;font-size:40px;line-height:1.1;color:var(--red)}}.big span{{color:var(--mut);font-size:14px}}
.tw{{overflow-x:auto}}table{{border-collapse:collapse;width:100%;font-size:14px;font-variant-numeric:tabular-nums}}td,th{{padding:5px 8px;border-bottom:1px solid var(--line);text-align:right;white-space:nowrap}}th{{color:var(--mut);font-weight:600}}
.pics{{display:grid;grid-template-columns:repeat(auto-fit,minmax(220px,1fr));gap:12px}}.pics img{{width:100%;image-rendering:pixelated;border:1px solid var(--line)}}figure{{margin:0}}figcaption{{font-size:13px;color:var(--mut)}}
pre{{background:rgba(127,127,127,.12);padding:12px;border-radius:8px;overflow-x:auto;font-size:13px}}li{{margin:.3em 0}}</style><main>
<div class=tag>Job 7 &middot; comic format &middot; 23 December 2026</div><h1>{head}</h1>
<h2>Smaller copies, nothing lost</h2>{fb}
<h2>The new format failed its test</h2>
<p><b>Lines plus dot recipe did not pass: its files are {100*(1/ratio['AVIF']-1):.0f}% bigger than AVIF at the same quality, where they had to be 1.5 times smaller. It stops here unless you say otherwise.</b></p>
<div class=big><div><b>{ratio['AVIF']:.2f}&times;</b><span>size of AVIF &divide; size of lines-plus-dots, same quality. Needed: 1.5</span></div><div><b>{oracle:.2f}&times;</b><span>the most this design could ever reach on these pages (dots stored for free)</span></div><div><b>{tone:.0f}%</b><span>of a page is dot tone on average; the rest is pen lines and hatching</span></div></div>
<p>{n} pages of volume 1 that were never used while building the coder (every 7th page from page 40). The coder finds each dot pattern's spacing and angle, stores them with a coarse map of dot strength, takes the dots out and stores what is left as AVIF. The decoder puts the dots back. Its output was then matched in quality (same SSIM score against the original page, average {summary['ssim']:.4f}) by each ordinary format, and the file sizes compared.</p>
<div class=tw><table><tr><th>Format at equal quality</th><th>KB per page</th><th>times the lines-plus-dots size</th></tr>
<tr><td>Lines plus dot recipe (recipe part {summary['recipe_kb']:.1f} KB)</td><td>{summary['ldr_kb']:.0f}</td><td>1.00</td></tr>
<tr><td>AVIF</td><td>{summary['avg']['AVIF']:.0f}</td><td>{ratio['AVIF']:.2f}</td></tr><tr><td>JPEG XL</td><td>{summary['avg']['JXL']:.0f}</td><td>{ratio['JXL']:.2f}</td></tr><tr><td>WebP</td><td>{summary['avg']['WEBP']:.0f}</td><td>{ratio['WEBP']:.2f}</td></tr><tr><td>JPEG</td><td>{summary['avg']['JPEG']:.0f}</td><td>{ratio['JPEG']:.2f}</td></tr>
<tr><td>The files as published (JPEG, top quality)</td><td>{summary['src_kb']:.0f}</td><td>{summary['src_kb']/summary['ldr_kb']:.2f}</td></tr></table></div>
<p>Per page, AVIF &divide; lines-plus-dots ranged from {min(pp):.2f} to {max(pp):.2f}. Nothing drawn was added or lost: what the dot recipe can't explain stays in the picture layer, so the format can't invent or drop a line; it just doesn't save space.</p>
<h2>Why it failed, in pictures</h2>
<div class=pics><figure><img src="{img('c60_orig.png')}" alt=""><figcaption>Original, 2&times; zoom. The dots are 2.5 pixels apart: already at the limit of what the pixels can hold.</figcaption></figure><figure><img src="{img('c60_flat.png')}" alt=""><figcaption>Dots taken out by the recipe. Smooth sky, but the hatching and photo texture that cost the most are still there.</figcaption></figure><figure><img src="{img('c60_ldr.png')}" alt=""><figcaption>Decoded: dots put back from the recipe.</figcaption></figure></div>
<ul><li>These files are clean digital masters shrunk to 1414&times;2000, not rough scans. They have no skew, blur or paper noise, so this was the easy case for finding dots, and it still failed. Rough scans would do worse.</li>
<li>Shrinking the master turned crisp dots into grey patterns 2.5 pixels apart. A dot recipe can describe them, but AVIF already stores such regular patterns cheaply.</li>
<li>Only about {tone:.0f}% of a page is dot tone. Even with dots stored for free the file is at most {oracle:.2f} times smaller than AVIF. The 1.5 goal can't be reached by this design on this title, whatever the tuning.</li>
<li>The earlier 1.6-3.2&times; came from made-up pages drawn at 16 times the pixels. It does not carry over to real files of this size. It might to 1200-dpi publisher masters, which nobody has given us.</li></ul>
<div class=tw><table><tr><th>page</th><th>tone</th><th>lines+dots KB</th><th>AVIF</th><th>JPEG XL</th><th>WebP</th><th>JPEG</th><th>AVIF&divide;ours</th><th>ceiling</th></tr>{trs}</table></div>
<h2>Try it</h2><pre>git switch big-bets/job-07
sudo apt install libjxl-tools        # packing only; reading and the way back need nothing
cargo build --release -p inkreel
target/release/inkreel repack  book.cbz book.small.cbz    # new file; book.cbz is only read
target/release/inkreel restore book.small.cbz book.back.cbz  # original JPEG bytes again
# open book.small.cbz in Inkreel like any other book
# the failed format, for the record: python3 dev/ldr-trial/ldr.py enc page.jpg page.ldr 60</pre>
<h2>Not done</h2><ul><li>No button in the app yet: repacking is a command, not a background job on chosen books.</li><li>CBZ only. Folders of pictures, CBR and CB7 are not repacked.</li><li>Packing calls the cjxl program from the system. The plan to make it an optional download checked by SHA-256, like PDFium, is written down in docs/adr/0008-lossless-jpeg-xl-repacking.md and not built.</li><li>The equal-quality score for the failed format is SSIM on 12 held-out pages of one title. No blind viewing was done.</li></ul>
<h2>Needs the owner</h2><ul><li>Decide: stop the lines-plus-dots format here (my recommendation), or find 600-1200 dpi masters from a publisher to test the one case where it could still win.</li><li>Say whether cjxl may be an optional download (BSD-3-Clause, about 5 MB) or must be built into Inkreel.</li></ul></main></html>"""
open(J+'/page/index.html','w').write(html); print(len(html))
