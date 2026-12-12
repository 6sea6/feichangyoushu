from answers import collect
from common import *

def main():
    ap = cli()
    ap.add_argument("--group-size",type=int,choices=(4,5),default=4)
    args = ap.parse_args()
    w = wave(args.wave)
    answers, needed, _ = collect(w)
    assert read(w/"tikz/needed_figures.json")==needed, "Refresh the figure inventory first"
    by_id = {a["qid"]:a for a in answers}
    exp = exported()
    if not needed:
        return
    low,high = (len(needed)+4)//5, len(needed)//4
    groups = (min(high,max(low,round(len(needed)/args.group_size))) if high>=low
              else (len(needed)+args.group_size-1)//args.group_size)
    for i,group in enumerate(shards(needed,groups),1):
        tasks = []
        for fig in group:
            qid = fig["qid"]
            a = by_id[qid]
            tasks.append({**fig, "pages":exp[qid]["pages"], "answer_html":a["answer_html"],
                          "source_key":a["source_key"],"approved_images":[str(RO/"assets"/Path(k).name) for k in exp[qid]["asset_hashes"]]})
        out = w/"tikz"/f"g{i}"/"tasks.json"
        if (out.parent/"rendered/compile-report.json").exists() and read(out)!=tasks:
            raise ValueError(f"Existing rendered group conflicts with updated tasks: {out}")
        write(out,tasks)
if __name__=="__main__":
    main()
