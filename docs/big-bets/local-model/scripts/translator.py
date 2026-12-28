#!/usr/bin/env python3
"""Local translator plug-in for job 1's helper (inkreel_translate.py --backend local --translator "<this>").
One JSON request per line on stdin, one JSON reply per line on stdout (format 1, see the helper's LocalTranslator):
  request {"names":{ja:en},"terms":{ja:en},"sfx":{ja:en},"context":[{"ja","en"}],"page":int,"lines":[{"id","kind","ja"}], optional "titles":{English name:"Mr."|"Ms."|"Dr."}}
  reply   {"lines":{"<id>":"<English>"}}      ("=" = leave the place as drawn)
Model: CAT-Translate (MIT) GGUF through llama.cpp, tokenised with the model's own SentencePiece file (the GGUF's built-in
tokenizer splits text wrongly). Names are written into the Japanese before translation and honorifics tidied afterwards.
Nothing leaves the computer.   usage: translator.py [--gguf F] [--spm tokenizer.model] [--threads 2] [--titles data/series_memory.json]"""
import argparse,json,os,sys
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__))); import catlib
ap=argparse.ArgumentParser(); ap.add_argument('--gguf'); ap.add_argument('--spm'); ap.add_argument('--threads',type=int,default=2)
ap.add_argument('--titles',help='JSON file with {"titles": {English name: "Mr."|"Ms."|"Dr."}}, used when the request carries none (job 1 memory has no such field yet)'); a=ap.parse_args()
TITLES=json.load(open(a.titles)).get('titles',{}) if a.titles else {}
c=catlib.Cat(a.gguf,a.spm,a.threads)
for line in sys.stdin:
    if not line.strip(): continue
    q=json.loads(line); names=q.get('names',{}); titles=q.get('titles') or TITLES; terms=q.get('terms',{}); sfx=q.get('sfx',{}); out={}
    for l in q.get('lines',[]):
        ja=l.get('ja','')
        if l.get('kind')=='sfx': out[str(l['id'])]=sfx.get(ja,'=').split('|')[0]; continue
        if not ja.strip(): out[str(l['id'])]='='; continue
        en=catlib.post(c.raw(catlib.pre(ja,names,titles,terms)).split('\n')[0],names,titles)
        out[str(l['id'])]=en or '='
    sys.stdout.write(json.dumps({"lines":out},ensure_ascii=False)+'\n'); sys.stdout.flush()
