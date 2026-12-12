import re
from common import *
from cumulative import earlier,cumulative,import_twice
from scopes import collapse_parts_to_whole

def align(ent, hints):
    parts = ent["parts"]
    if not parts:
        return
    if hints==["整题"] and any(p["scope"]!="整题" for p in parts):
        ent["parts"] = [collapse_parts_to_whole(parts)]
        return
    allowed = {"整题",*hints,*(s.split("·")[0] for s in hints)}
    for p in parts:
        label = re.fullmatch(r"(?:第)?[（(](\d+)[）)](?:问)?(·[①②③④⑤⑥⑦⑧⑨⑩])?",p["scope"])
        if label:
            p["scope"] = f"第（{label[1]}）问"+(label[2] or "")
        if p["scope"] not in allowed:
            raise ValueError(f"{ent['source_key']} unknown scope {p['scope']}")

def main():
    ap = cli()
    ap.add_argument("--edge-shards",type=int,default=4)
    args = ap.parse_args()
    w = wave(args.wave)
    with lock(WORK/".merge.lock"):
        earlier(w.name)
        entries = []
        ids = {}
        for file in read(w/"classify/shards_index.json"):
            rows = read(w/"classify/shards"/file)["items"]
            by_key = {r["source_key"]:r for r in rows}
            results = read(w/"classify/outputs"/file)["entries"]
            assert len(results)==len(rows) and {e["source_key"] for e in results}==set(by_key)
            for ent in results:
                row = by_key[ent["source_key"]]
                for k in BINDINGS:
                    ent[k] = row[k]
                ent.update(binding_mode="content", semantic_version=2,quality_version=1)
                ent.setdefault("profile_revision",1)
                assert ent["solution_draft"]["html"]==row["answer_html"],row["qid"]
                align(ent,row["required_scopes_hint"])
                entries.append(ent)
                ids[ent["source_key"]] = row["qid"]
        assert len(ids)==len(entries)==WAVES[w.name]
        path = w/"sidecar.json"
        write(path,payload(entries))
        reports = {"wave_validate":native("validate",RO,"--sidecar",path)}
        merged = cumulative(w,"sidecar")
        assert len({e["source_key"] for e in merged["entries"]})==len(merged["entries"])
        cumulative_path = w/"pending_sidecar.json"
        write(cumulative_path,merged)
        reports["cumulative_validate"] = native("validate",RO,"--sidecar",cumulative_path)
        reports["imports"] = import_twice(WS,"import",cumulative_path)
        usable = [ids[e["source_key"]] for e in entries if e["status"]=="usable"]
        cand_path = w/"candidates.json"
        if usable:
            cand = native_file("candidates",WS,cand_path,"--top-k","12","--ids",",".join(map(str,usable)))
        else:
            cand = {"sources":[],"documents":[]}
            write(cand_path,cand)
        assert {s["id"] for s in cand["sources"]}==set(usable)
        docs = {d["id"]:d for d in cand["documents"]}
        profiles = {e["source_key"]:e for e in merged["entries"]}
        with closing(sqlite3.connect(f"file:{(RO/'bank.sqlite3').as_posix()}?mode=ro", uri=True)) as db:
            for qid,doc in docs.items():
                question = json.loads(db.execute("select payload from questions where id=?",(qid,)).fetchone()[0])
                doc["pages"] = question["pages"]
                doc["solution_draft"] = profiles[doc["source_key"]]["solution_draft"]
        write(cand_path,cand)
        (w/"edges/outputs").mkdir(parents=True,exist_ok=True)
        for i,part in enumerate(shards(cand["sources"],args.edge_shards),1):
            needed = {s["id"] for s in part}|{c["id"] for s in part for c in s["candidates"]}
            write(w/f"edges/shards/edge_shard_{i}.json",dict(shard=i,sources=part,
                  pair_count=sum(len(s["candidates"]) for s in part),documents={k:docs[k] for k in sorted(needed)}))
        write(w/"edges/shards_index.json",[f"edge_shard_{i+1}.json" for i in range(args.edge_shards)])
        write(w/"classify_validation.json",reports)
if __name__=="__main__":
    main()
