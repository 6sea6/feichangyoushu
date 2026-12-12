"""Read exact batch outputs and identify every local illustration assignment."""
from common import *
import re

MARK = re.compile(r"<!--\s*TIKZ\s*:[^>]*?-->",re.I)
SVG_BLOCK = re.compile(r"<svg\b[^>]*?/\s*>|<svg\b[^>]*>.*?</svg\s*>",re.I|re.S)
SVG_START = re.compile(r"<svg\b",re.I)

def entries_for(batch, data):
    expected = {q["qid"]:q for q in batch["questions"]}
    rows = data["answers"]
    by_id = {int(a["qid"]):a for a in rows}
    if len(by_id)!=len(rows) or by_id.keys()!=expected.keys():
        raise ValueError(f"{batch['batch_id']} missing, duplicate or unexpected qid")
    specs = {}
    for spec in data.get("figure_specs",[]):
        qid = int(spec["qid"])
        if qid not in expected or qid in specs:
            raise ValueError(f"Unknown or duplicate figure specification {qid}")
        specs[qid] = spec
    answers,figures = [],[]
    for qid,q in expected.items():
        a = by_id[qid]
        if a["source_key"]!=q["source_key"] or not a["answer_html"].strip():
            raise ValueError(f"Invalid answer identity or empty HTML Q{qid}")
        answers.append({**q,"answer_html":a["answer_html"]})
        reasons = []
        if MARK.search(a["answer_html"]):
            reasons.append("placeholder")
        if SVG_START.search(a["answer_html"]):
            reasons.append("handwritten_svg")
        if qid in specs:
            reasons.append("figure_spec")
        if q["need_draw"] and not reasons:
            reasons.append("required_figure_omitted")
        if reasons:
            figures.append(dict(qid=qid,stem=f"q{qid}",batch_id=batch["batch_id"],reasons=reasons,
                                figure_specs=[specs[qid]] if qid in specs else []))
    return answers,figures

def collect(w, complete=True):
    answers, figures, reports = [],[],{}
    for batch in read(w/"batches/manifest.json"):
        bid = batch["batch_id"]
        p = w/"batches"/bid/"output.json"
        if not complete and not p.exists():
            reports[bid] = {"status":"pending"}
            continue
        data = read(p)
        rows,needed = entries_for(batch,data)
        answers.extend(rows)
        figures.extend(needed)
        reports[bid] = data.get("_mcp_meta",{}).get("native_validate",{})
        reports[bid]["handwritten_svg_qids"] = [f["qid"] for f in needed if "handwritten_svg" in f["reasons"]]
    return answers,figures,reports

def answer_sidecar(rows,exp):
    entries = []
    for a in rows:
        e = exp[a["qid"]]
        entries.append(dict(source_key=e["source_key"],**{k:e[k] for k in BINDINGS},
                      binding_mode="content",profile_revision=7,status="needs_review",domain=a["domain"],
                      reasons=["neon_batch_check"],curriculum_nodes=[],parts=[],
                      solution_draft=dict(html=a["answer_html"],origin="no_reference_solve",verification="self_checked"),
                      provenance="gemini-web MCP gemini-neon-task batch validation"))
    return payload(entries)
