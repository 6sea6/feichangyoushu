"""Mirror unified Rust retrieval::scopes / quality.rs subquestion extraction rules."""
from collections import Counter
from html.parser import HTMLParser
import re

SKIP = set("script style annotation annotation-xml iframe object embed".split())
BLOCK = set("p div section article li tr h1 h2 h3 h4 blockquote br".split())
VOID = set("img br hr input meta link source wbr".split())
PROSE_SKIP_CLASSES = frozenset({"options", "choices", "option", "choice", "figure-caption"})

_EXERCISE_RE = re.compile(r"(?:仿照|模仿|尝试|应用|练习|请完成)[^。；\n]{0,80}[：:]")
_AFTER_STEPS_RE = re.compile(r"(?:根据|按照|由)上述")
_MARK_RE = re.compile(r"[（(]\s*([1-9][0-9]?)\s*[）)]|[①②③④⑤⑥⑦⑧⑨⑩]")
_FIG_REF_RE = re.compile(
    r"图(?:(?:[（(][1-9][0-9]?[)）]|[①②③④⑤⑥⑦⑧⑨⑩])[、和与或至到\-—～]?)*$"
)
_CHOICE_LIST_CUE_RE = re.compile(
    r"填序号|选填|选择正确的|下列[^。\n]{0,12}(?:结论|说法|命题)|正确的结论|其中正确的"
)
_REF_PREFIX_SUFFIXES = ("由", "根据", "利用", "结合", "第", "问", "见", "结论", "上述")
_COMPOUND_SHI_NOUNS = (
    "因式",
    "各式",
    "分式",
    "整式",
    "根式",
    "公式",
    "等式",
    "不等式",
    "代数式",
    "多项式",
    "单项式",
)
_ACTION_CUES = ("求值", "求解", "求证:", "求证：", "计算", "请写出", "请证明")


class Prose(HTMLParser):
    def __init__(self, nested: bool = False, *, mask_math: bool = False) -> None:
        super().__init__()
        self.hidden: list[str] = []
        self.parts: list[str] = []
        self.nested = nested
        self.mask_math = mask_math

    def handle_starttag(self, tag: str, attrs) -> None:
        t = tag.lower()
        amap = dict(attrs)
        classes = set((amap.get("class") or "").split())
        if self.hidden:
            if t not in VOID:
                self.hidden.append(t)
            return
        if t in SKIP or t in ("img", "svg"):
            if t not in VOID:
                self.hidden.append(t)
            return
        if self.mask_math and (classes & PROSE_SKIP_CLASSES):
            if t not in VOID:
                self.hidden.append(t)
            return
        if t in {"math", "svg", "sup", "sub"} or (self.mask_math and "fraction" in classes):
            if self.mask_math:
                self.parts.append("~")
            if t not in VOID:
                self.hidden.append(t)
            return
        if t in BLOCK or (classes & {"option", "choice"}):
            self.parts.append("\n" if (self.nested or self.mask_math) else " ")

    def handle_endtag(self, tag: str) -> None:
        t = tag.lower()
        if t in self.hidden:
            off = len(self.hidden) - self.hidden[::-1].index(t) - 1
            del self.hidden[off:]
        elif (self.nested or self.mask_math) and t in BLOCK:
            self.parts.append("\n")

    def handle_data(self, s: str) -> None:
        if not self.hidden:
            self.parts.append(s)


def prose(html: str, nested: bool = False, *, mask_math: bool = False) -> str:
    p = Prose(nested=nested, mask_math=mask_math)
    p.feed(html or "")
    p.close()
    return "".join(p.parts)


def _labels_plain(plain: str) -> list[tuple[str, int, int]]:
    """Mirror Rust quality.rs::labels_plain with FIG_REF, CHOICE_LIST_CUE, and option-item guards."""
    out: list[tuple[str, int, int]] = []
    parent = ""
    parent_start = 0
    seen: set[str] = set()
    for m in _MARK_RE.finditer(plain):
        start, end = m.start(), m.end()
        before_raw = plain[:start]
        after_raw = plain[end:]
        same_line_before = before_raw.rsplit("\n", 1)[-1].rstrip()
        if before_raw and before_raw[-1].isascii() and before_raw[-1].isalnum():
            continue
        # Backward references like `由(1)`, `根据(1)`, `图(1)`, `式(1)` stay on the same line
        # and never cross a newline or colon (`分解因式：\n(1)`, `如图：\n(1)` start subquestions).
        if not same_line_before.endswith(("：", ":")):
            if any(same_line_before.endswith(s) for s in _REF_PREFIX_SUFFIXES):
                continue
            if same_line_before.endswith("式") and not any(
                same_line_before.endswith(noun) for noun in _COMPOUND_SHI_NOUNS
            ):
                continue
            if _FIG_REF_RE.search(same_line_before):
                continue
        post_stripped = after_raw.lstrip()
        if post_stripped.startswith(("问", "的结论", "的条件", "的条件下", "所得", "所示")):
            continue
        rest_line = after_raw.split("\n", 1)[0].strip()
        if m.group(1) is None and not rest_line:
            continue

        if m.group(1) is not None:
            if post_stripped.startswith("中"):
                continue
            line_prefix = same_line_before
            opt_prefix = line_prefix.rstrip(".．、:： ")
            is_option_item = (
                line_prefix != opt_prefix
                and bool(opt_prefix)
                and "A" <= opt_prefix[-1] <= "H"
                and (
                    not opt_prefix[:-1].rstrip()
                    or opt_prefix[:-1].rstrip().endswith((")", "）", ";", "；"))
                )
            )
            if line_prefix.endswith((")", "）")) or is_option_item or not rest_line:
                continue
            parent = f"第（{m.group(1)}）问"
            parent_start = end
            label = parent
        elif parent:
            if _CHOICE_LIST_CUE_RE.search(plain[parent_start:start]):
                continue
            if re.match(r"^[（(]\s*[1-9]", rest_line):
                continue
            label = f"{parent}·{m.group(0)}"
        else:
            continue

        if label not in seen:
            seen.add(label)
            out.append((label, start, end))
    return out


def _extract_labels(html: str) -> list[tuple[str, int, int]]:
    plain = prose(html, nested=True, mask_math=True)
    start = 0
    if any(k in plain for k in ("示例", "阅读理解", "阅读材料", "解法示范")):
        matches = list(_EXERCISE_RE.finditer(plain))
        if matches:
            start = matches[-1].end()
    tail = plain[start:]
    if any(k in tail for k in ("过程如下", "步骤如下")):
        m_after = _AFTER_STEPS_RE.search(tail)
        if m_after:
            start += m_after.start()
        elif "步骤如下" in tail:
            raw = _labels_plain(tail)
            for idx, (_lbl, _st, end) in enumerate(raw):
                nxt = raw[idx + 1][1] if idx + 1 < len(raw) else len(tail)
                seg = tail[end:nxt]
                if (
                    "_" not in seg
                    and "＿" not in seg
                    and "?" not in seg
                    and "？" not in seg
                    and not any(k in seg for k in _ACTION_CUES)
                ):
                    return []
    return _labels_plain(plain[start:])


def native_original_scopes(e: dict) -> list[str]:
    html = "\n".join(pg.get("html") or "" for pg in (e.get("pages") or []) if (pg.get("html") or "").strip())
    stem = e.get("stem_html") or ""
    source = html or stem
    if not source.strip():
        plain = e.get("plain_text") or ""
        labels = _labels_plain(plain)
    else:
        labels = _extract_labels(source)
    if not labels:
        return ["整题"]
    all_lbls = [lbl for lbl, _, _ in labels]
    leaves = [
        lbl
        for lbl in all_lbls
        if not any(other.startswith(f"{lbl}·") for other in all_lbls)
    ]
    return leaves or ["整题"]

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
    tech_tags: list[str] = []
    part_nodes: list[str] = []
    attr_source = ""
    for p in parts:
        for a in p.get("anchors") or []:
            if a not in anchors:
                anchors.append(a)
        for t in p.get("taxonomy_intents") or []:
            if t not in intents:
                intents.append(t)
        for tg in p.get("technique_tags") or []:
            if tg and tg not in tech_tags and len(tech_tags) < 6:
                tech_tags.append(tg)
        for pn in p.get("part_curriculum_nodes") or []:
            if pn and pn not in part_nodes and len(part_nodes) < 8:
                part_nodes.append(pn)
        src = str(p.get("attribution_source") or "").strip()
        if src and (not attr_source or src == "llm_audit"):
            attr_source = src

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

    out_part = {
        "scope": "整题",
        "goal": primary_goal,
        "model_id": primary_model,
        "secondary_models": sec,
        "solution_summary": merged_sum,
        "anchors": anchors,
        "taxonomy_intents": intents,
    }
    if tech_tags:
        out_part["technique_tags"] = tech_tags
    if part_nodes:
        out_part["part_curriculum_nodes"] = part_nodes
    if attr_source:
        out_part["attribution_source"] = attr_source
    return out_part


