"""Pure question-level logic for package V2: preflight, blind-solve jobs, reference comparison,
verdict reduction, dynamic V2 classification, and audit card building.

Strictly no network/MCP calls and no SQLite writes.
"""
from __future__ import annotations

from collections import Counter
from decimal import Decimal, InvalidOperation
from fractions import Fraction
from html import unescape
from html.parser import HTMLParser
import hashlib
import importlib
import json
from pathlib import Path
import re
import time
from typing import Any
import xml.etree.ElementTree as ET

from answers import MARK, audit_answer_soft_warnings, strict_answer_sidecar, strict_entries_for
from common import BINDINGS, PIPE, PROJECT, digest, payload, read, write
from math_text import html_to_readable
from prepare_package_batch import (
    balanced_chunks,
    extract_ordered_page_assets,
    pack_labeled_pngs_for_job,
    render_approved_assets_to_png,
    sanitize_image_label,
)
from scopes import native_original_scopes
from web_runner import MAX_ATTACHMENTS, TransportJob

RULES_VERSION = "package_v2_2026_12_17_r3"
MODELS_SEED_PATH = PROJECT / "content/retrieval.models.seed.json"
ANCHORS_SEED_PATH = PROJECT / "content/retrieval.anchors.seed.json"
ANSWER_RULES_PATH = PIPE / "ANSWER_RULES_V2.md"
SKILL_RETRIEVAL_DOC = Path("D:/agent/skills/create-math-data-package/references/retrieval.md")

VALID_DOMAINS = frozenset({"geometry", "algebra", "mixed"})
VALID_STATUSES = frozenset({"usable", "needs_review", "abstained"})
VALID_GOALS = frozenset(
    {
        "min_path",
        "min_perimeter",
        "min_area",
        "max",
        "prove",
        "construct",
        "coordinate",
        "perimeter",
        "area",
        "angle",
        "length",
        "find_length",
        "find_angle",
        "find_area",
        "find_coordinate",
        "find_perimeter",
        "judge_true_false",
        "factor_identity",
        "recognize",
        "definition",
        "recall_properties",
        "calculate",
        "factor",
        "parameter",
        "domain",
        "model",
        "unknown",
    }
)
VALID_TAXONOMY_INTENTS = frozenset(
    {
        "perpendicular_property",
        "angle_property",
        "angle_test",
        "hl",
        "congruence_test",
        "isosceles_property",
        "parallelogram_property",
        "parallelogram_test",
    }
)
VALID_ANCHOR_RELATIONS = frozenset({"exact_variant", "component_of", "related"})

UNIT_CANONICAL: dict[str, str] = {
    "cm": "cm",
    "厘米": "cm",
    "m": "m",
    "米": "m",
    "mm": "mm",
    "毫米": "mm",
    "dm": "dm",
    "分米": "dm",
    "km": "km",
    "千米": "km",
    "°": "deg",
    "度": "deg",
    "cm²": "cm2",
    "cm^2": "cm2",
    "平方厘米": "cm2",
    "m²": "m2",
    "m^2": "m2",
    "平方米": "m2",
    "dm²": "dm2",
    "平方分米": "dm2",
    "元": "yuan",
    "人": "person",
    "个": "count",
    "小时": "hour",
    "h": "hour",
    "分钟": "min",
    "min": "min",
    "秒": "sec",
    "s": "sec",
}
UNIT_KEYS_DESC = sorted(UNIT_CANONICAL.keys(), key=len, reverse=True)

CHOICE_CONCLUSION_RE = re.compile(r"故选\s*([A-Ha-hＡ-Ｈ](?:[、,，\s]*[A-Ha-hＡ-Ｈ])*)\s*[.。]?\s*$")
FULLWIDTH_TRANS = str.maketrans(
    "ＡＢＣＤＥＦＧＨａｂｃｄｅｆｇｈ０１２３４５６７８９＋－−．／（）",
    "ABCDEFGHabcdefgh0123456789+--./()",
)
NON_RATIONAL_CUE_RE = re.compile(
    r"[a-zA-Zα-ωΑ-Ωπ√∛∜≈≠≤≥<>∈∞]|sin|cos|tan|log|约|大约|保留|精确到|\.\.\.|…|且|当|若|为|时|坐标|\(",
    re.I,
)
CONDITIONAL_OR_RE = re.compile(r"当|若|如果|满足|否则|分别|依次|对应")
STATUS_RANK = {"usable": 2, "needs_review": 1, "abstained": 0}


def canonical_json_sha256(obj: Any) -> str:
    raw = json.dumps(obj, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode("utf-8")
    return hashlib.sha256(raw).hexdigest()


def load_models_catalogue() -> dict[str, dict[str, Any]]:
    doc = read(MODELS_SEED_PATH)
    return {m["id"]: m for m in doc["models"]}


def load_anchors_catalogue() -> dict[str, dict[str, Any]]:
    rows = read(ANCHORS_SEED_PATH)
    return {a["id"]: a for a in rows}


def run_preflight_audit(selected_items: list[dict[str, Any]], exp_by_id: dict[int, dict[str, Any]]) -> dict[str, Any]:
    """Run deterministic source/metadata/OCR preflight via frozen 00_preflight_source_audit.inspect_question."""
    mod00 = importlib.import_module("00_preflight_source_audit")
    inspect_q = mod00.inspect_question
    audited: list[dict[str, Any]] = []
    for item in selected_items:
        qid = int(item["qid"])
        q_stub = {
            "qid": qid,
            "source_key": item["source_key"],
            "question_type": item.get("question_type") or "",
            "chapter": item.get("chapter") or "",
            "lesson": item.get("lesson") or "",
        }
        audited.append(inspect_q(q_stub, exp_by_id[qid]))
    hard = [x for x in audited if x["hard_flags"]]
    soft = [x for x in audited if x["soft_flags"]]
    return {
        "total": len(audited),
        "hard_flag_count": len(hard),
        "soft_flag_count": len(soft),
        "hard_flag_types": dict(Counter(f.split(":")[0] for x in hard for f in x["hard_flags"])),
        "soft_flag_types": dict(Counter(f.split(":")[0] for x in soft for f in x["soft_flags"])),
        "hard_items": hard,
        "soft_items": soft,
        "items": audited,
    }


def build_combined_answer_rules_doc(dest: Path) -> dict[str, str]:
    """Write a single clean versioned rules + 8-category examples attachment for solve batches."""
    parts = [
        f"# 数学课程包答案编写规范（规则版本：{RULES_VERSION}）",
        "",
        "输出要求：仅返回一个严格 JSON 代码块，顶层结构为：",
        '```json\n{"batch_id":"...","answers":[{"qid":1,"source_key":"...","answer_html":"...","scope_conclusions":[{"scope":"整题","conclusion":"...","unit":"","conditions":"","self_check":"..."}],"self_check":{"verified":true,"method":"..."}}],"figure_specs":[]}\n```',
        "严禁在远端输出填写 `origin`、`verification`、`binding_mode`、`profile_revision`、`status`、`reasons`、`provenance`。",
        "严禁手写 `<svg>`；凡作图题或几何解析涉及添加辅助线（含选择、填空、解答题），必须用唯一 `<!--TIKZ:q{qid}-->`、`<!--TIKZ:q{qid}_p1-->` 或多解法独立槽位 `<!--TIKZ:q{qid}_m1-->`/`<!--TIKZ:q{qid}_m2-->`/`<!--TIKZ:q{qid}_m3-->` 占位，并在 `figure_specs[]` 写齐 `qid`、`stem`、`slot`、`scope`（须取源题分问如 `整题`/`第（1）问`，勿写 `方法一`）、`kind`、`description`、`role`、`complexity`（`role=composite` 必填 `panel_grid:{rows,columns}`）。",
        "一题多解须克制：仅当存在难度与步骤量相近、符合本学段课标的不同解法时才按需写 2~3 种（不限于 2 种），以 `<p>方法一：...</p>`、`<p>方法二：...</p>`、`<p>方法三：...</p>` 区分，严禁为普通计算、常规证明、常规选择/填空题硬凑绕远、繁琐或超纲的伪多解；不同辅助线解法各自配独立插图槽位。",
        "",
    ]
    if ANSWER_RULES_PATH.is_file():
        parts.append(ANSWER_RULES_PATH.read_text(encoding="utf-8"))
    if SKILL_RETRIEVAL_DOC.is_file():
        skill_txt = SKILL_RETRIEVAL_DOC.read_text(encoding="utf-8")
        marker = "## 教材体例与八类答案范本"
        idx = skill_txt.find(marker)
        if idx != -1:
            end = skill_txt.find("## 推荐边制作", idx)
            parts.append("\n---\n" + (skill_txt[idx:end] if end != -1 else skill_txt[idx:]))

    dest.parent.mkdir(parents=True, exist_ok=True)
    text = "\n".join(parts)
    dest.write_text(text, encoding="utf-8")
    return {"path": str(dest.resolve()), "sha256": digest(dest)}


def build_solve_jobs(
    *,
    work_dir: Path,
    model: str = "gemini-neon-task",
) -> list[TransportJob]:
    """Construct strict blind-solve TransportJobs from prepare_package_batch manifest (zero private leaks)."""
    work_dir = Path(work_dir).resolve()
    manifest = read(work_dir / "batches/manifest.json")
    rules_file = build_combined_answer_rules_doc(work_dir / "public/rules/answer_rules_combined.md")
    jobs: list[TransportJob] = []
    for batch in manifest:
        bid = batch["batch_id"]
        files = [rules_file, *batch["upload_files"]]
        if len(files) > MAX_ATTACHMENTS:
            raise ValueError(f"Solve batch {bid} exceeds {MAX_ATTACHMENTS} attachments ({len(files)})")
        prompt = (
            f"请根据附件《answer_rules_combined.md》和《questions.md》（批次 {bid}，共 {batch['count']} 题），"
            f"独立完成全部题目的标准教材体例解析并输出单个严格 JSON 代码块。\n"
            f"注意：\n"
            f"1. 严格覆盖批次全部 qid 与 source_key（顺序一致，不增不漏）。\n"
            f"2. 选择题 `.answer-key` 只放选项字母并在 `.answer-solution` 末尾写“故选 X.”；填空题多空用全角分号隔开；其余六类只写 `.answer-solution`。\n"
            f"3. 图形/标志辨析题必须按 `题图附件` 逐项核对所附 PNG 实图，严禁对干扰项主观断言题干未问的附加性质（如未逐笔核验外轮廓与内部全部笔画旋转 180° 完全重合前，严禁称其为“中心对称图形”；未问中心对称时直接写找不到对称轴）。\n"
            f"4. Presentation MathML 严格守规：括号整体幂次写 `<msup><mrow><mo>(</mo>...<mo>)</mo></mrow><mn>2</mn></msup>`（禁止把 `<msup>` 挂在孤立右括号 `)` 上）；方程组/全等条件组左单大括号必须带 `form=\"prefix\"`；递等式续行用 `<p class=\"calc-step\">`；句末统一英文实心点 `.`。\n"
            f"5. 分式方程（含含参及应用题）每问须另起独立 `<p>检验：...</p>` 显式核对最简公分母非零（`≠0`）与题意；实际应用题须以独立 `<p>答：...</p>` 结尾，严禁把 `∴` 结论并入 `检验：` 段；全页嵌套小问逐问作答，不要写“本草稿/AI生成”等话术。\n"
            f"6. 一题多解务必克制：仅当某题/小问确有难度与步骤量相近且不超纲的不同解法时才按需列出 2~3 种（不限于 2 种），用独立段落 `方法一：`、`方法二：`、`方法三：` 等区分，严禁为普通计算、常规证明、常规选择/填空题硬凑绕远或伪多解；单一最优解最简洁的题保持一种解法即可。\n"
            f"7. 凡作图题或几何题（含选择/填空/解答）解析中涉及添加辅助线，必须在对应位置放 `<!--TIKZ:<stem>-->` 并在 `figure_specs[]` 写齐 `qid/stem/slot/scope/kind/description/role/complexity`（组合图必填 `panel_grid`），严禁手写 `<svg>`；同一题不同辅助线解法须各自配独立槽位（如 `q<qid>_m1`、`q<qid>_m2`、`q<qid>_m3`），且 `scope` 严格取源题分问（`整题`/`第（N）问`，勿填 `方法一`）。\n"
            f"8. 为每题填写 `scope_conclusions` 和 `self_check`；禁止输出 `origin/verification/status/provenance/reasons`。"
        )
        input_sha = canonical_json_sha256(
            {"stage": "solve", "batch_id": bid, "model": model, "prompt": prompt, "files": [f["sha256"] for f in files]}
        )
        jobs.append(
            TransportJob(
                job_id=bid,
                stage="solve",
                input_sha256=input_sha,
                model=model,
                prompt=prompt,
                files=files,
                fresh_conversation=True,
                metadata={"batch_id": bid, "qids": batch["qids"]},
            )
        )
    return jobs


def freeze_blind_outputs(
    *,
    work_dir: Path,
    batch_outputs: dict[str, dict[str, Any]],
) -> dict[str, Any]:
    """Validate all blind-solve batch outputs via strict_entries_for and atomically freeze private/blind.lock.json."""
    work_dir = Path(work_dir).resolve()
    manifest = read(work_dir / "batches/manifest.json")
    all_answers: list[dict[str, Any]] = []
    all_figures: list[dict[str, Any]] = []
    batch_hashes: dict[str, str] = {}
    seen_stems_ci: set[str] = set()

    exp_by_qid: dict[int, dict[str, Any]] = {}
    sanitized_exp = work_dir / "exported.json"
    if sanitized_exp.is_file():
        exp_by_qid = {int(e["id"]): e for e in (read(sanitized_exp).get("entries") or [])}

    for batch in manifest:
        bid = batch["batch_id"]
        if bid not in batch_outputs:
            raise ValueError(f"Missing blind-solve output for batch {bid}")
        data = batch_outputs[bid]
        rows, figs = strict_entries_for(batch, data)
        norm_html_by_qid = {int(r["qid"]): r["answer_html"] for r in rows}
        for r in rows:
            exp_e = exp_by_qid.get(int(r["qid"])) or {}
            stem_txt = str(exp_e.get("source_semantic_text") or "")
            if stem_txt:
                r["soft_warnings"] = audit_answer_soft_warnings(
                    r["answer_html"],
                    question_type=str(r.get("question_type") or ""),
                    stem_text=stem_txt,
                )
        for f in figs:
            ci = f["stem"].lower()
            if ci in seen_stems_ci:
                raise ValueError(f"Cross-batch case-insensitive figure stem collision: {f['stem']!r}")
            seen_stems_ci.add(ci)
        normalized_data = {
            **data,
            "answers": [
                {**a, "answer_html": norm_html_by_qid.get(int(a["qid"]), a.get("answer_html"))}
                for a in (data.get("answers") or [])
            ],
        }
        b_out_path = work_dir / "batches" / bid / "output.json"
        write(b_out_path, normalized_data)
        batch_hashes[bid] = digest(b_out_path)
        all_answers.extend(rows)
        all_figures.extend(figs)

    frozen_items: dict[str, dict[str, Any]] = {}
    soft_warning_items: list[dict[str, Any]] = []
    for a in all_answers:
        sk = a["source_key"]
        html_sha = hashlib.sha256(a["answer_html"].encode("utf-8")).hexdigest()
        sw = list(a.get("soft_warnings") or [])
        if sw:
            soft_warning_items.append({"qid": a["qid"], "source_key": sk, "warnings": sw})
        frozen_items[sk] = {
            "qid": a["qid"],
            "source_key": sk,
            "question_type": a.get("question_type") or "",
            "scopes_hint": a.get("scopes_hint") or ["整题"],
            "origin_hint": a.get("origin_hint") or "no_reference_solve",
            "answer_html": a["answer_html"],
            "answer_html_sha256": html_sha,
            "scope_conclusions": a.get("scope_conclusions") or [],
            "self_check": a.get("self_check") or {},
            "soft_warnings": sw,
            "figure_stems": [f["stem"] for f in all_figures if f["source_key"] == sk],
        }

    lock_doc = {
        "schema_version": 1,
        "rules_version": RULES_VERSION,
        "frozen_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "batch_outputs": batch_hashes,
        "question_count": len(frozen_items),
        "figure_count": len(all_figures),
        "soft_warning_count": sum(len(x["warnings"]) for x in soft_warning_items),
        "soft_warning_items": soft_warning_items,
        "items": frozen_items,
    }
    write(work_dir / "private/blind.lock.json", lock_doc)
    write(work_dir / "tikz/needed_figures.json", all_figures)
    return lock_doc


# ---------------------------------------------------------------------------
# Deterministic Whitelist Reference Comparison (ZERO eval, ZERO fuzzy guesses)
# ---------------------------------------------------------------------------

class _DivExtractor(HTMLParser):
    """Extract inner HTML/text of exact top-level <div class="answer-key"> and <div class="answer-solution">."""

    def __init__(self) -> None:
        super().__init__()
        self.key_parts: list[str] = []
        self.sol_parts: list[str] = []
        self._stack: list[tuple[str, str]] = []  # (tag, bucket)

    def _current_bucket(self) -> str:
        for _tag, b in reversed(self._stack):
            if b:
                return b
        return ""

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        t = tag.lower()
        amap = dict(attrs)
        cls = set((amap.get("class") or "").split())
        bucket = ""
        if t == "div" and "answer-key" in cls:
            bucket = "key"
        elif t == "div" and "answer-solution" in cls:
            bucket = "sol"
        self._stack.append((t, bucket))
        cur = self._current_bucket()
        if cur and not bucket:
            # Preserve inner tags so MathML parser can inspect exact structure.
            attr_s = "".join(f' {k}="{v}"' if v is not None else f" {k}" for k, v in attrs)
            frag = f"<{t}{attr_s}>"
            (self.key_parts if cur == "key" else self.sol_parts).append(frag)

    def handle_endtag(self, tag: str) -> None:
        t = tag.lower()
        cur = self._current_bucket()
        popped_bucket = ""
        for idx in range(len(self._stack) - 1, -1, -1):
            if self._stack[idx][0] == t:
                popped_bucket = self._stack[idx][1]
                del self._stack[idx:]
                break
        if cur and not popped_bucket:
            (self.key_parts if cur == "key" else self.sol_parts).append(f"</{t}>")

    def handle_data(self, data: str) -> None:
        cur = self._current_bucket()
        if cur == "key":
            self.key_parts.append(data)
        elif cur == "sol":
            self.sol_parts.append(data)


def split_answer_sections(html: str) -> tuple[str, str]:
    p = _DivExtractor()
    p.feed(html or "")
    p.close()
    return "".join(p.key_parts).strip(), "".join(p.sol_parts).strip()


def _normalize_choice_letters(raw: str, *, allow_multi: bool) -> list[str] | None:
    s = unescape(re.sub(r"<[^>]+>", " ", raw or "")).translate(FULLWIDTH_TRANS).strip()
    s = re.sub(r"^[答案参考为：:\s]+", "", s).rstrip(".。 ")
    if not s:
        return None
    # Only accept pure option letter sequences (A-H) optionally separated by commas/spaces/顿号.
    if not re.fullmatch(r"[A-Ha-h](?:[、,，\s]*[A-Ha-h])*", s):
        return None
    letters = [ch.upper() for ch in re.findall(r"[A-Ha-h]", s)]
    if len(letters) != len(set(letters)):
        return None
    if not allow_multi and len(letters) != 1:
        return None
    return sorted(letters)


def _extract_solution_choice_letters(sol_html: str, *, allow_multi: bool) -> list[str] | None:
    text = html_to_readable(sol_html)
    lines = [ln.strip() for ln in text.splitlines() if ln.strip()]
    if not lines:
        return None
    m = CHOICE_CONCLUSION_RE.search(lines[-1])
    if not m:
        return None
    return _normalize_choice_letters(m.group(1), allow_multi=allow_multi)


def _strip_outer_unit(text: str) -> tuple[str, str]:
    s = text.strip()
    for u in UNIT_KEYS_DESC:
        if s.endswith(u):
            body = s[: -len(u)].strip()
            if body:
                return body, UNIT_CANONICAL[u]
    return s, ""


def _parse_mathml_exact_rational(math_html: str) -> tuple[Fraction | None, str]:
    """Strictly parse whitelist Presentation MathML representing an exact rational (optionally with unit)."""
    try:
        cleaned = re.sub(r"&(?!amp;|lt;|gt;|quot;|apos;|#)", "", math_html)
        root = ET.fromstring(cleaned)
    except ET.ParseError:
        return None, ""

    def _local(tag: str) -> str:
        return tag.rsplit("}", 1)[-1].lower()

    def _flatten(node: ET.Element) -> list[ET.Element]:
        tag = _local(node.tag)
        if tag in ("math", "mrow", "mstyle", "mpadded"):
            out: list[ET.Element] = []
            for ch in node:
                out.extend(_flatten(ch))
            return out
        return [node]

    def _eval_nodes(nodes: list[ET.Element]) -> tuple[Fraction | None, str]:
        if not nodes:
            return None, ""
        # Peel optional trailing unit token (<mo>°</mo> or <mtext>cm</mtext>).
        unit = ""
        last = nodes[-1]
        lt = _local(last.tag)
        ltxt = (last.text or "").strip()
        if lt in ("mo", "mtext", "mi") and ltxt in UNIT_CANONICAL and len(nodes) >= 2:
            unit = UNIT_CANONICAL[ltxt]
            nodes = nodes[:-1]

        sign = 1
        if nodes and _local(nodes[0].tag) == "mo":
            op = (nodes[0].text or "").strip().translate(FULLWIDTH_TRANS)
            if op == "-":
                sign = -1
                nodes = nodes[1:]
            elif op == "+":
                nodes = nodes[1:]
            else:
                return None, ""

        if len(nodes) != 1:
            return None, ""
        nd = nodes[0]
        tag = _local(nd.tag)
        if tag == "mn":
            val = _parse_plain_number((nd.text or "").strip())
            if val is None:
                return None, ""
            return sign * val, unit
        if tag == "mfrac":
            kids = list(nd)
            if len(kids) != 2:
                return None, ""
            num, u1 = _eval_nodes(_flatten(kids[0]))
            den, u2 = _eval_nodes(_flatten(kids[1]))
            if num is None or den is None or den == 0 or u1 or u2:
                return None, ""
            return sign * (num / den), unit
        return None, ""

    val, unit = _eval_nodes(_flatten(root))
    if val is not None and val == 0:
        val = Fraction(0, 1)
    return val, unit


def _parse_plain_number(text: str) -> Fraction | None:
    s = text.translate(FULLWIDTH_TRANS).strip()
    if not s or len(s) > 40:
        return None
    if re.fullmatch(r"[+-]?\d+(?:\.\d+)?", s):
        try:
            d = Decimal(s)
        except InvalidOperation:
            return None
        val = Fraction(d)
        return Fraction(0, 1) if val == 0 else val
    m = re.fullmatch(r"([+-]?\d+)\s*/\s*([+-]?\d+)", s)
    if m:
        num, den = int(m.group(1)), int(m.group(2))
        if den == 0:
            return None
        val = Fraction(num, den)
        return Fraction(0, 1) if val == 0 else val
    return None


def parse_exact_rational_atom(fragment_html: str) -> tuple[Fraction | None, str]:
    """Parse a single HTML/MathML fragment into an exact (Fraction, canonical_unit) or (None, '')."""
    frag = (fragment_html or "").strip()
    if not frag:
        return None, ""
    # Strip transparent container wrappers (<p>, <span>) only.
    frag = re.sub(r"^\s*<(?:p|span)\b[^>]*>|</(?:p|span)\s*>\s*$", "", frag, flags=re.I).strip()

    math_matches = list(re.finditer(r"<math\b[^>]*>.*?</math\s*>", frag, flags=re.I | re.S))
    if len(math_matches) == 1:
        before = unescape(re.sub(r"<[^>]+>", "", frag[: math_matches[0].start()])).strip()
        after = unescape(re.sub(r"<[^>]+>", "", frag[math_matches[0].end() :])).strip()
        if before:
            return None, ""
        val, inner_u = _parse_mathml_exact_rational(math_matches[0].group(0))
        if val is None:
            return None, ""
        if after:
            if inner_u:
                return None, ""
            if after in UNIT_CANONICAL:
                return val, UNIT_CANONICAL[after]
            return None, ""
        return val, inner_u
    if len(math_matches) > 1:
        return None, ""

    # Plain text fragment (no <math>, no nested complex tags).
    if re.search(r"<(?!/?(?:p|span|sup)\b)", frag, flags=re.I):
        return None, ""
    plain = unescape(re.sub(r"<[^>]+>", "", frag)).strip()
    if not plain:
        return None, ""
    body, unit = _strip_outer_unit(plain)
    if NON_RATIONAL_CUE_RE.search(body):
        return None, ""
    val = _parse_plain_number(body)
    if val is None:
        return None, ""
    return val, unit


def _split_outer_semicolons(html: str) -> list[str]:
    """Split a blank answer on outer full-width `；` outside MathML/tags/parentheses."""
    cleaned = re.sub(r"^\s*<p\b[^>]*>|</p\s*>\s*$", "", (html or "").strip(), flags=re.I)
    parts: list[str] = []
    buf: list[str] = []
    in_tag = False
    math_depth = 0
    paren_depth = 0
    i = 0
    n = len(cleaned)
    while i < n:
        ch = cleaned[i]
        if ch == "<":
            if cleaned[i : i + 5].lower() == "<math":
                math_depth += 1
            elif cleaned[i : i + 6].lower() == "</math":
                math_depth = max(0, math_depth - 1)
            in_tag = True
            buf.append(ch)
        elif ch == ">":
            in_tag = False
            buf.append(ch)
        elif not in_tag and math_depth == 0:
            if ch in "（(":
                paren_depth += 1
                buf.append(ch)
            elif ch in "）)":
                paren_depth = max(0, paren_depth - 1)
                buf.append(ch)
            elif ch == "；" and paren_depth == 0:
                parts.append("".join(buf).strip())
                buf = []
            else:
                buf.append(ch)
        else:
            buf.append(ch)
        i += 1
    tail = "".join(buf).strip()
    if tail or parts:
        parts.append(tail)
    return [p for p in parts if p]


def _parse_blank_slot_set(slot_html: str) -> tuple[frozenset[tuple[Fraction, str]] | None, str]:
    """Parse one blank slot into a canonical set of exact (Fraction, unit) values (handling unordered '或')."""
    text_plain = html_to_readable(slot_html)
    if CONDITIONAL_OR_RE.search(text_plain):
        return None, "conditional_branch_text"
    # Split on top-level `或` outside tags/MathML.
    alts = [a.strip() for a in re.split(r"\s*或\s*", slot_html) if a.strip()]
    if not alts:
        return None, "empty_slot"
    vals: list[tuple[Fraction, str]] = []
    for alt in alts:
        v, u = parse_exact_rational_atom(alt)
        if v is None:
            return None, "non_rational_atom"
        vals.append((v, u))
    if len(vals) != len(set(vals)):
        return None, "duplicate_alternative"
    return frozenset(vals), "ok"


def compare_question_reference(
    *,
    question_type: str,
    stem_text: str,
    scopes: list[str],
    blind_answer_html: str,
    reference_answer_html: str,
    stem_blank_count: int | None = None,
) -> dict[str, Any]:
    """Deterministic whitelist comparison for one question against its sealed reference answer.

    Returns per-scope verdicts in {'agree', 'conflict', 'uncertain'} with explicit basis.
    Never modifies blind_answer_html.
    """
    ref = (reference_answer_html or "").strip()
    if not ref:
        return {"has_reference": False, "covered_scopes": [], "scope_verdicts": {}}

    # Only whole-question deterministic whitelist for choice and fill-in-the-blank questions.
    if scopes != ["整题"]:
        return {
            "has_reference": True,
            "covered_scopes": list(scopes),
            "scope_verdicts": {
                sc: {
                    "verdict": "uncertain",
                    "method": "local_whitelist",
                    "basis": "多小问参考需按分问覆盖清单做独立核对，本机白名单不自动签发",
                }
                for sc in scopes
            },
        }

    key_html, sol_html = split_answer_sections(blind_answer_html)
    ref_key, _ = split_answer_sections(ref)
    ref_target = ref_key if ref_key else ref

    if question_type == "选择题":
        allow_multi = bool(re.search(r"多选|多项选择|选出所有", stem_text or ""))
        blind_key_letters = _normalize_choice_letters(key_html, allow_multi=allow_multi)
        blind_sol_letters = _extract_solution_choice_letters(sol_html, allow_multi=allow_multi)
        ref_letters = _normalize_choice_letters(ref_target, allow_multi=allow_multi)
        if blind_key_letters is None or blind_sol_letters is None:
            return {
                "has_reference": True,
                "covered_scopes": ["整题"],
                "scope_verdicts": {
                    "整题": {
                        "verdict": "uncertain",
                        "method": "local_choice_whitelist",
                        "basis": "盲解缺少规范 .answer-key 字母或末尾“故选 …”结句",
                    }
                },
            }
        if blind_key_letters != blind_sol_letters:
            return {
                "has_reference": True,
                "covered_scopes": ["整题"],
                "scope_verdicts": {
                    "整题": {
                        "verdict": "conflict",
                        "method": "local_choice_self_consistency",
                        "basis": f"盲解内部自洽失败：.answer-key={blind_key_letters} 与结句={blind_sol_letters} 不一致",
                    }
                },
            }
        if ref_letters is None:
            return {
                "has_reference": True,
                "covered_scopes": ["整题"],
                "scope_verdicts": {
                    "整题": {
                        "verdict": "uncertain",
                        "method": "local_choice_whitelist",
                        "basis": "原卷参考并非纯选项字母串，转独立核对",
                    }
                },
            }
        verdict = "agree" if blind_key_letters == ref_letters else "conflict"
        return {
            "has_reference": True,
            "covered_scopes": ["整题"],
            "scope_verdicts": {
                "整题": {
                    "verdict": verdict,
                    "method": "local_choice_whitelist",
                    "basis": f"盲解选项 {''.join(blind_key_letters)} 与原卷参考 {''.join(ref_letters)} {'完全一致' if verdict == 'agree' else '不一致'}",
                }
            },
        }

    if question_type == "填空题":
        if not key_html:
            return {
                "has_reference": True,
                "covered_scopes": ["整题"],
                "scope_verdicts": {
                    "整题": {
                        "verdict": "uncertain",
                        "method": "local_fill_whitelist",
                        "basis": "盲解缺少 .answer-key，无法做填空确定性比对",
                    }
                },
            }
        blind_slots = _split_outer_semicolons(key_html)
        ref_slots = _split_outer_semicolons(ref_target)
        if not blind_slots or not ref_slots:
            return {
                "has_reference": True,
                "covered_scopes": ["整题"],
                "scope_verdicts": {
                    "整题": {
                        "verdict": "uncertain",
                        "method": "local_fill_whitelist",
                        "basis": "空位拆分结果为空，转独立核对",
                    }
                },
            }
        if stem_blank_count is not None and stem_blank_count > 0 and (
            len(blind_slots) != stem_blank_count or len(ref_slots) != stem_blank_count
        ):
            return {
                "has_reference": True,
                "covered_scopes": ["整题"],
                "scope_verdicts": {
                    "整题": {
                        "verdict": "uncertain",
                        "method": "local_fill_whitelist",
                        "basis": f"空位数与题面不一致（题面={stem_blank_count}，盲解={len(blind_slots)}，参考={len(ref_slots)}），转独立核对",
                    }
                },
            }
        if len(blind_slots) != len(ref_slots):
            return {
                "has_reference": True,
                "covered_scopes": ["整题"],
                "scope_verdicts": {
                    "整题": {
                        "verdict": "uncertain",
                        "method": "local_fill_whitelist",
                        "basis": f"盲解与参考空位数不同（{len(blind_slots)} vs {len(ref_slots)}），转独立核对",
                    }
                },
            }
        parsed_blind = [_parse_blank_slot_set(s) for s in blind_slots]
        parsed_ref = [_parse_blank_slot_set(s) for s in ref_slots]
        if any(v is None for v, _ in parsed_blind) or any(v is None for v, _ in parsed_ref):
            return {
                "has_reference": True,
                "covered_scopes": ["整题"],
                "scope_verdicts": {
                    "整题": {
                        "verdict": "uncertain",
                        "method": "local_fill_whitelist",
                        "basis": "含非精确有理数/代数式/根式或非常规单位，超出本机白名单，转独立核对",
                    }
                },
            }
        # Verify exact unit compatibility per slot before comparing values.
        for (bs, _), (rs, _) in zip(parsed_blind, parsed_ref):
            assert bs is not None and rs is not None
            b_units = {u for _, u in bs}
            r_units = {u for _, u in rs}
            if b_units != r_units:
                # One side missing unit while other has unit -> uncertain (don't falsely claim conflict if unit was printed in stem).
                if "" in b_units or "" in r_units:
                    return {
                        "has_reference": True,
                        "covered_scopes": ["整题"],
                        "scope_verdicts": {
                            "整题": {
                                "verdict": "uncertain",
                                "method": "local_fill_whitelist",
                                "basis": f"一侧带单位一侧未带单位（{sorted(b_units)} vs {sorted(r_units)}），需核对题面预印单位",
                            }
                        },
                    }
                return {
                    "has_reference": True,
                    "covered_scopes": ["整题"],
                    "scope_verdicts": {
                        "整题": {
                            "verdict": "conflict",
                            "method": "local_fill_whitelist",
                            "basis": f"单位不一致：{sorted(b_units)} vs {sorted(r_units)}",
                        }
                    },
                }
            if bs != rs:
                return {
                    "has_reference": True,
                    "covered_scopes": ["整题"],
                    "scope_verdicts": {
                        "整题": {
                            "verdict": "conflict",
                            "method": "local_fill_whitelist",
                            "basis": f"精确有理数值不一致：{sorted(str(x) for x in bs)} vs {sorted(str(x) for x in rs)}",
                        }
                    },
                }
        return {
            "has_reference": True,
            "covered_scopes": ["整题"],
            "scope_verdicts": {
                "整题": {
                    "verdict": "agree",
                    "method": "local_fill_whitelist",
                    "basis": f"全部 {len(blind_slots)} 空精确有理数及单位完全一致",
                }
            },
        }

    # Proofs, calculations, drawings, applications, etc. never auto-approved locally.
    return {
        "has_reference": True,
        "covered_scopes": ["整题"],
        "scope_verdicts": {
            "整题": {
                "verdict": "uncertain",
                "method": "local_whitelist",
                "basis": f"题型 {question_type or '未知'} 属于表达式/推理/作图类，转独立核对",
            }
        },
    }


def compute_compare_key(
    *,
    source_key: str,
    scope: str,
    stem_digest: str,
    blind_html_sha256: str,
    reference_answer_sha256: str,
    figure_hashes: list[str] | None = None,
) -> str:
    return canonical_json_sha256(
        {
            "rules_version": RULES_VERSION,
            "source_key": source_key,
            "scope": scope,
            "stem_digest": stem_digest,
            "blind_html_sha256": blind_html_sha256,
            "reference_answer_sha256": reference_answer_sha256,
            "figure_hashes": sorted(figure_hashes or []),
        }
    )


def build_verify_jobs(
    *,
    work_dir: Path,
    blind_lock: dict[str, Any],
    sealed_refs: dict[str, dict[str, Any]],
    local_compare: dict[str, dict[str, Any]],
    exp_by_key: dict[str, dict[str, Any]],
    model: str = "gemini-neon-task",
    batch_size: int = 16,
) -> tuple[list[TransportJob], dict[str, Any]]:
    """Build isolated secondary verification jobs ONLY for uncertain covered scopes (never alters blind HTML)."""
    work_dir = Path(work_dir).resolve()
    uncertain_tasks: list[dict[str, Any]] = []
    token_map: dict[str, str] = {}

    for idx, (sk, cmp_rec) in enumerate(sorted(local_compare.items()), 1):
        if not cmp_rec.get("has_reference"):
            continue
        verdicts = cmp_rec.get("scope_verdicts") or {}
        need_scopes = [sc for sc, v in verdicts.items() if v.get("verdict") == "uncertain"]
        if not need_scopes:
            continue
        tok = f"x{idx}"
        token_map[tok] = sk
        blind = blind_lock["items"][sk]
        ref = sealed_refs[sk]
        exp = exp_by_key[sk]
        for sc in need_scopes:
            uncertain_tasks.append(
                {
                    "question_token": tok,
                    "source_key": sk,
                    "scope": sc,
                    "stem_text": html_to_readable("\n".join(p.get("html") or "" for p in exp.get("pages") or [])),
                    "blind_answer_text": html_to_readable(blind["answer_html"]),
                    "blind_html_sha256": blind["answer_html_sha256"],
                    "reference_text": html_to_readable(ref["reference_answer_html"]),
                    "reference_sha256": hashlib.sha256(ref["reference_answer_html"].encode("utf-8")).hexdigest(),
                    "compare_key": compute_compare_key(
                        source_key=sk,
                        scope=sc,
                        stem_digest=exp["content_digest"],
                        blind_html_sha256=blind["answer_html_sha256"],
                        reference_answer_sha256=hashlib.sha256(ref["reference_answer_html"].encode("utf-8")).hexdigest(),
                    ),
                }
            )

    jobs: list[TransportJob] = []
    verify_dir = work_dir / "private/verify_jobs"
    verify_dir.mkdir(parents=True, exist_ok=True)
    for b_idx, chunk in enumerate(balanced_chunks(uncertain_tasks, batch_size), 1):
        jid = f"verify_{b_idx:03d}"
        lines = [
            "# 独立盲解答案二次等价核对任务",
            "仅判定每项冻结盲解结论与原卷参考是否数学等价，**严禁改写或重写解答 HTML**。",
            '仅返回严格 JSON：`{"items":[{"question_token":"x1","scope":"整题","verdict":"agree|conflict|uncertain","basis":"..."}]}`',
            "",
        ]
        for t in chunk:
            lines.extend(
                [
                    f"## {t['question_token']} | {t['scope']}",
                    f"- 题干：\n{t['stem_text']}",
                    f"- 已冻结盲解：\n{t['blind_answer_text']}",
                    f"- 原卷参考：\n{t['reference_text']}",
                    "",
                ]
            )
        pfile = verify_dir / f"{jid}_packet.md"
        pfile.write_text("\n".join(lines), encoding="utf-8")
        files = [{"path": str(pfile.resolve()), "sha256": digest(pfile)}]
        prompt = (
            f"请阅读附件 {pfile.name}，逐项判定冻结盲解与原卷参考的数学一致性。"
            f"只输出严格 JSON：`{{\"items\":[{{\"question_token\":\"...\",\"scope\":\"...\",\"verdict\":\"agree|conflict|uncertain\",\"basis\":\"...\"}}]}}`，"
            f"禁止返回未知字段，禁止改写解答。"
        )
        jobs.append(
            TransportJob(
                job_id=jid,
                stage="verify_ref",
                input_sha256=canonical_json_sha256({"jid": jid, "model": model, "file_sha": files[0]["sha256"]}),
                model=model,
                prompt=prompt,
                files=files,
                fresh_conversation=True,
                metadata={"expected_pairs": [(t["question_token"], t["scope"]) for t in chunk]},
            )
        )

    plan = {"token_to_source_key": token_map, "tasks": uncertain_tasks, "job_count": len(jobs)}
    write(verify_dir / "verify_plan.json", plan)
    return jobs, plan


def parse_verify_output(
    *,
    job: TransportJob,
    parsed: dict[str, Any],
    token_to_source_key: dict[str, str],
) -> list[dict[str, Any]]:
    """Strictly validate anti-tamper secondary verification reply."""
    if not isinstance(parsed, dict) or set(parsed.keys()) != {"items"}:
        raise ValueError(f"Verify output {job.job_id} must contain only top-level key 'items'")
    items = parsed["items"]
    if not isinstance(items, list):
        raise ValueError(f"Verify output {job.job_id} 'items' must be a list")

    expected_pairs = [tuple(x) for x in job.metadata["expected_pairs"]]
    seen: set[tuple[str, str]] = set()
    out: list[dict[str, Any]] = []
    allowed_fields = {"question_token", "scope", "verdict", "basis"}

    for item in items:
        if not isinstance(item, dict) or set(item.keys()) != allowed_fields:
            raise ValueError(f"Verify item in {job.job_id} must have exact keys {sorted(allowed_fields)}")
        tok = str(item["question_token"]).strip()
        sc = str(item["scope"]).strip()
        verdict = str(item["verdict"]).strip()
        basis = str(item["basis"]).strip()
        if verdict not in ("agree", "conflict", "uncertain"):
            raise ValueError(f"Invalid verify verdict {verdict!r} for {tok}/{sc}")
        if not basis:
            raise ValueError(f"Empty verify basis for {tok}/{sc}")
        pair = (tok, sc)
        if pair in seen:
            raise ValueError(f"Duplicate verify pair {pair}")
        seen.add(pair)
        if tok not in token_to_source_key:
            raise ValueError(f"Unknown question_token {tok!r}")
        out.append(
            {
                "source_key": token_to_source_key[tok],
                "question_token": tok,
                "scope": sc,
                "verdict": verdict,
                "basis": basis,
                "method": "secondary_web_verify",
            }
        )

    if seen != set(expected_pairs):
        raise ValueError(
            f"Verify pair coverage mismatch in {job.job_id}: "
            f"missing={sorted(set(expected_pairs) - seen)} extra={sorted(seen - set(expected_pairs))}"
        )
    return out


def build_manual_compare_template(
    *,
    run_id: str,
    tasks: list[dict[str, Any]],
    dest: Path,
) -> dict[str, Any]:
    """Emit a key-bound manual_compare.template.json for human adjudication."""
    doc = {
        "schema_version": 1,
        "run_id": run_id,
        "reviewer": "<fill-reviewer-name>",
        "at": "<ISO8601>",
        "items": [
            {
                "source_key": t["source_key"],
                "scope": t["scope"],
                "compare_key": t["compare_key"],
                "verdict": "uncertain",
                "basis": "<fill-human-basis>",
            }
            for t in tasks
        ],
    }
    write(dest, doc)
    return doc


def validate_and_index_manual_compare(
    *,
    manual_doc: dict[str, Any],
    expected_run_id: str,
    expected_compare_keys: dict[tuple[str, str], str],
) -> dict[tuple[str, str], dict[str, Any]]:
    """Validate human manual_compare.json against run_id and per-scope compare_key."""
    if manual_doc.get("run_id") != expected_run_id:
        raise ValueError(f"manual_compare run_id mismatch: {manual_doc.get('run_id')!r} != {expected_run_id!r}")
    reviewer = str(manual_doc.get("reviewer") or "").strip()
    if not reviewer or reviewer.startswith("<"):
        raise ValueError("manual_compare requires explicit non-placeholder reviewer")
    at = str(manual_doc.get("at") or "").strip()
    if not at or at.startswith("<"):
        raise ValueError("manual_compare requires explicit ISO8601 timestamp in `at`")

    indexed: dict[tuple[str, str], dict[str, Any]] = {}
    for item in manual_doc.get("items") or []:
        allowed = {"source_key", "scope", "compare_key", "verdict", "basis"}
        if set(item.keys()) != allowed:
            raise ValueError(f"manual_compare item must have exact keys {sorted(allowed)}")
        pair = (str(item["source_key"]), str(item["scope"]))
        if pair not in expected_compare_keys:
            raise ValueError(f"manual_compare references unknown/non-pending pair {pair}")
        if item["compare_key"] != expected_compare_keys[pair]:
            raise ValueError(f"manual_compare stale compare_key for {pair}; blind solve or reference changed")
        verdict = str(item["verdict"]).strip()
        if verdict not in ("agree", "conflict", "uncertain"):
            raise ValueError(f"Invalid manual_compare verdict {verdict!r} for {pair}")
        basis = str(item["basis"]).strip()
        if not basis or basis.startswith("<"):
            raise ValueError(f"manual_compare requires explicit basis for {pair}")
        if pair in indexed:
            raise ValueError(f"Duplicate manual_compare entry for {pair}")
        indexed[pair] = {
            "verdict": verdict,
            "basis": basis,
            "method": "manual_compare",
            "reviewer": reviewer,
            "at": at,
            "compare_key": item["compare_key"],
        }
    return indexed


def reduce_question_verdict(
    *,
    scopes: list[str],
    has_reference: bool,
    covered_verdicts: dict[str, dict[str, Any]],
    self_check_ok: bool,
    insufficient_condition_reason: str | None = None,
    source_extracted: bool = False,
) -> dict[str, Any]:
    """Compute authoritative local origin, verification, max_status, reasons, and provenance summary."""
    total_scopes = max(1, len(scopes))
    covered = [sc for sc in scopes if sc in covered_verdicts]
    uncovered = [sc for sc in scopes if sc not in covered_verdicts]
    reasons: list[str] = []

    if source_extracted:
        if not self_check_ok:
            return {
                "origin": "source_solution",
                "verification": "uncertain",
                "max_status": "needs_review",
                "reasons": ["source_extracted_unverified: 来源完整解析尚缺独立核实"],
                "provenance_summary": f"来源完整解析提取，{total_scopes}问，独立核实未通过，非教师审核",
            }
        return {
            "origin": "source_solution",
            "verification": "source_extracted",
            "max_status": "usable",
            "reasons": [],
            "provenance_summary": f"来源完整解析提取，{total_scopes}问，已独立核实，非教师审核",
        }

    if has_reference:
        origin = "blind_solve"
        conflicts = [sc for sc in covered if covered_verdicts[sc]["verdict"] == "conflict"]
        uncertains = [sc for sc in covered if covered_verdicts[sc]["verdict"] == "uncertain"]
        agrees = [sc for sc in covered if covered_verdicts[sc]["verdict"] == "agree"]

        if conflicts:
            for sc in conflicts:
                reasons.append(f"reference_conflict({sc}): {covered_verdicts[sc]['basis']}")
            return {
                "origin": origin,
                "verification": "conflict",
                "max_status": "needs_review",
                "reasons": reasons,
                "provenance_summary": (
                    f"独立盲解，{total_scopes}问，参考覆盖{len(covered)}/{total_scopes}，"
                    f"一致{len(agrees)}/{len(covered)}，冲突{len(conflicts)}问，非教师审核"
                ),
            }

        if insufficient_condition_reason:
            return {
                "origin": origin,
                "verification": "uncertain",
                "max_status": "abstained",
                "reasons": [f"insufficient_condition: {insufficient_condition_reason}"],
                "provenance_summary": f"独立盲解，{total_scopes}问，条件不足拒答，非教师审核",
            }

        if uncertains or (uncovered and not self_check_ok):
            for sc in uncertains:
                reasons.append(f"reference_uncertain({sc}): {covered_verdicts[sc]['basis']}")
            if uncovered and not self_check_ok:
                reasons.append(f"uncovered_scopes_unverified: 未覆盖小问 {uncovered} 缺少独立自检证据")
            return {
                "origin": origin,
                "verification": "uncertain",
                "max_status": "needs_review",
                "reasons": reasons,
                "provenance_summary": (
                    f"独立盲解，{total_scopes}问，参考覆盖{len(covered)}/{total_scopes}，"
                    f"一致{len(agrees)}/{len(covered)}，待核{len(uncertains)}问，非教师审核"
                ),
            }

        return {
            "origin": origin,
            "verification": "reference_agrees",
            "max_status": "usable",
            "reasons": [],
            "provenance_summary": (
                f"独立盲解，{total_scopes}问，参考覆盖{len(covered)}/{total_scopes}，"
                f"一致{len(agrees)}/{len(covered)}，未覆盖自检{len(uncovered)}/{len(uncovered)}，非教师审核"
            ),
        }

    # No reference answer path
    origin = "no_reference_solve"
    if insufficient_condition_reason:
        return {
            "origin": origin,
            "verification": "uncertain",
            "max_status": "abstained",
            "reasons": [f"insufficient_condition: {insufficient_condition_reason}"],
            "provenance_summary": f"无参考独立求解，{total_scopes}问，条件不足拒答，非教师审核",
        }
    if not self_check_ok:
        return {
            "origin": origin,
            "verification": "uncertain",
            "max_status": "needs_review",
            "reasons": ["self_check_missing: 无参考求解缺少独立代回或推导自检证据"],
            "provenance_summary": f"无参考独立求解，{total_scopes}问，缺少自检证据待复核，非教师审核",
        }
    return {
        "origin": origin,
        "verification": "self_checked",
        "max_status": "usable",
        "reasons": [],
        "provenance_summary": f"无参考独立求解，{total_scopes}问，独立自检通过，非教师审核",
    }


# ---------------------------------------------------------------------------
# Stage 3: Dynamic V2 Classification (zero silent truncation/dropping)
# ---------------------------------------------------------------------------

def build_dynamic_classify_catalog(
    *,
    curriculum_info: dict[str, Any],
    dest: Path,
) -> dict[str, str]:
    """Generate versioned dynamic classification catalog (live 333 nodes + 63 models + 14 anchors)."""
    models = load_models_catalogue()
    anchors = load_anchors_catalogue()
    lines = [
        f"# Retrieval V2 动态分类词表（规则版本：{RULES_VERSION}）",
        f"- curriculum_nodes_sha256: `{curriculum_info['nodes_sha256']}`（共 {curriculum_info['count']} 项）",
        f"- models_count: `{len(models)}` | anchors_count: `{len(anchors)}`",
        "",
        "## 分类与摘要核对红线",
        "- 含题图/答案图的题目必须逐张查看所附 PNG，编写 `solution_summary` 时严禁编造或沿用未在实图中核实的图形性质（如把非中心对称标志误称“中心对称干扰项”）。",
        "- 教材节点须核准人教版实际节次：如八下“最简二次根式”概念与化简归属 `pep:8b:19.2`（兼考 √(a²)=|a| 可并标 `pep:8b:19.1`），八上十字相乘法可补标 `pep:8a:ch17:reading0`。",
        "",
        "## 允许领域（domain）",
        "- `geometry`、`algebra`、`mixed`",
        "",
        "## 允许分问目标（goal）",
        "- " + "、".join(f"`{g}`" for g in sorted(VALID_GOALS)),
        "",
        "## 允许词条意图（taxonomy_intents，每问显式填数组，不声明请填 `[]`）",
        "- " + "、".join(f"`{t}`" for t in sorted(VALID_TAXONOMY_INTENTS)),
        "",
        "## 核心模型清单（63 项）",
    ]
    for mid, m in sorted(models.items()):
        lines.append(f"- `{mid}` ({m['domain']}): {m['label_zh']}")
    lines.extend(["", "## 教材锚点清单（14 项）"])
    for aid, a in sorted(anchors.items()):
        lines.append(f"- `{aid}`: {a['title']} — {a['boundary']}")
    lines.extend(["", "## 教材节点清单（全六册动态导出）"])
    for h in curriculum_info["hierarchy"]:
        lines.append(f"- `{h['id']}` ({h.get('volume') or ''}/{h.get('kind') or ''}): {h['path_zh']}")

    dest.parent.mkdir(parents=True, exist_ok=True)
    dest.write_text("\n".join(lines), encoding="utf-8")
    return {"path": str(dest.resolve()), "sha256": digest(dest)}


def build_classify_jobs(
    *,
    work_dir: Path,
    ready_answers: list[dict[str, Any]],
    exp_by_id: dict[int, dict[str, Any]],
    curriculum_info: dict[str, Any],
    tikz_pngs_by_key: dict[str, list[dict[str, Any]]],
    model: str = "gemini-neon-task",
    batch_size: int = 8,
    text_batch_size: int = 12,
) -> list[TransportJob]:
    """Pack dynamic classification jobs supporting multi-slot tikz_pngs[] & 2x2 grid sheets within <= 10 attachments."""
    if not ready_answers:
        return []
    work_dir = Path(work_dir).resolve()
    pub_cls = work_dir / "public/classify"
    pub_cls.mkdir(parents=True, exist_ok=True)
    catalog_file = build_dynamic_classify_catalog(
        curriculum_info=curriculum_info,
        dest=pub_cls / "classify_catalog_dynamic.md",
    )

    # Reserve 2 attachments for catalog + packet.md -> max 8 attachment slots (up to 32 figures via 2x2 sheets).
    max_img_slots = MAX_ATTACHMENTS - 2
    max_figs_per_job = max_img_slots * 4

    text_answers: list[dict[str, Any]] = []
    img_answers: list[dict[str, Any]] = []
    orig_counts: dict[str, int] = {}
    ans_counts: dict[str, int] = {}
    img_counts: dict[str, int] = {}
    for a in ready_answers:
        sk = a["source_key"]
        n_orig = len(a.get("approved_images") or [])
        n_ans = len(tikz_pngs_by_key.get(sk) or [])
        n_img = n_orig + n_ans
        if n_img > max_figs_per_job:
            raise ValueError(f"{sk} has {n_img} classification images (approved + tikz_pngs) > limit {max_figs_per_job}")
        orig_counts[sk] = n_orig
        ans_counts[sk] = n_ans
        img_counts[sk] = n_img
        if n_img == 0:
            text_answers.append(a)
        else:
            img_answers.append(a)

    def _separate_slots_needed(n_orig: int, n_ans: int) -> int:
        if n_orig + n_ans <= max_img_slots:
            return n_orig + n_ans
        return ((n_orig + 3) // 4 if n_orig else 0) + ((n_ans + 3) // 4 if n_ans else 0)

    def _pack_mixed(items: list[dict[str, Any]]) -> list[list[dict[str, Any]]]:
        out: list[list[dict[str, Any]]] = []
        cur: list[dict[str, Any]] = []
        cur_orig = 0
        cur_ans = 0
        for a in items:
            sk = a["source_key"]
            n_orig = orig_counts[sk]
            n_ans = ans_counts[sk]
            next_orig = cur_orig + n_orig
            next_ans = cur_ans + n_ans
            if cur and (
                len(cur) >= batch_size
                or (next_orig + next_ans) > max_figs_per_job
                or _separate_slots_needed(next_orig, next_ans) > max_img_slots
            ):
                out.append(cur)
                cur, cur_orig, cur_ans = [], 0, 0
            cur.append(a)
            cur_orig += n_orig
            cur_ans += n_ans
        if cur:
            out.append(cur)
        return out

    t_cap = max(1, text_batch_size)
    full_text_count = (len(text_answers) // t_cap) * t_cap
    groups: list[list[dict[str, Any]]] = [
        text_answers[i : i + t_cap] for i in range(0, full_text_count, t_cap)
    ]
    rem_text = text_answers[full_text_count:]
    if not img_answers:
        if rem_text:
            groups.append(rem_text)
    elif not rem_text:
        groups.extend(_pack_mixed(img_answers))
    else:
        separate_tail = [rem_text] + _pack_mixed(img_answers)
        tail_keys = {a["source_key"] for a in rem_text} | {a["source_key"] for a in img_answers}
        merged_tail = _pack_mixed([a for a in ready_answers if a["source_key"] in tail_keys])
        groups.extend(merged_tail if len(merged_tail) < len(separate_tail) else separate_tail)

    png_cache_dir = work_dir / "public/_img_png_cache"
    all_approved: list[Path] = []
    sha_by_path: dict[str, str] = {}
    for a in ready_answers:
        qid = int(a["qid"])
        ah = (exp_by_id.get(qid) or {}).get("asset_hashes") or {}
        sha_by_name = {Path(rel).name: sha for rel, sha in ah.items()}
        for p_str in a.get("approved_images") or []:
            p = Path(p_str)
            if p.is_file():
                rp = p.resolve()
                all_approved.append(rp)
                if rp.name in sha_by_name:
                    sha_by_path[str(rp)] = sha_by_name[rp.name]
    png_map = (
        render_approved_assets_to_png(
            all_approved,
            png_cache_dir,
            tmp_dir=work_dir / "tmp",
            asset_sha_by_path=sha_by_path,
        )
        if all_approved
        else {}
    )

    jobs: list[TransportJob] = []
    for idx, grp in enumerate(groups, 1):
        jid = f"cls_{idx:03d}"
        j_pub_dir = pub_cls / jid
        j_pub_dir.mkdir(parents=True, exist_ok=True)
        # Keep original question figures & TikZ answer proofs in SEPARATE attachment slots so
        # solve-stage IMG_*/SHEET_* files never shift and remain byte-identical Drive cache hits.
        orig_labeled_pngs: list[tuple[str, Path]] = []
        ans_labeled_pngs: list[tuple[str, Path]] = []
        seen_orig: dict[str, str] = {}
        seen_ans: dict[str, str] = {}
        q_orig_keys: dict[int, list[tuple[str, str]]] = {}
        q_ans_keys: dict[int, list[tuple[str, str]]] = {}

        for a in grp:
            qid = int(a["qid"])
            sk = a["source_key"]
            e = exp_by_id[qid]
            t_pngs = tikz_pngs_by_key.get(sk) or []

            # Order approved images by page reading order and collect labeled PNGs.
            approved_by_name = {Path(p_str).name: Path(p_str).resolve() for p_str in (a.get("approved_images") or []) if Path(p_str).is_file()}
            ordered_rels = extract_ordered_page_assets(e.get("pages") or [], e.get("asset_hashes") or {})
            ordered_approved: list[tuple[str, Path]] = []
            used_names: set[str] = set()
            for rel, lbl in ordered_rels:
                nm = Path(rel).name
                if nm in approved_by_name and nm not in used_names:
                    used_names.add(nm)
                    ordered_approved.append((lbl, approved_by_name[nm]))
            for p_str in a.get("approved_images") or []:
                rp = Path(p_str).resolve()
                if rp.is_file() and rp.name not in used_names:
                    used_names.add(rp.name)
                    ordered_approved.append((f"fig{len(ordered_approved) + 1}", rp))

            orig_pairs: list[tuple[str, str]] = []
            used_orig_labels = {k for k, _ in orig_labeled_pngs}
            for fig_idx, (lbl, rp) in enumerate(ordered_approved, 1):
                rendered_p = png_map.get(str(rp), rp)
                rkey = str(rendered_p.resolve())
                if rkey not in seen_orig:
                    fallback = f"fig{fig_idx}" if len(ordered_approved) > 1 else "fig"
                    safe_lbl = sanitize_image_label(lbl, fallback=fallback, max_len=24)
                    uniq = f"Q{qid}_{safe_lbl}"
                    if uniq in used_orig_labels:
                        uniq = f"Q{qid}_{safe_lbl}_{fig_idx}"
                    if uniq in used_orig_labels:
                        uniq = f"Q{qid}_{safe_lbl}_{len(orig_labeled_pngs) + 1}"
                    used_orig_labels.add(uniq)
                    seen_orig[rkey] = uniq
                    orig_labeled_pngs.append((uniq, rendered_p))
                orig_pairs.append((lbl, seen_orig[rkey]))
            q_orig_keys[qid] = orig_pairs

            ans_pairs: list[tuple[str, str]] = []
            used_ans_labels = {k for k, _ in ans_labeled_pngs}
            for t in t_pngs:
                p = Path(t["path"]).resolve()
                if p.is_file():
                    rkey = str(p)
                    if rkey not in seen_ans:
                        safe_stem = re.sub(r"[^A-Za-z0-9_.-]+", "_", str(t.get("stem") or p.stem))[:28] or "ans"
                        uniq = f"ANS_{safe_stem}"
                        if uniq in used_ans_labels:
                            uniq = f"ANS_{safe_stem}_{len(ans_labeled_pngs) + 1}"
                        used_ans_labels.add(uniq)
                        seen_ans[rkey] = uniq
                        ans_labeled_pngs.append((uniq, p))
                    ans_pairs.append((str(t["stem"]), seen_ans[rkey]))
            q_ans_keys[qid] = ans_pairs

        if not ans_labeled_pngs:
            attach_imgs, loc_by_label = pack_labeled_pngs_for_job(
                labeled_pngs=orig_labeled_pngs,
                out_dir=j_pub_dir,
                max_attachments=max_img_slots,
            )
        elif not orig_labeled_pngs:
            attach_imgs, loc_by_label = pack_labeled_pngs_for_job(
                labeled_pngs=ans_labeled_pngs,
                out_dir=j_pub_dir,
                max_attachments=max_img_slots,
                img_prefix="ANS_IMG",
                sheet_prefix="ANS_SHEET",
            )
        elif _separate_slots_needed(len(orig_labeled_pngs), len(ans_labeled_pngs)) <= max_img_slots:
            if len(orig_labeled_pngs) + len(ans_labeled_pngs) <= max_img_slots:
                orig_max_slots = len(orig_labeled_pngs)
            else:
                ans_min_slots = (len(ans_labeled_pngs) + 3) // 4
                # Match solve's 7-slot individual threshold when room permits; otherwise pack orig into SHEET_* sheets.
                if len(orig_labeled_pngs) <= 7 and len(orig_labeled_pngs) + ans_min_slots <= max_img_slots:
                    orig_max_slots = len(orig_labeled_pngs)
                else:
                    orig_max_slots = max(1, (len(orig_labeled_pngs) + 3) // 4)
            orig_attach, orig_loc = pack_labeled_pngs_for_job(
                labeled_pngs=orig_labeled_pngs,
                out_dir=j_pub_dir,
                max_attachments=orig_max_slots,
                img_prefix="IMG",
                sheet_prefix="SHEET",
            )
            ans_max_slots = max(1, max_img_slots - len(orig_attach))
            ans_attach, ans_loc = pack_labeled_pngs_for_job(
                labeled_pngs=ans_labeled_pngs,
                out_dir=j_pub_dir,
                max_attachments=ans_max_slots,
                img_prefix="ANS_IMG",
                sheet_prefix="ANS_SHEET",
            )
            attach_imgs = [*orig_attach, *ans_attach]
            loc_by_label = {**orig_loc, **ans_loc}
        else:
            attach_imgs, loc_by_label = pack_labeled_pngs_for_job(
                labeled_pngs=[*orig_labeled_pngs, *ans_labeled_pngs],
                out_dir=j_pub_dir,
                max_attachments=max_img_slots,
            )
        uses_grid_sheets = any("SHEET_" in Path(item["path"]).name for item in attach_imgs)

        lines = [
            f"# Retrieval V2 分类批次 {jid}（共 {len(grp)} 题）",
            "请严格依据动态词表输出单个 JSON：`{\"batch_id\":\"...\",\"entries\":[{\"qid\":1,\"source_key\":\"...\",\"domain\":\"...\",\"curriculum_nodes\":[],\"status\":\"usable|needs_review|abstained\",\"reasons\":[],\"parts\":[{\"scope\":\"...\",\"goal\":\"...\",\"model_id\":\"...\",\"secondary_models\":[],\"solution_summary\":\"...\",\"anchors\":[],\"variants\":[],\"taxonomy_intents\":[]}]}]}`。",
            "严禁篡改解答、严禁将多小问折叠成整题、严禁编造不在词表中的节点/模型/意图；无匹配教材节点时用 `[]` 并给具体 `reasons`。",
            "若某分问含 `方法一`/`方法二` 等价多解，`model_id` 取主解法核心模型，`secondary_models` 可补充另一核心模型（同领域且互异、至多 2 个），`solution_summary` 简洁概括主要路线。",
            "务必核对所附 PNG 题图/答案图与人教版准确教材节次，切勿在 `solution_summary` 中写入未在实图核实的对称性或几何性质。",
            *(
                ["本批题图/答案图已按 2×2 标注拼图 `SHEET_*.png` 打包，请严格按每题标注的象限 `[TL/TR/BL/BR]` 逐图核对。"]
                if uses_grid_sheets
                else []
            ),
            "",
        ]
        for a in grp:
            qid = int(a["qid"])
            sk = a["source_key"]
            e = exp_by_id[qid]
            scopes = native_original_scopes(e)
            stem_read = html_to_readable("\n".join(p.get("html") or "" for p in e.get("pages") or []))
            ans_read = html_to_readable(a.get("answer_html") or "")
            q_img_refs = [f"{lbl}={loc_by_label[uniq]}" for lbl, uniq in q_orig_keys[qid] if uniq in loc_by_label]
            ans_img_refs = [f"{stem}={loc_by_label[uniq]}" for stem, uniq in q_ans_keys[qid] if uniq in loc_by_label]
            lines.extend(
                [
                    f"## Q{qid} | {a.get('question_type') or ''} | {sk}",
                    f"- 章节：{a.get('chapter') or ''} / {a.get('lesson') or ''} | 必覆盖分问：{scopes}",
                    f"- 题图附件（按题面顺序）：{'；'.join(q_img_refs) if q_img_refs else '无'} | 答案图附件：{'；'.join(ans_img_refs) if ans_img_refs else '无'}",
                    f"- 题干：\n{stem_read}",
                    f"- 已审解答：\n{ans_read}",
                    "",
                ]
            )

        pkt = pub_cls / f"{jid}_packet.md"
        pkt.write_text("\n".join(lines), encoding="utf-8")
        files = [catalog_file, {"path": str(pkt.resolve()), "sha256": digest(pkt)}, *attach_imgs]
        sheet_hint = "（本批附有 2×2 标注拼图 SHEET_*.png，请按象限核图）" if uses_grid_sheets else ""
        prompt = (
            f"请根据附件《classify_catalog_dynamic.md》和《{pkt.name}》完成 {len(grp)} 道题的 Retrieval V2 分类{sheet_hint}，"
            f"返回单个严格 JSON 代码块，所有节点、模型、锚点、意图必须精确来自词表，每问显式提供 `taxonomy_intents` 数组。"
            f"请逐张核对所附 PNG 题图与准确教材节次（如最简二次根式归属 pep:8b:19.2），确保 `solution_summary` 严格忠实于实图与解答。"
        )
        jobs.append(
            TransportJob(
                job_id=jid,
                stage="classify",
                input_sha256=canonical_json_sha256(
                    {"jid": jid, "model": model, "files": [f["sha256"] for f in files]}
                ),
                model=model,
                prompt=prompt,
                files=files,
                fresh_conversation=True,
                metadata={"batch_id": jid, "qids": [int(a["qid"]) for a in grp]},
            )
        )
    return jobs


def hydrate_and_validate_classification(
    *,
    raw_entries: list[dict[str, Any]],
    ready_by_key: dict[str, dict[str, Any]],
    exp_by_id: dict[int, dict[str, Any]],
    verdicts_by_key: dict[str, dict[str, Any]],
    valid_curriculum_ids: set[str],
    binding_mode: str = "content",
    model_name: str = "gemini-neon-task",
) -> dict[str, Any]:
    """Strictly validate classification entries (zero silent filtering/truncation) and assemble final V2 sidecar."""
    models = load_models_catalogue()
    anchors = load_anchors_catalogue()

    seen_keys: set[str] = set()
    final_entries: list[dict[str, Any]] = []

    for ent in raw_entries:
        sk = str(ent.get("source_key") or "").strip()
        if sk not in ready_by_key:
            raise ValueError(f"Classification output contains unknown source_key: {sk!r}")
        if sk in seen_keys:
            raise ValueError(f"Duplicate classification entry for {sk}")
        seen_keys.add(sk)

        row = ready_by_key[sk]
        qid = int(row["qid"])
        if ent.get("qid") is not None and int(ent["qid"]) != qid:
            raise ValueError(f"{sk} classification qid mismatch: {ent.get('qid')} != {qid}")
        e = exp_by_id[qid]
        verdict = verdicts_by_key[sk]

        # Ensure classifier never mutated answer_html if echoed.
        if "solution_draft" in ent and isinstance(ent["solution_draft"], dict):
            if ent["solution_draft"].get("html") != row.get("answer_html"):
                raise ValueError(f"{sk} classifier attempted to alter frozen solution_draft.html")

        domain = str(ent.get("domain") or "").strip()
        if domain not in VALID_DOMAINS:
            raise ValueError(f"{sk} invalid domain {domain!r}; expected {sorted(VALID_DOMAINS)}")

        cls_status = str(ent.get("status") or "").strip()
        if cls_status not in VALID_STATUSES:
            raise ValueError(f"{sk} invalid status {cls_status!r}")

        # Conservative status floor: classifier can lower status, never raise above verdict max_status.
        max_status = verdict["max_status"]
        final_status = cls_status if STATUS_RANK[cls_status] <= STATUS_RANK[max_status] else max_status

        reasons: list[str] = list(verdict.get("reasons") or [])
        for r in ent.get("reasons") or []:
            rs = str(r).strip()
            if rs and rs not in reasons:
                reasons.append(rs)

        # Strict curriculum_nodes validation (zero silent dropping).
        raw_nodes = ent.get("curriculum_nodes")
        if not isinstance(raw_nodes, list):
            raise ValueError(f"{sk} curriculum_nodes must be a list")
        nodes: list[str] = []
        for nid in raw_nodes:
            ns = str(nid).strip()
            if ns not in valid_curriculum_ids:
                raise ValueError(f"{sk} unknown curriculum_node {ns!r} (refusing silent filter)")
            if ns in nodes:
                raise ValueError(f"{sk} duplicate curriculum_node {ns!r}")
            nodes.append(ns)

        # Strict parts validation & scope alignment (zero silent collapsing of multi-part questions).
        raw_parts = ent.get("parts")
        if not isinstance(raw_parts, list):
            raise ValueError(f"{sk} parts must be a list")
        if final_status == "usable" and not raw_parts:
            raise ValueError(f"{sk} usable profile requires non-empty parts")
        if len(raw_parts) > 50:
            raise ValueError(f"{sk} exceeds 50 parts ({len(raw_parts)})")

        native_scopes = native_original_scopes(e)
        allowed_scopes = {"整题", *native_scopes, *(s.split("·")[0] for s in native_scopes)}
        seen_part_scopes: set[str] = set()
        clean_parts: list[dict[str, Any]] = []

        for p in raw_parts:
            if not isinstance(p, dict):
                raise ValueError(f"{sk} malformed part object")
            scope = str(p.get("scope") or "").strip()
            m_lbl = re.fullmatch(r"(?:第)?[（(](\d+)[）)](?:问)?(·[①②③④⑤⑥⑦⑧⑨⑩])?", scope)
            if m_lbl:
                scope = f"第（{m_lbl.group(1)}）问" + (m_lbl.group(2) or "")
            if scope not in allowed_scopes:
                raise ValueError(f"{sk} invalid part scope {scope!r}; allowed={sorted(allowed_scopes)}")
            if scope in seen_part_scopes:
                raise ValueError(f"{sk} duplicate part scope {scope!r}")
            seen_part_scopes.add(scope)

            goal = str(p.get("goal") or "").strip()
            if goal not in VALID_GOALS:
                raise ValueError(f"{sk} {scope} invalid goal {goal!r}")
            if final_status == "usable" and goal == "unknown":
                raise ValueError(f"{sk} {scope} usable profile forbids goal='unknown'")

            mid = str(p.get("model_id") or "").strip()
            if mid not in models:
                raise ValueError(f"{sk} {scope} unknown model_id {mid!r}")
            m_info = models[mid]
            if m_info["domain"] != "mixed" and domain != "mixed" and m_info["domain"] != domain:
                raise ValueError(f"{sk} {scope} model {mid} domain={m_info['domain']} conflicts with domain={domain}")

            sec_raw = p.get("secondary_models")
            if sec_raw is None:
                sec_raw = []
            if not isinstance(sec_raw, list) or len(sec_raw) > 2:
                raise ValueError(f"{sk} {scope} secondary_models must be a list of 0..2 models")
            sec: list[str] = []
            for sm in sec_raw:
                sms = str(sm).strip()
                if sms not in models or sms == mid or sms == "composite_unassigned" or sms in sec:
                    raise ValueError(f"{sk} {scope} invalid secondary_model {sms!r}")
                sec.append(sms)

            summary = str(p.get("solution_summary") or "").strip()
            if not summary or len(summary) > 400:
                raise ValueError(f"{sk} {scope} solution_summary must be 1..400 chars (got {len(summary)})")

            if "taxonomy_intents" not in p or not isinstance(p["taxonomy_intents"], list):
                raise ValueError(f"{sk} {scope} must explicitly provide taxonomy_intents list (use [] if none)")
            intents: list[str] = []
            for ti in p["taxonomy_intents"]:
                tis = str(ti).strip()
                if tis not in VALID_TAXONOMY_INTENTS or tis in intents:
                    raise ValueError(f"{sk} {scope} invalid or duplicate taxonomy_intent {tis!r}")
                intents.append(tis)

            part_anchors_raw = p.get("anchors") or []
            if not isinstance(part_anchors_raw, list):
                raise ValueError(f"{sk} {scope} part anchors must be list of anchor IDs")
            part_anchors: list[str] = []
            for aid in part_anchors_raw:
                as_str = str(aid).strip()
                if as_str not in anchors:
                    raise ValueError(f"{sk} {scope} unknown anchor ID {as_str!r}")
                if as_str not in part_anchors:
                    part_anchors.append(as_str)

            clean_parts.append(
                {
                    "scope": scope,
                    "goal": goal,
                    "model_id": mid,
                    "secondary_models": sec,
                    "solution_summary": summary,
                    "anchors": part_anchors,
                    "variants": list(p.get("variants") or []),
                    "taxonomy_intents": intents,
                    "conditions": list(p.get("conditions") or []),
                    "routes": list(p.get("routes") or []),
                }
            )

        # For usable multi-part questions, verify every explicit native leaf scope is covered (no silent collapse).
        if final_status == "usable" and native_scopes != ["整题"]:
            missing_leaves = [s for s in native_scopes if s not in seen_part_scopes]
            if missing_leaves:
                raise ValueError(
                    f"{sk} usable multi-part question missing native leaf scopes: {missing_leaves} "
                    f"(got {sorted(seen_part_scopes)})"
                )

        if final_status != "usable" and not reasons:
            raise ValueError(f"{sk} non-usable status={final_status} requires explicit reasons")

        top_anchors: list[dict[str, Any]] = []
        if ent.get("anchors"):
            if not isinstance(ent["anchors"], list):
                raise ValueError(f"{sk} top-level anchors must be a list")
            for aobj in ent["anchors"]:
                if not isinstance(aobj, dict):
                    raise ValueError(f"{sk} top-level anchor item must be an object")
                aid = str(aobj.get("id") or "").strip()
                ascope = str(aobj.get("scope") or "").strip()
                arel = str(aobj.get("relation") or "").strip()
                if aid not in anchors:
                    raise ValueError(f"{sk} unknown top-level anchor id {aid!r}")
                if ascope not in seen_part_scopes:
                    raise ValueError(f"{sk} top-level anchor scope {ascope!r} not in parts {sorted(seen_part_scopes)}")
                if arel not in VALID_ANCHOR_RELATIONS:
                    raise ValueError(f"{sk} invalid top-level anchor relation {arel!r}")
                top_anchors.append({"id": aid, "scope": ascope, "relation": arel})

        provenance = f"{verdict['provenance_summary']}；分类模型={model_name}；规则={RULES_VERSION}"
        entry: dict[str, Any] = {
            "source_key": sk,
            **{k: e[k] for k in BINDINGS},
            "binding_mode": binding_mode,
            "profile_revision": int(e["profile_revision"]),
            "semantic_version": 2,
            "quality_version": 1,
            "status": final_status,
            "domain": domain,
            "reasons": reasons,
            "curriculum_nodes": nodes,
            "parts": clean_parts,
            "anchors": top_anchors,
            "provenance": provenance,
        }
        if row.get("answer_html") is not None:
            entry["solution_draft"] = {
                "html": row["answer_html"],
                "origin": verdict["origin"],
                "verification": verdict["verification"],
            }
        elif final_status == "usable":
            raise ValueError(f"{sk} usable entry cannot omit solution_draft")
        final_entries.append(entry)

    missing_keys = set(ready_by_key.keys()) - seen_keys
    if missing_keys:
        raise ValueError(f"Classification output missing source_keys: {sorted(missing_keys)[:10]}")

    return payload(final_entries)
