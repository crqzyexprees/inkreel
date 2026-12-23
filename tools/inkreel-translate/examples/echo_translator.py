#!/usr/bin/env python3
"""The smallest possible local translator, to show the plug-in contract (it does not translate):
one JSON request per line on stdin, one JSON reply per line on stdout. A real one loads its model once, here."""
import json, sys
for line in sys.stdin:
    req = json.loads(line)
    names = req["names"]
    out = {}
    for l in req["lines"]:
        hit = [en.split("|")[0] for ja, en in names.items() if ja in l["ja"]]
        out[str(l["id"])] = req["sfx"].get(l["ja"], "") if l["kind"] == "sfx" else ("[" + ", ".join(hit) + "]" if hit else "...")
    print(json.dumps({"lines": out}, ensure_ascii=False), flush=True)
