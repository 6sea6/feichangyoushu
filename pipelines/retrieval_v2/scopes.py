"""Mirror practice_matching::original_scopes and retrieval::scopes nested labels."""
import re
from html.parser import HTMLParser

SKIP = set("script style annotation annotation-xml iframe object embed".split())
BLOCK = set("p div section article li tr h1 h2 h3 h4 blockquote br".split())
VOID = set("img br hr input meta link source wbr".split())

class Prose(HTMLParser):
    def __init__(self, nested=False):
        super().__init__()
        self.hidden = []
        self.parts = []
        self.nested = nested

    def handle_starttag(self,tag,attrs):
        skip = SKIP | ({"math"} if self.nested else {"math","svg","sup","sub"})
        if self.hidden or tag in skip:
            if tag not in VOID:
                self.hidden.append(tag)
        elif tag in BLOCK:
            self.parts.append("\n" if self.nested else " ")

    def handle_endtag(self,tag):
        if tag in self.hidden:
            off = len(self.hidden)-self.hidden[::-1].index(tag)-1
            del self.hidden[off:]

    def handle_data(self,s):
        if not self.hidden:
            self.parts.append(s)

def prose(html,nested=False):
    p = Prose(nested)
    p.feed(html)
    p.close()
    return "".join(p.parts)

def native_original_scopes(e):
    html = " ".join(pg["html"] for pg in e.get("pages",[]) if pg["html"].strip())
    stem = e.get("stem_html") or ""
    txt = prose(html or stem)
    if not txt.strip() and not stem.strip():
        txt = e.get("plain_text") or ""
    parents = []
    for m in re.finditer(r"[（(]\s*([1-9][0-9]?)\s*[)）]",txt):
        pre,post = txt[:m.start()],txt[m.end():]
        if pre[-1:].isascii() and pre[-1:].isalnum():
            continue
        if pre.rstrip().endswith(("第","由","根据","利用","结合","按","照","如","见")) or post.lstrip().startswith(("问","的结论","中","所得")):
            continue
        if int(m[1])==len(parents)+1:
            parents.append(f"第（{m[1]}）问")
    if not parents:
        return ["整题"]
    children = {p:[] for p in parents}
    parent = None
    ntxt = prose(html or stem,True)
    for m in re.finditer(r"[（(]([0-9]{1,2})[）)]|[①②③④⑤⑥⑦⑧⑨⑩]",ntxt):
        pre,post = ntxt[:m.start()],ntxt[m.end():]
        if m[1]:
            if (pre[-1:].isascii() and pre[-1:].isalnum()) or pre.rstrip().endswith(("第","由","根据","利用","结合","按","照","如","见")) or post.lstrip().startswith(("问","的结论","中","所得")):
                continue
            cand = f"第（{m[1]}）问"
            if cand in children:
                parent = cand
        elif parent in children:
            # Skip figure captions like 图① / 图② or standalone figure index labels on their own line
            rest_line = post.split("\n", 1)[0].strip()
            if pre.rstrip().endswith("图") or not rest_line or re.match(r"^[（(]\s*[1-9]", rest_line):
                continue
            child = f"{parent}·{m[0]}"
            if child not in children[parent]:
                children[parent].append(child)
    return [s for p in parents for s in children[p] or [p]]

from collections import Counter

def collapse_parts_to_whole(parts: list[dict]) -> dict:
    # Choose primary model_id by frequency (preferring non-composite_unassigned)
    m_counts = Counter(p["model_id"] for p in parts if p.get("model_id"))
    non_comp = [(m, c) for m, c in m_counts.most_common() if m != "composite_unassigned"]
    primary_model = non_comp[0][0] if non_comp else parts[0]["model_id"]

    # Collect distinct secondary models (from other parts' model_id and secondary_models), max 2
    sec: list[str] = []
    for p in parts:
        for cand in [p.get("model_id"), *(p.get("secondary_models") or [])]:
            if cand and cand != primary_model and cand != "composite_unassigned" and cand not in sec:
                sec.append(cand)
                if len(sec) >= 2:
                    break
        if len(sec) >= 2:
            break

    # Choose primary goal by frequency
    g_counts = Counter(p["goal"] for p in parts if p.get("goal") and p["goal"] != "unknown")
    primary_goal = g_counts.most_common(1)[0][0] if g_counts else parts[0]["goal"]

    anchors: list[str] = []
    intents: list[str] = []
    for p in parts:
        for a in p.get("anchors") or []:
            if a not in anchors:
                anchors.append(a)
        for t in p.get("taxonomy_intents") or []:
            if t not in intents:
                intents.append(t)

    # Deduplicate and combine summaries cleanly (<= 380 chars)
    uniq_sums: list[str] = []
    for p in parts:
        sm = (p.get("solution_summary") or "").strip()
        if sm and sm not in uniq_sums:
            uniq_sums.append(sm)
    if len(uniq_sums) == 1:
        merged_sum = uniq_sums[0]
    else:
        labeled = []
        for p in parts:
            sm = (p.get("solution_summary") or "").strip().rstrip("。.")
            sc = p["scope"].replace("第（", "（").replace("）问", "）")
            if sm:
                labeled.append(f"{sc}{sm}")
        merged_sum = "；".join(labeled) + "。"
        if len(merged_sum) > 380:
            merged_sum = "；".join(s.rstrip("。.") for s in uniq_sums) + "。"
        if len(merged_sum) > 380:
            merged_sum = merged_sum[:377].rstrip("；，、") + "。"

    return {
        "scope": "整题",
        "goal": primary_goal,
        "model_id": primary_model,
        "secondary_models": sec,
        "solution_summary": merged_sum,
        "anchors": anchors,
        "taxonomy_intents": intents,
    }


