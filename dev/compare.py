"""Compare two .tachibk backups: what survives a round trip.

Usage: python3 -I compare.py <original> <roundtripped>
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from tachibk import load  # noqa: E402


def key(m):
    return (m["source"], m["url"])


def main(a_path, b_path):
    a, b = load(a_path), load(b_path)
    print("top-level fields  original:", a["_topFields"], " roundtrip:", b["_topFields"])
    print("extension repos   original:", a["extensionRepos"], " roundtrip:", b["extensionRepos"])
    print("sources           original:", len(a["sources"]), " roundtrip:", len(b["sources"]))

    acat = {c["name"]: c for c in a["categories"]}
    bcat = {c["name"]: c for c in b["categories"]}
    print("categories        original:", sorted(acat), " roundtrip:", sorted(bcat))
    # category indices in manga refer to `order`
    a_ord = {c["order"]: c["name"] for c in a["categories"]}
    b_ord = {c["order"]: c["name"] for c in b["categories"]}

    am = {key(m): m for m in a["manga"]}
    bm = {key(m): m for m in b["manga"]}
    a_lib = {k for k, m in am.items() if m["favorite"]}
    b_lib = {k for k, m in bm.items() if m["favorite"]}
    print(f"manga             original: {len(am)} ({len(a_lib)} in library)  roundtrip: {len(bm)} ({len(b_lib)} in library)")
    missing = set(am) - set(bm)
    print(f"  missing after roundtrip: {len(missing)}  (in library: {len(missing & a_lib)})")
    for k in sorted(missing & a_lib)[:10]:
        print("    LIB MISSING:", am[k]["title"])
    print(f"  library entries lost: {len(a_lib - b_lib)}  gained: {len(b_lib - a_lib)}")

    stats = dict(ch_missing=0, read_lost=0, read_gained=0, page_diff=0, bookmark_diff=0,
                 cat_diff=0, hist_missing=0, hist_time_diff=0, hist_dur_diff=0, track_diff=0)
    examples = {}
    for k in set(am) & set(bm):
        x, y = am[k], bm[k]
        xc = {c["url"]: c for c in x["chapters"]}
        yc = {c["url"]: c for c in y["chapters"]}
        for u, c in xc.items():
            d = yc.get(u)
            if d is None:
                stats["ch_missing"] += 1
                examples.setdefault("ch_missing", (x["title"], c["name"]))
                continue
            if c["read"] and not d["read"]:
                stats["read_lost"] += 1
            if d["read"] and not c["read"]:
                stats["read_gained"] += 1
            if c["lastPageRead"] != d["lastPageRead"] and not c["read"]:
                stats["page_diff"] += 1
                examples.setdefault("page_diff", (x["title"], c["name"], c["lastPageRead"], d["lastPageRead"]))
            if c["bookmark"] != d["bookmark"]:
                stats["bookmark_diff"] += 1
        if x["favorite"]:
            xn = sorted(a_ord.get(i, f"?{i}") for i in x["categories"])
            yn = sorted(b_ord.get(i, f"?{i}") for i in y["categories"])
            if xn != yn:
                stats["cat_diff"] += 1
                examples.setdefault("cat_diff", (x["title"], xn, yn))
        xh = {h["url"]: h for h in x["history"]}
        yh = {h["url"]: h for h in y["history"]}
        for u, h in xh.items():
            g = yh.get(u)
            if g is None:
                stats["hist_missing"] += 1
                examples.setdefault("hist_missing", (x["title"], u))
            else:
                if abs(h["lastRead"] - g["lastRead"]) > 1000:
                    stats["hist_time_diff"] += 1
                    examples.setdefault("hist_time_diff", (x["title"], h["lastRead"], g["lastRead"]))
                if h["readDuration"] != g["readDuration"]:
                    stats["hist_dur_diff"] += 1
                    examples.setdefault("hist_dur_diff", (x["title"], h["readDuration"], g["readDuration"]))
        if len(x["tracking"]) != len(y["tracking"]):
            stats["track_diff"] += 1

    total_ch = sum(len(m["chapters"]) for m in a["manga"])
    total_read = sum(c["read"] for m in a["manga"] for c in m["chapters"])
    total_hist = sum(len(m["history"]) for m in a["manga"])
    print(f"chapters: {total_ch} total, {total_read} read, {total_hist} history entries in original")
    for s, n in stats.items():
        print(f"  {s:15s} {n}")
    for s, e in examples.items():
        print(f"  e.g. {s}: {e}")


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
