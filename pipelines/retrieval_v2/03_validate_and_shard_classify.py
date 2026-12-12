from answers import collect, answer_sidecar
from common import *
from scopes import native_original_scopes

def main():
    ap = cli()
    ap.add_argument("--shards",type=int,default=4)
    args = ap.parse_args()
    w = wave(args.wave)
    raw, figs, _ = collect(w)
    ready = w/"answers_ready.json"
    if figs or ready.exists():
        saved = read(ready)
        assert saved["batch_outputs"]=={b["batch_id"]:digest(w/"batches"/b["batch_id"]/"output.json") for b in read(w/"batches/manifest.json")}, "Rerun 02c after batch changes"
        answers = saved["answers"]
    else:
        answers = raw
    assert [a["qid"] for a in answers]==[a["qid"] for a in raw]
    exp = exported()
    path = w/"answers_validate_input.json"
    write(path,answer_sidecar(answers,exp))
    try:
        report = native("validate",RO,"--sidecar",path)
    except ValueError as exc:
        write(w/"validate_answers_report.json",{"valid":False,"error":str(exc)})
        raise
    write(w/"validate_answers_report.json",report)
    enriched = []
    for a in answers:
        e = exp[a["qid"]]
        png = w/"tikz/png"/f"q{a['qid']}.png"
        enriched.append({**a,**{k:e[k] for k in (*BINDINGS,"pages","source_semantic_text")},
                         "required_scopes_hint":native_original_scopes(e),
                         "approved_images":[str(RO/"assets"/Path(k).name) for k in e["asset_hashes"]],
                         "tikz_png":str(png) if png.is_file() else None})
    (w/"classify/outputs").mkdir(parents=True,exist_ok=True)
    for i,part in enumerate(shards(enriched,args.shards),1):
        write(w/f"classify/shards/shard_{i}.json",dict(shard=i,count=len(part),items=part))
    write(w/"classify/shards_index.json",[f"shard_{i+1}.json" for i in range(args.shards)])
if __name__=="__main__":
    main()
