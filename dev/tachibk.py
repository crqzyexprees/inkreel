"""Minimal schema-less decoder for Mihon .tachibk backups (gzip + protobuf).

Usage: python3 -I tachibk.py summary <file>
       python3 -I tachibk.py json <file> <out.json>   (normalized dump for diffing)
"""
import gzip
import json
import struct
import sys
from collections import Counter, defaultdict


def varint(buf, i):
    shift = result = 0
    while True:
        b = buf[i]
        i += 1
        result |= (b & 0x7F) << shift
        if not b & 0x80:
            return result, i
        shift += 7


def fields(buf):
    """Yield (field_number, wire_type, value) for one message."""
    i, n = 0, len(buf)
    while i < n:
        key, i = varint(buf, i)
        fn, wt = key >> 3, key & 7
        if wt == 0:
            v, i = varint(buf, i)
        elif wt == 1:
            v = buf[i:i + 8]; i += 8
        elif wt == 2:
            ln, i = varint(buf, i)
            v = buf[i:i + ln]; i += ln
        elif wt == 5:
            v = buf[i:i + 4]; i += 4
        else:
            raise ValueError(f"bad wire type {wt} at {i}")
        yield fn, wt, v


def group(buf):
    d = defaultdict(list)
    for fn, wt, v in fields(buf):
        d[fn].append((wt, v))
    return d


def s(v):
    return v.decode("utf-8", "replace")


def f32(v):
    return struct.unpack("<f", v)[0]


def signed64(v):
    return v - (1 << 64) if v >= 1 << 63 else v


def one(d, fn, conv=lambda wt, v: v, default=None):
    return conv(*d[fn][0]) if fn in d else default


def packed_ints(entries):
    out = []
    for wt, v in entries:
        if wt == 0:
            out.append(v)
        else:  # packed
            i = 0
            while i < len(v):
                x, i = varint(v, i)
                out.append(x)
    return out


def chapter(buf):
    d = group(buf)
    return {
        "url": one(d, 1, lambda wt, v: s(v), ""),
        "name": one(d, 2, lambda wt, v: s(v), ""),
        "read": bool(one(d, 4, default=0)),
        "bookmark": bool(one(d, 5, default=0)),
        "lastPageRead": one(d, 6, default=0),
        "chapterNumber": round(one(d, 9, lambda wt, v: f32(v), 0.0), 3),
    }


def history(buf):
    d = group(buf)
    return {
        "url": one(d, 1, lambda wt, v: s(v), ""),
        "lastRead": one(d, 2, default=0),
        "readDuration": one(d, 3, default=0),
    }


def tracking(buf):
    d = group(buf)
    return {
        "syncId": one(d, 1, default=0),
        "mediaId": one(d, 100, default=one(d, 3, default=0)),
        "title": one(d, 5, lambda wt, v: s(v), ""),
        "lastChapterRead": round(one(d, 6, lambda wt, v: f32(v), 0.0), 3),
        "score": round(one(d, 8, lambda wt, v: f32(v), 0.0), 3),
        "status": one(d, 9, default=0),
    }


def manga(buf):
    d = group(buf)
    return {
        "source": signed64(one(d, 1, default=0)),
        "url": one(d, 2, lambda wt, v: s(v), ""),
        "title": one(d, 3, lambda wt, v: s(v), ""),
        "favorite": bool(one(d, 100, default=1)),
        "categories": sorted(packed_ints(d.get(17, []))),
        "chapters": [chapter(v) for _, v in d.get(16, [])],
        "tracking": [tracking(v) for _, v in d.get(18, [])],
        "history": [history(v) for _, v in d.get(104, [])],
        "_fields": sorted(d.keys()),
    }


def category(buf):
    d = group(buf)
    return {"name": one(d, 1, lambda wt, v: s(v), ""), "order": one(d, 2, default=0)}


def source(buf):
    d = group(buf)
    return {"name": one(d, 1, lambda wt, v: s(v), ""), "sourceId": signed64(one(d, 2, default=0))}


def repo(buf):
    d = group(buf)
    return {"baseUrl": one(d, 1, lambda wt, v: s(v), ""), "name": one(d, 2, lambda wt, v: s(v), "")}


def load(path):
    raw = open(path, "rb").read()
    data = gzip.decompress(raw) if raw[:2] == b"\x1f\x8b" else raw
    top = group(data)
    return {
        "manga": [manga(v) for _, v in top.get(1, [])],
        "categories": [category(v) for _, v in top.get(2, [])],
        "sources": [source(v) for _, v in top.get(101, [])],
        "extensionRepos": [repo(v) for _, v in top.get(106, [])],
        "_topFields": {fn: len(vs) for fn, vs in sorted(top.items())},
    }


def summary(b):
    src_names = {x["sourceId"]: x["name"] for x in b["sources"]}
    m = b["manga"]
    lib = [x for x in m if x["favorite"]]
    chapters = sum(len(x["chapters"]) for x in m)
    read = sum(c["read"] for x in m for c in x["chapters"])
    print("Top-level fields (field#: count):", b["_topFields"])
    print(f"Manga entries: {len(m)}  (in library: {len(lib)})")
    print(f"Categories: {len(b['categories'])} -> {[c['name'] for c in sorted(b['categories'], key=lambda c: c['order'])]}")
    print(f"Chapters: {chapters}  read: {read}  bookmarked: {sum(c['bookmark'] for x in m for c in x['chapters'])}")
    print(f"History entries: {sum(len(x['history']) for x in m)}")
    print(f"Tracking entries: {sum(len(x['tracking']) for x in m)}  trackers(syncId): {dict(Counter(t['syncId'] for x in m for t in x['tracking']))}")
    print(f"Uncategorized library entries: {sum(1 for x in lib if not x['categories'])}")
    print("Sources (by library entries):")
    for sid, n in Counter(x["source"] for x in m).most_common():
        print(f"  {n:4d}  {src_names.get(sid, '?')}  [{sid}]")
    print("Extension repos:", b["extensionRepos"] or "(none in backup)")
    print("Manga field numbers seen:", sorted({f for x in m for f in x["_fields"]}))


if __name__ == "__main__":
    cmd, path = sys.argv[1], sys.argv[2]
    b = load(path)
    if cmd == "summary":
        summary(b)
    elif cmd == "json":
        for x in b["manga"]:
            x.pop("_fields")
        json.dump(b, open(sys.argv[3], "w"), indent=1, ensure_ascii=False)
