"""Check every proposed directed pair, verify native round-trip, then publish the wave."""
import math
import random
from collections import Counter, defaultdict
from common import *
from cumulative import earlier,cumulative,import_twice

def edge_key(e):
    return tuple(e[k] for k in ("source_key","source_scope","target_key","target_scope"))

def concept_scope(profile,scope):
    parts = profile["parts"]
    selected = [p for p in parts if p["scope"]==scope]
    if not selected:
        selected = [p for p in parts if scope=="整题" or p["scope"].startswith(scope+"·")]
    if not selected:
        raise ValueError(f"Cannot resolve {profile['source_key']} {scope}")
    return all(p["goal"] in ("definition","recall_properties") for p in selected)

def judged(w,profiles):
    edges = {}
    violations = []
    cand = read(w/"candidates.json")
    docs = {d["source_key"]:d for d in cand["documents"]}
    for file in read(w/"edges/shards_index.json"):
        packet = read(w/"edges/shards"/file)
        mapping = packet["documents"]
        expected = {(mapping[str(s["id"])]["source_key"],mapping[str(c["id"])]["source_key"])
                    for s in packet["sources"] for c in s["candidates"]}
        entries = read(w/"edges/outputs"/file)["entries"]
        assert {(e["source_key"],e["target_key"]) for e in entries}==expected,file
        for e in entries:
            k = edge_key(e)
            source,ss,target,ts = k
            assert source!=target and k not in edges,k
            for prefix,key in (("source",source),("target",target)):
                e[prefix+"_digest"] = docs[key]["content_digest"]
                e[prefix+"_asset_hashes"] = docs[key]["asset_hashes"]
            if e["tier"] in ("equivalent","variant") and concept_scope(profiles[source],ss)!=concept_scope(profiles[target],ts):
                violations.append(k)
            edges[k] = e
    write(w/"concept_firewall.json",dict(checked=len(edges),violations=len(violations),pairs=violations))
    if violations:
        raise ValueError(f"{len(violations)} concept firewall violations; see concept_firewall.json")
    return list(edges.values()),docs

def audit(w,seed,entries,edges,docs):
    rng = random.Random(seed)
    items = {r["source_key"]:r for f in read(w/"classify/shards_index.json")
             for r in read(w/"classify/shards"/f)["items"]}
    profiles = {e["source_key"]:e for e in entries}
    strata = defaultdict(list)
    for k,r in items.items():
        strata[(r["chapter"],r["lesson"],profiles[k]["domain"])].append(k)
    picks = set()
    for members in strata.values():
        picks.update(rng.sample(sorted(members),math.ceil(len(members)*0.12)))
    picks.update(k for k,e in profiles.items() if e["status"]=="needs_review")
    fig = {k for k,r in items.items() if r["tikz_png"]}
    write(w/"audit/sample_answers_tikz.json",dict(seed=seed,population=len(items),tikz_count=len(fig),
          items=[{**items[k],"status":profiles[k]["status"],"reasons":profiles[k]["reasons"]} for k in sorted(picks|fig)]))
    buckets = defaultdict(list)
    for e in edges:
        buckets[(e["tier"],e["target_key"] not in items)].append(e)
    sample = []
    for group in buckets.values():
        sample.extend(rng.sample(group,min(8,len(group))))
    keys = {k for e in sample for k in (e["source_key"],e["target_key"])}
    write(w/"audit/sample_classify_edges.json",dict(seed=seed,tier_counts=dict(Counter(e["tier"] for e in edges)),
          classifications=[dict(source=items[k],profile=profiles[k]) for k in sorted(picks)],
          edges=sample,documents={k:docs[k] for k in sorted(keys)}))

def main():
    ap = cli()
    ap.add_argument("--seed",type=int,default=20261207)
    args = ap.parse_args()
    w = wave(args.wave)
    with lock(WORK/".merge.lock"):
        earlier(w.name)
        sc = cumulative(w,"sidecar")
        assert sc==read(w/"pending_sidecar.json")
        profiles = {e["source_key"]:e for e in sc["entries"]}
        new,docs = judged(w,profiles)
        write(w/"edges.json",payload(new,edges=True))
        combined = cumulative(w,"edges")
        expected = {edge_key(e):e for e in combined["entries"]}
        assert len(expected)==len(combined["entries"])
        target = w/"pending_edges.json"
        write(target,combined)
        checkpoint(WS)
        report = {"validate":native("edges-validate",WS,"--sidecar",target)}
        report["imports"] = import_twice(WS,"edges-import",target)
        actual = native_file("edges-export",WS,w/"edges_roundtrip.json")["entries"]
        assert len(actual)==len(expected) and {edge_key(e):e for e in actual}==expected, "Cumulative round-trip differs"
        audit(w,args.seed,read(w/"sidecar.json")["entries"],new,docs)
        # Publish only after verification. Re-execution repairs an interrupted two-file publish.
        write(MERGED/"v2_merged_sidecar.json",sc)
        write(MERGED/"v2_merged_edges.json",combined)
        write(w/"audit/commit.json",dict(wave=w.name,profiles=len(profiles),edges=len(actual),validation=report))
if __name__=="__main__":
    main()
