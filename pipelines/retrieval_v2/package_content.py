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
    pack_balanced_constrained,
    pack_labeled_pngs_for_job,
    render_approved_assets_to_png,
    sanitize_image_label,
)
from scopes import native_original_scopes
from symbolic_compare import (
    compare_symbolic_unordered_sets,
    extract_terminal_conclusion,
    parse_symbolic_math_branches,
    split_html_by_numbered_scopes,
)
from web_runner import MAX_ATTACHMENTS, TransportJob

RULES_VERSION = "package_v3_2026_12_21_r1"
MODELS_SEED_PATH = PROJECT / "content/retrieval.models.seed.json"
ANCHORS_SEED_PATH = PROJECT / "content/retrieval.anchors.seed.json"
SCHEMA_PATH = PROJECT / "content/retrieval.schema.json"
ANSWER_RULES_PATH = PIPE / "ANSWER_RULES_V2.md"
SKILL_RETRIEVAL_DOC = Path("D:/agent/skills/create-math-data-package/references/retrieval.md")

VALID_DOMAINS = frozenset({"geometry", "algebra", "statistics", "mixed"})
VALID_STATUSES = frozenset({"usable", "needs_review", "abstained"})
VALID_ATTRIBUTION_SOURCES = frozenset({"local_rule", "llm_inline", "llm_audit", "manual"})
PROOF_OR_DRAW_CUE_RE = re.compile(
    r"证明|求证|说明理由|为什么|画(?:出|图|一个)|作图|尺规作图|补全|猜想|探究|说明.*关系|判断.*并说明|略",
    re.S,
)
VOLUME_ORDER_LIST = ("7a", "7b", "8a", "8b", "9a", "9b")
_NODE_VOL_RE = re.compile(r"^pep:(7a|7b|8a|8b|9a|9b):")
_NODE_CH_RE = re.compile(r":(?:ch)?([1-9]|[12][0-9]|3[0-4])(?:\b|\.)")
DEFAULT_AUDIT_TEXT_BATCH_SIZE = 24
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


def load_models_seed_doc() -> dict[str, Any]:
    return read(MODELS_SEED_PATH)


def load_models_catalogue() -> dict[str, dict[str, Any]]:
    doc = load_models_seed_doc()
    return {m["id"]: m for m in doc["models"]}


def load_legacy_model_alias_map(models: dict[str, dict[str, Any]] | None = None) -> dict[str, str]:
    cat = models if models is not None else load_models_catalogue()
    aliases: dict[str, str] = {}
    for mid, m in cat.items():
        for la in m.get("legacy_aliases") or []:
            las = str(la).strip()
            if las and las not in cat:
                aliases[las] = mid
    return aliases


def resolve_model_entry(
    model_id: str,
    models: dict[str, dict[str, Any]],
    *,
    allow_legacy_alias: bool = True,
) -> tuple[str, dict[str, Any]] | None:
    mid = str(model_id or "").strip()
    if mid in models:
        return mid, models[mid]
    if allow_legacy_alias:
        amap = load_legacy_model_alias_map(models)
        if mid in amap:
            target = amap[mid]
            return target, models[target]
    return None


def load_goal_aliases() -> dict[str, str]:
    doc = load_models_seed_doc()
    aliases = dict(doc.get("goal_aliases") or {})
    if not aliases:
        aliases = {
            "find_length": "length",
            "find_angle": "angle",
            "find_area": "area",
            "find_perimeter": "perimeter",
            "find_coordinate": "coordinate",
            "max": "extremum",
            "maximize": "extremum",
            "min": "extremum",
            "minimize": "extremum",
            "min_area": "extremum",
            "min_perimeter": "extremum",
            "factor_identity": "factor",
        }
    return aliases


def normalize_goal(goal: str | None) -> str:
    g = str(goal or "").strip()
    return load_goal_aliases().get(g, g)


def model_label_zh(m: dict[str, Any]) -> str:
    return str(m.get("label_zh") or m.get("label") or m.get("id") or "")


def load_valid_taxonomy_intents(models: dict[str, dict[str, Any]] | None = None) -> set[str]:
    doc = load_models_seed_doc()
    intents = set(VALID_TAXONOMY_INTENTS)
    for ti in doc.get("taxonomy_intents") or []:
        s = str(ti).strip()
        if s:
            intents.add(s)
    cat = models if models is not None else {m["id"]: m for m in doc["models"]}
    for m in cat.values():
        for ti in m.get("default_taxonomy_intents") or []:
            s = str(ti).strip()
            if s:
                intents.add(s)
    return intents


def load_valid_goals(models: dict[str, dict[str, Any]] | None = None, *, canonical_only: bool = False) -> set[str]:
    doc = load_models_seed_doc()
    canon = {str(g).strip() for g in (doc.get("canonical_goals") or []) if str(g).strip()}
    if canonical_only and canon:
        return canon
    goals = set(VALID_GOALS) | canon | set((doc.get("goal_aliases") or {}).keys())
    cat = models if models is not None else {m["id"]: m for m in doc["models"]}
    for m in cat.values():
        for g in m.get("allowed_goals") or []:
            s = str(g).strip()
            if s:
                goals.add(s)
    return goals


def load_valid_technique_tags() -> set[str]:
    doc = load_models_seed_doc()
    tags = {str(t).strip() for t in (doc.get("technique_tags") or []) if str(t).strip()}
    if tags:
        return tags
    if SCHEMA_PATH.is_file():
        try:
            schema = read(SCHEMA_PATH)
            for t in (
                ((schema.get("definitions") or {}).get("technique_tag") or {}).get("enum")
                or ((schema.get("$defs") or {}).get("technique_tag") or {}).get("enum")
                or []
            ):
                s = str(t).strip()
                if s:
                    tags.add(s)
        except Exception:
            pass
    return tags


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


def build_combined_answer_rules_doc(
    dest: Path,
    *,
    inline_catalog_text: str | None = None,
) -> dict[str, str]:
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
    if inline_catalog_text:
        parts.extend(
            [
                "\n---\n",
                "## 附：随手归属微词表（可选字段 `draft_attribution`，零额外请求）",
                "请在每道题的 `answers[]` 对象中同步附加 `draft_attribution`：",
                '```json\n{"domain":"geometry|algebra|statistics|mixed","curriculum_nodes":["pep:..."],"parts":[{"scope":"整题","goal":"...","model_id":"...","secondary_models":[],"technique_tags":[],"solution_summary":"15-80字核心路线","anchors":[],"taxonomy_intents":[]}]}\n```',
                "所有 `curriculum_nodes`、`model_id`、`goal`、`taxonomy_intents` 必须严格来自下方微词表；不要在 `draft_attribution` 中写 `status` 或 `reasons`。",
                "",
                inline_catalog_text,
            ]
        )

    dest.parent.mkdir(parents=True, exist_ok=True)
    text = "\n".join(parts)
    dest.write_text(text, encoding="utf-8")
    return {"path": str(dest.resolve()), "sha256": digest(dest)}


def build_solve_jobs(
    *,
    work_dir: Path,
    model: str = "gemini-neon-task",
    curriculum_info: dict[str, Any] | None = None,
    include_draft_attribution: bool = False,
) -> list[TransportJob]:
    """Construct strict blind-solve TransportJobs from prepare_package_batch manifest (zero private leaks)."""
    work_dir = Path(work_dir).resolve()
    manifest = read(work_dir / "batches/manifest.json")
    inline_cat_text: str | None = None
    if include_draft_attribution and curriculum_info is not None:
        all_qs = [q for b in manifest for q in (b.get("questions") or [])]
        inline_cat_text = render_scoped_classify_catalog_text(
            curriculum_info=curriculum_info,
            items=all_qs,
        )
    rules_file = build_combined_answer_rules_doc(
        work_dir / "public/rules/answer_rules_combined.md",
        inline_catalog_text=inline_cat_text,
    )
    jobs: list[TransportJob] = []
    for batch in manifest:
        bid = batch["batch_id"]
        files = [rules_file, *batch["upload_files"]]
        if len(files) > MAX_ATTACHMENTS:
            raise ValueError(f"Solve batch {bid} exceeds {MAX_ATTACHMENTS} attachments ({len(files)})")
        inline_attr_line = (
            "\n9. 同步按附件末尾《随手归属微词表》为每题填写 `draft_attribution`（含 `domain`、`curriculum_nodes`、逐分问 `parts[]` 与 `taxonomy_intents`），节点与模型须精确命中词表；仍严禁输出 `origin/verification/status/provenance/reasons`。"
            if inline_cat_text
            else ""
        )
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
            f"{inline_attr_line}"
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
                metadata={"batch_id": bid, "qids": batch["qids"], "include_draft_attribution": bool(inline_cat_text)},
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
            **({"draft_attribution": a["draft_attribution"]} if a.get("draft_attribution") is not None else {}),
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


def _parse_blank_slot_symbolic_set(slot_html: str) -> tuple[list[tuple[Any, str]] | None, str]:
    """Parse one blank slot into exact symbolic (ParsedMath, unit) branches (handling '或' and '±')."""
    text_plain = html_to_readable(slot_html)
    if CONDITIONAL_OR_RE.search(text_plain):
        return None, "conditional_branch_text"
    alts = [a.strip() for a in re.split(r"\s*或\s*", slot_html) if a.strip()]
    if not alts:
        return None, "empty_slot"
    branches: list[tuple[Any, str]] = []
    for alt in alts:
        parsed = parse_symbolic_math_branches(
            alt,
            unit_canonical=UNIT_CANONICAL,
            unit_keys_desc=UNIT_KEYS_DESC,
        )
        if not parsed:
            return None, "unparseable_symbolic_atom"
        branches.extend(parsed)
    return branches, "ok"


def _compare_single_math_conclusion(
    *,
    blind_text: str,
    ref_text: str,
    stem_text: str,
) -> tuple[str, str, str]:
    """Compare two single-scope terminal mathematical expressions via exact SymPy symbolic parser."""
    if PROOF_OR_DRAW_CUE_RE.search(stem_text or "") or PROOF_OR_DRAW_CUE_RE.search(ref_text or ""):
        return "uncertain", "local_symbolic_guard", "含证明/作图/说理关键词，转独立核对"
    b_conc = extract_terminal_conclusion(blind_text)
    r_conc = extract_terminal_conclusion(ref_text)
    if not b_conc or not r_conc:
        return "uncertain", "local_symbolic_guard", "缺少可解析的独立最终数学结论，转独立核对"
    b_branches, b_err = _parse_blank_slot_symbolic_set(b_conc)
    r_branches, r_err = _parse_blank_slot_symbolic_set(r_conc)
    if b_branches is None or r_branches is None:
        return "uncertain", "local_symbolic_guard", f"最终结论超出精确符号白名单（{b_err}/{r_err}），转独立核对"
    verdict, basis = compare_symbolic_unordered_sets(b_branches, r_branches, stem_text=stem_text)
    return verdict, "local_symbolic_sympy", basis


def compare_question_reference(
    *,
    question_type: str,
    stem_text: str,
    scopes: list[str],
    blind_answer_html: str,
    reference_answer_html: str,
    stem_blank_count: int | None = None,
) -> dict[str, Any]:
    """Deterministic exact comparison (rational whitelist + zero-eval SymPy symbolic) against sealed reference.

    Returns per-scope verdicts in {'agree', 'conflict', 'uncertain'} with explicit basis.
    Never modifies blind_answer_html; strictly fails closed to 'uncertain' on proofs/prose/drawings/ambiguous forms.
    """
    ref = (reference_answer_html or "").strip()
    if not ref:
        return {"has_reference": False, "covered_scopes": [], "scope_verdicts": {}}

    # Multi-part per-scope exact symbolic alignment (only when both sides cleanly align by numbered scopes).
    if scopes != ["整题"]:
        blind_by_sc = split_html_by_numbered_scopes(blind_answer_html, scopes)
        ref_by_sc = split_html_by_numbered_scopes(ref, scopes)
        stem_by_sc = split_html_by_numbered_scopes(stem_text or "", scopes) or {}
        if not blind_by_sc or not ref_by_sc:
            return {
                "has_reference": True,
                "covered_scopes": list(scopes),
                "scope_verdicts": {
                    sc: {
                        "verdict": "uncertain",
                        "method": "local_whitelist",
                        "basis": "多小问参考无法按精确分问号一一对齐，本机不自动签发，转独立核对",
                    }
                    for sc in scopes
                },
            }
        scope_verdicts: dict[str, dict[str, Any]] = {}
        for sc in scopes:
            sc_stem = stem_by_sc.get(sc) or stem_text
            verdict, method, basis = _compare_single_math_conclusion(
                blind_text=blind_by_sc[sc],
                ref_text=ref_by_sc[sc],
                stem_text=sc_stem,
            )
            scope_verdicts[sc] = {"verdict": verdict, "method": method, "basis": basis}
        return {
            "has_reference": True,
            "covered_scopes": list(scopes),
            "scope_verdicts": scope_verdicts,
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
        used_symbolic = False
        for b_slot, r_slot, (bs, _), (rs, _) in zip(blind_slots, ref_slots, parsed_blind, parsed_ref):
            if bs is not None and rs is not None:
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
                continue

            # Exact SymPy symbolic fallback for algebraic/radical/coordinate/equation/inequality blanks.
            used_symbolic = True
            b_sym, b_err = _parse_blank_slot_symbolic_set(b_slot)
            r_sym, r_err = _parse_blank_slot_symbolic_set(r_slot)
            if b_sym is None or r_sym is None:
                return {
                    "has_reference": True,
                    "covered_scopes": ["整题"],
                    "scope_verdicts": {
                        "整题": {
                            "verdict": "uncertain",
                            "method": "local_fill_symbolic",
                            "basis": f"含非常规文本或不可安全符号解析片段（{b_err}/{r_err}），转独立核对",
                        }
                    },
                }
            s_verdict, s_basis = compare_symbolic_unordered_sets(b_sym, r_sym, stem_text=stem_text)
            if s_verdict != "agree":
                return {
                    "has_reference": True,
                    "covered_scopes": ["整题"],
                    "scope_verdicts": {
                        "整题": {
                            "verdict": s_verdict,
                            "method": "local_fill_symbolic",
                            "basis": s_basis,
                        }
                    },
                }
        return {
            "has_reference": True,
            "covered_scopes": ["整题"],
            "scope_verdicts": {
                "整题": {
                    "verdict": "agree",
                    "method": "local_fill_symbolic" if used_symbolic else "local_fill_whitelist",
                    "basis": (
                        f"全部 {len(blind_slots)} 空经精确符号等价验证完全一致"
                        if used_symbolic
                        else f"全部 {len(blind_slots)} 空精确有理数及单位完全一致"
                    ),
                }
            },
        }

    # Single-part pure calculation / simplification / equation questions: try exact symbolic terminal conclusion
    # comparison ONLY when neither stem nor reference has proof/draw/explain cues (strictly fail-closed).
    verdict, method, basis = _compare_single_math_conclusion(
        blind_text=html_to_readable(sol_html or blind_answer_html),
        ref_text=html_to_readable(ref_target),
        stem_text=stem_text,
    )
    return {
        "has_reference": True,
        "covered_scopes": ["整题"],
        "scope_verdicts": {
            "整题": {
                "verdict": verdict,
                "method": method,
                "basis": basis,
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
    data_dir: Path | None = None,
    approved_images_by_key: dict[str, list[str]] | None = None,
) -> tuple[list[TransportJob], dict[str, Any]]:
    """Build isolated multimodal secondary verification jobs ONLY for uncertain covered scopes (never alters blind HTML)."""
    work_dir = Path(work_dir).resolve()
    uncertain_tasks: list[dict[str, Any]] = []
    token_map: dict[str, str] = {}
    img_by_key_paths: dict[str, list[tuple[str, Path]]] = {}
    all_img_paths: list[Path] = []
    sha_by_path: dict[str, str] = {}

    def _resolve_approved_for_key(sk: str, exp: dict[str, Any]) -> list[tuple[str, Path]]:
        if sk in img_by_key_paths:
            return img_by_key_paths[sk]
        raw_paths: list[Path] = []
        if approved_images_by_key and sk in approved_images_by_key:
            raw_paths = [Path(p).resolve() for p in approved_images_by_key[sk] if Path(p).is_file()]
        elif exp.get("approved_images"):
            raw_paths = [Path(p).resolve() for p in (exp.get("approved_images") or []) if Path(p).is_file()]
        else:
            candidate_asset_dirs = []
            if data_dir is not None:
                candidate_asset_dirs.append(Path(data_dir).resolve() / "assets")
            candidate_asset_dirs.append(work_dir / "workspaces/W/assets")
            for rel in (exp.get("asset_hashes") or {}).keys():
                nm = Path(rel).name
                for adir in candidate_asset_dirs:
                    cand = adir / nm
                    if cand.is_file():
                        raw_paths.append(cand.resolve())
                        break
        by_name = {p.name: p for p in raw_paths}
        ah = exp.get("asset_hashes") or {}
        sha_by_name = {Path(rel).name: sha for rel, sha in ah.items()}
        ordered_rels = extract_ordered_page_assets(exp.get("pages") or [], ah)
        ordered: list[tuple[str, Path]] = []
        used: set[str] = set()
        for rel, lbl in ordered_rels:
            nm = Path(rel).name
            if nm in by_name and nm not in used:
                used.add(nm)
                rp = by_name[nm]
                ordered.append((lbl, rp))
                all_img_paths.append(rp)
                if nm in sha_by_name:
                    sha_by_path[str(rp)] = sha_by_name[nm]
        for p in raw_paths:
            if p.name not in used:
                used.add(p.name)
                ordered.append((f"fig{len(ordered) + 1}", p))
                all_img_paths.append(p)
                if p.name in sha_by_name:
                    sha_by_path[str(p)] = sha_by_name[p.name]
        img_by_key_paths[sk] = ordered
        return ordered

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
        resolved_imgs = _resolve_approved_for_key(sk, exp)
        fig_hashes = sorted((exp.get("asset_hashes") or {}).values()) if resolved_imgs else []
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
                    "image_count": len(resolved_imgs),
                    "compare_key": compute_compare_key(
                        source_key=sk,
                        scope=sc,
                        stem_digest=exp["content_digest"],
                        blind_html_sha256=blind["answer_html_sha256"],
                        reference_answer_sha256=hashlib.sha256(ref["reference_answer_html"].encode("utf-8")).hexdigest(),
                        figure_hashes=fig_hashes,
                    ),
                }
            )

    png_map = (
        render_approved_assets_to_png(
            all_img_paths,
            work_dir / "public/_img_png_cache",
            tmp_dir=work_dir / "tmp",
            asset_sha_by_path=sha_by_path,
        )
        if all_img_paths
        else {}
    )

    max_img_slots = MAX_ATTACHMENTS - 1  # 1 packet.md + up to 9 image/sheet attachments (<=36 figs)
    max_figs_per_job = max_img_slots * 4

    if all_img_paths:
        # Pack respecting both batch_size and unique-figure cap per verify job.
        chunks: list[list[dict[str, Any]]] = []
        cur: list[dict[str, Any]] = []
        cur_keys: set[str] = set()
        cur_figs = 0
        for t in uncertain_tasks:
            sk = t["source_key"]
            add_figs = 0 if sk in cur_keys else len(img_by_key_paths.get(sk) or [])
            if cur and (len(cur) >= batch_size or cur_figs + add_figs > max_figs_per_job):
                chunks.append(cur)
                cur, cur_keys, cur_figs = [], set(), 0
                add_figs = len(img_by_key_paths.get(sk) or [])
            cur.append(t)
            if sk not in cur_keys:
                cur_keys.add(sk)
                cur_figs += add_figs
        if cur:
            chunks.append(cur)
    else:
        chunks = balanced_chunks(uncertain_tasks, batch_size)

    jobs: list[TransportJob] = []
    verify_dir = work_dir / "private/verify_jobs"
    verify_dir.mkdir(parents=True, exist_ok=True)
    for b_idx, chunk in enumerate(chunks, 1):
        jid = f"verify_{b_idx:03d}"
        j_dir = verify_dir / jid

        labeled_pngs: list[tuple[str, Path]] = []
        seen_paths: dict[str, str] = {}
        tok_img_pairs: dict[str, list[tuple[str, str]]] = {}
        for t in chunk:
            sk = t["source_key"]
            tok = t["question_token"]
            if tok in tok_img_pairs:
                continue
            pairs: list[tuple[str, str]] = []
            used_lbls = {k for k, _ in labeled_pngs}
            for f_i, (lbl, rp) in enumerate(img_by_key_paths.get(sk) or [], 1):
                rendered = png_map.get(str(rp), rp)
                rkey = str(rendered.resolve())
                if rkey not in seen_paths:
                    safe_lbl = sanitize_image_label(lbl, fallback=f"fig{f_i}", max_len=24)
                    uniq = f"{tok}_{safe_lbl}"
                    if uniq in used_lbls:
                        uniq = f"{tok}_{safe_lbl}_{f_i}"
                    used_lbls.add(uniq)
                    seen_paths[rkey] = uniq
                    labeled_pngs.append((uniq, rendered))
                pairs.append((lbl, seen_paths[rkey]))
            tok_img_pairs[tok] = pairs

        attach_imgs, loc_by_label = (
            pack_labeled_pngs_for_job(
                labeled_pngs=labeled_pngs,
                out_dir=j_dir,
                max_attachments=max_img_slots,
            )
            if labeled_pngs
            else ([], {})
        )

        lines = [
            "# 独立盲解答案二次等价核对任务",
            "仅判定每项冻结盲解结论与原卷参考是否数学等价，**严禁改写或重写解答 HTML**。",
            *(
                ["本批附有对应题图 PNG（或 2×2 拼图 SHEET_*.png），核对几何/图像/标志题时必须结合实图判定。"]
                if attach_imgs
                else []
            ),
            '仅返回严格 JSON：`{"items":[{"question_token":"x1","scope":"整题","verdict":"agree|conflict|uncertain","basis":"..."}]}`',
            "",
        ]
        for t in chunk:
            tok = t["question_token"]
            img_refs = [f"{lbl}={loc_by_label[uniq]}" for lbl, uniq in tok_img_pairs.get(tok, []) if uniq in loc_by_label]
            lines.extend(
                [
                    f"## {tok} | {t['scope']}",
                    *(["- 题图附件：" + "；".join(img_refs)] if img_refs else []),
                    f"- 题干：\n{t['stem_text']}",
                    f"- 已冻结盲解：\n{t['blind_answer_text']}",
                    f"- 原卷参考：\n{t['reference_text']}",
                    "",
                ]
            )
        pfile = verify_dir / f"{jid}_packet.md"
        pfile.write_text("\n".join(lines), encoding="utf-8")
        files = [{"path": str(pfile.resolve()), "sha256": digest(pfile)}, *attach_imgs]
        img_note = "（附有题图 PNG/拼图，请核图判定）" if attach_imgs else ""
        prompt = (
            f"请阅读附件 {pfile.name}{img_note}，逐项判定冻结盲解与原卷参考的数学一致性。"
            f"只输出严格 JSON：`{{\"items\":[{{\"question_token\":\"...\",\"scope\":\"...\",\"verdict\":\"agree|conflict|uncertain\",\"basis\":\"...\"}}]}}`，"
            f"禁止返回未知字段，禁止改写解答。"
        )
        jobs.append(
            TransportJob(
                job_id=jid,
                stage="verify_ref",
                input_sha256=canonical_json_sha256(
                    {"jid": jid, "model": model, "files": [f["sha256"] for f in files]}
                ),
                model=model,
                prompt=prompt,
                files=files,
                fresh_conversation=True,
                metadata={
                    "expected_pairs": [(t["question_token"], t["scope"]) for t in chunk],
                    "image_attachment_count": len(attach_imgs),
                },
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

def _infer_target_volumes_for_items(
    items: list[dict[str, Any]],
    preclassify_by_key: dict[str, dict[str, Any]] | None = None,
) -> set[str]:
    """Infer PEP volume keys (7a..9b) from package course_id/source_key/chapter/lesson/preclassify hints."""
    vols: set[str] = set()
    vol_cues = (
        (re.compile(r"(?:g7|七年级|初一).*(?:term1|上|7a)|(?<![a-z0-9])7a(?![a-z0-9])", re.I), "7a"),
        (re.compile(r"(?:g7|七年级|初一).*(?:term2|下|7b)|(?<![a-z0-9])7b(?![a-z0-9])", re.I), "7b"),
        (re.compile(r"(?:g8|八年级|初二).*(?:term1|上|8a)|(?<![a-z0-9])8a(?![a-z0-9])", re.I), "8a"),
        (re.compile(r"(?:g8|八年级|初二).*(?:term2|下|8b)|(?<![a-z0-9])8b(?![a-z0-9])", re.I), "8b"),
        (re.compile(r"(?:g9|九年级|初三).*(?:term1|上|9a)|(?<![a-z0-9])9a(?![a-z0-9])", re.I), "9a"),
        (re.compile(r"(?:g9|九年级|初三).*(?:term2|下|9b)|(?<![a-z0-9])9b(?![a-z0-9])", re.I), "9b"),
    )
    for item in items:
        blob = " ".join(
            str(item.get(k) or "") for k in ("source_key", "course_id", "chapter", "lesson")
        )
        for rx, v in vol_cues:
            if rx.search(blob):
                vols.add(v)
        # Bare Chinese short markers: 七上/七下/八上/八下/九上/九下
        for ch_tag, v in (("七上", "7a"), ("七下", "7b"), ("八上", "8a"), ("八下", "8b"), ("九上", "9a"), ("九下", "9b")):
            if ch_tag in blob:
                vols.add(v)
        # Explicit PEP chapter number range inference (e.g. 第16章 -> 8a, 第20章 -> 8b)
        for m_ch in re.finditer(r"第\s*(\d{1,2})\s*章", blob):
            ch_n = int(m_ch.group(1))
            if 1 <= ch_n <= 6:
                vols.add("7a")
            elif 7 <= ch_n <= 12:
                vols.add("7b")
            elif 13 <= ch_n <= 18:
                vols.add("8a")
            elif 19 <= ch_n <= 24:
                vols.add("8b")
            elif 25 <= ch_n <= 29:
                vols.add("9a")
            elif 30 <= ch_n <= 34:
                vols.add("9b")
        if preclassify_by_key:
            pc = preclassify_by_key.get(str(item.get("source_key") or "")) or {}
            for nid in pc.get("curriculum_nodes") or pc.get("candidate_curriculum_nodes") or []:
                m_nid = re.match(r"^pep:([789][ab]):", str(nid))
                if m_nid:
                    vols.add(m_nid.group(1))

    if not vols:
        return set()
    # Include immediate prerequisite volume so review/bridging questions always have legal nodes.
    expanded = set(vols)
    for v in list(vols):
        idx = VOLUME_ORDER_LIST.index(v)
        if idx > 0:
            expanded.add(VOLUME_ORDER_LIST[idx - 1])
    return expanded


def render_scoped_classify_catalog_text(
    *,
    curriculum_info: dict[str, Any],
    items: list[dict[str, Any]] | None = None,
    preclassify_by_key: dict[str, dict[str, Any]] | None = None,
    scoped: bool = True,
    include_allowed_goals: bool = True,
) -> str:
    """Render full or volume-scoped Retrieval V3 classification catalog (~6-10 KB when scoped)."""
    models = load_models_catalogue()
    anchors = load_anchors_catalogue()
    valid_goals = load_valid_goals(models, canonical_only=True)
    valid_intents = load_valid_taxonomy_intents(models)
    tech_tags = load_valid_technique_tags()

    target_vols = _infer_target_volumes_for_items(items or [], preclassify_by_key) if scoped else set()
    hierarchy = [
        h
        for h in (curriculum_info.get("hierarchy") or [])
        if str(h.get("kind") or "").strip().lower() not in ("edition", "volume")
    ]
    if target_vols:
        filtered_nodes = [
            h
            for h in hierarchy
            if str(h.get("volume") or "").strip().lower() in target_vols
            or any(str(h.get("id") or "").startswith(f"pep:{v}:") for v in target_vols)
        ]
        # Never produce an empty node table if hierarchy uses non-standard volume tags.
        selected_nodes = filtered_nodes if filtered_nodes else hierarchy
    else:
        selected_nodes = hierarchy

    scope_desc = (
        f"按册次裁剪（{','.join(sorted(target_vols))}，{len(selected_nodes)}/{len(hierarchy)} 项）"
        if target_vols and len(selected_nodes) < len(hierarchy)
        else f"全六册动态导出（共 {len(selected_nodes)} 项）"
    )
    lines = [
        f"# Retrieval V3 动态分类词表（规则版本：{RULES_VERSION}）",
        f"- curriculum_nodes_sha256: `{curriculum_info['nodes_sha256']}` | {scope_desc}",
        f"- models_count: `{len(models)}` | anchors_count: `{len(anchors)}`",
        "",
        "## 分类、预检与摘要核对红线",
        "- 含题图/答案图的题目必须逐张查看所附 PNG，编写 `solution_summary` 时严禁编造或沿用未在实图中核实的图形性质（如把非中心对称标志误称“中心对称干扰项”）。",
        "- 凡卡片附带 `预检告警（preflight_audit）` 时，必须逐项核实；若确认存在题干残缺、图题矛盾、数据错漏、多问缺失或答案硬错，严禁标 `usable`，必须标 `needs_review` 并在 `reasons` 写明具体缺陷。",
        "- 教材节点须核准人教版实际节次：如八下“最简二次根式”概念与化简归属 `pep:8b:19.2`（兼考 √(a²)=|a| 可并标 `pep:8b:19.1`），八上十字相乘法可补标 `pep:8a:ch17:reading0`。",
        "",
        "## 允许领域（domain）",
        "- `geometry`、`algebra`、`statistics`、`mixed`",
        "",
        "## 允许分问目标（goal）",
        "- " + "、".join(f"`{g}`" for g in sorted(valid_goals)),
        "",
        "## 允许词条意图（taxonomy_intents，每问显式填数组，不声明请填 `[]`）",
        "- " + "、".join(f"`{t}`" for t in sorted(valid_intents)),
    ]
    if tech_tags:
        lines.extend(
            [
                "",
                "## 允许微观技法标签（technique_tags，可选数组）",
                "- " + "、".join(f"`{t}`" for t in sorted(tech_tags)),
            ]
        )
    def _format_model_line(mid: str, m: dict[str, Any]) -> str:
        extra = f" | tk={m['task_kind']}" if m.get("task_kind") else ""
        goals_part = (
            f" | goals=[{','.join(m['allowed_goals'])}]"
            if (include_allowed_goals and m.get("allowed_goals"))
            else ""
        )
        return f"- `{mid}` ({m['domain']}{extra}{goals_part}): {model_label_zh(m)}"

    if target_vols:
        priority_models: list[tuple[str, dict[str, Any]]] = []
        fallback_models: list[tuple[str, dict[str, Any]]] = []
        for mid, m in sorted(models.items()):
            hints = m.get("curriculum_node_hints") or []
            if any(
                (mv := _NODE_VOL_RE.match(str(h))) is not None and mv.group(1) in target_vols
                for h in hints
            ):
                priority_models.append((mid, m))
            else:
                fallback_models.append((mid, m))
        if priority_models and fallback_models:
            lines.extend(["", f"## 当前册次优先模型（{len(priority_models)} 项，匹配册次 {','.join(sorted(target_vols))}）"])
            for mid, m in priority_models:
                lines.append(_format_model_line(mid, m))
            lines.extend(["", f"## 跨册备用模型（{len(fallback_models)} 项，仅当题干确属跨册复习或前修知识时选用）"])
            for mid, m in fallback_models:
                lines.append(_format_model_line(mid, m))
        else:
            lines.extend(["", f"## 核心模型清单（{len(models)} 项）"])
            for mid, m in sorted(models.items()):
                lines.append(_format_model_line(mid, m))
    else:
        lines.extend(["", f"## 核心模型清单（{len(models)} 项）"])
        for mid, m in sorted(models.items()):
            lines.append(_format_model_line(mid, m))
    lines.extend(["", f"## 教材锚点清单（{len(anchors)} 项）"])
    for aid, a in sorted(anchors.items()):
        lines.append(f"- `{aid}`: {a['title']} — {a['boundary']}")
    lines.extend(["", f"## 教材节点清单（{scope_desc}）"])
    for h in selected_nodes:
        lines.append(f"- `{h['id']}` ({h.get('volume') or ''}/{h.get('kind') or ''}): {h['path_zh']}")
    return "\n".join(lines)


def build_dynamic_classify_catalog(
    *,
    curriculum_info: dict[str, Any],
    dest: Path,
    include_allowed_goals: bool = True,
) -> dict[str, str]:
    """Generate versioned dynamic classification catalog (full 6-vol nodes + live models + anchors)."""
    text = render_scoped_classify_catalog_text(
        curriculum_info=curriculum_info,
        scoped=False,
        include_allowed_goals=include_allowed_goals,
    )
    dest.parent.mkdir(parents=True, exist_ok=True)
    dest.write_text(text, encoding="utf-8")
    return {"path": str(dest.resolve()), "sha256": digest(dest)}


def build_scoped_classify_catalog(
    *,
    curriculum_info: dict[str, Any],
    items: list[dict[str, Any]],
    dest: Path,
    preclassify_by_key: dict[str, dict[str, Any]] | None = None,
    include_allowed_goals: bool = True,
) -> dict[str, str]:
    """Generate compact grade/chapter-scoped micro-catalog (~6-10 KB) for classify_audit / inline solve."""
    text = render_scoped_classify_catalog_text(
        curriculum_info=curriculum_info,
        items=items,
        preclassify_by_key=preclassify_by_key,
        scoped=True,
        include_allowed_goals=include_allowed_goals,
    )
    dest.parent.mkdir(parents=True, exist_ok=True)
    dest.write_text(text, encoding="utf-8")
    return {"path": str(dest.resolve()), "sha256": digest(dest)}


def triage_attribution_with_preclassify(
    *,
    ready_answers: list[dict[str, Any]],
    exp_by_id: dict[int, dict[str, Any]],
    verdicts_by_key: dict[str, dict[str, Any]],
    valid_curriculum_ids: set[str],
    preclassify_by_key: dict[str, dict[str, Any]] | None = None,
    preflight_by_key: dict[str, dict[str, Any]] | None = None,
    tikz_pngs_by_key: dict[str, list[dict[str, Any]]] | None = None,
    semantic_version: int = 2,
    curriculum_kind_by_id: dict[str, str] | None = None,
    consensus_min_score: float = 0.62,
    consensus_min_margin: float = 0.08,
    mega_bucket_models: frozenset[str] = frozenset(
        {"polynomial_operations", "multiplication_identity", "fraction_operations", "radical_operations", "composite_unassigned"}
    ),
) -> dict[str, Any]:
    """Gate attribution between zero-LLM auto-accept and focused `classify_audit`.

    Auto-accepts ONLY under strict safety invariants (zero preflight hard/soft flags, zero new TikZ
    figures, verdict max_status == 'usable', zero answer soft_warnings, full strict V3/V2 schema
    hydration pass, non-empty teachable curriculum_nodes, primary model NOT in mega-buckets/unassigned,
    < 3 parts) via TWO strictly calibrated paths:
      (a) High-Confidence Preclassify (`pc_conf == 'high'`, `pc_needs_llm is not True`, no images)
          agreeing with `draft_attribution` (or providing complete high-confidence parts when absent).
      (b) Double-Independent Consensus (requires inline multimodal Gemini `solve` `draft_attribution`):
          `pc_conf in {'high', 'medium'}` AND Rust `preclassify` independently predicts the EXACT SAME
          `domain` AND EXACT SAME `top_1 model_id` on EVERY part with `confidence_score >= consensus_min_score`
          (`0.62`), `margin >= consensus_min_margin` (`0.08`), and `curriculum_nodes` overlap > 0.
    """
    ready_by_key = {a["source_key"]: a for a in ready_answers}
    pre_map = preclassify_by_key or {}
    pf_map = preflight_by_key or {}
    tikz_map = tikz_pngs_by_key or {}

    auto_accepted_entries: list[dict[str, Any]] = []
    needs_audit_answers: list[dict[str, Any]] = []
    audit_reasons_by_key: dict[str, list[str]] = {}
    auto_accept_paths: Counter[str] = Counter()

    def _pc_part_score_margin(pp: dict[str, Any], pc_obj: dict[str, Any]) -> tuple[float, float]:
        mc = pp.get("model_candidates") or []
        if pp.get("confidence_score") is not None:
            s1 = float(pp["confidence_score"])
        elif mc and isinstance(mc[0], dict) and mc[0].get("score") is not None:
            s1 = float(mc[0]["score"])
        else:
            s1 = float(pc_obj.get("confidence_score") or 0.0)
        if pp.get("margin") is not None:
            mg = float(pp["margin"])
        elif len(mc) >= 2 and isinstance(mc[0], dict) and isinstance(mc[1], dict):
            mg = float(mc[0].get("score") or 0.0) - float(mc[1].get("score") or 0.0)
        elif len(mc) == 1:
            mg = s1
        else:
            mg = 0.0
        return s1, mg

    for a in ready_answers:
        sk = a["source_key"]
        qid = int(a["qid"])
        reasons: list[str] = []

        pf = pf_map.get(sk) or {}
        if pf.get("hard_flags"):
            reasons.append("preflight_hard_flags")
        if pf.get("soft_flags"):
            reasons.append("preflight_soft_flags")
        if tikz_map.get(sk):
            reasons.append("has_new_tikz_figure")
        if a.get("soft_warnings"):
            reasons.append("answer_soft_warnings")

        verdict = verdicts_by_key.get(sk) or {}
        if verdict.get("max_status") != "usable":
            reasons.append(f"verdict_not_usable:{verdict.get('max_status')}")

        draft_attr = a.get("draft_attribution")
        pc = pre_map.get(sk) or {}
        pc_conf = str(pc.get("confidence_band") or pc.get("confidence") or "").strip().lower()
        pc_needs_llm = pc.get("needs_llm")

        def _preclassify_parts_to_raw(pc_obj: dict[str, Any]) -> list[dict[str, Any]]:
            out_p: list[dict[str, Any]] = []
            for pp in pc_obj.get("parts") or []:
                if not isinstance(pp, dict):
                    continue
                mid = str(pp.get("suggested_model_id") or pp.get("model_id") or "").strip()
                goal = normalize_goal(pp.get("suggested_goal") or pp.get("goal") or "")
                summary = str(pp.get("solution_summary") or "").strip()
                if not summary:
                    m_info = load_models_catalogue().get(mid)
                    summary = f"依据局部结构与同型近邻共识归属{model_label_zh(m_info)}（目标：{goal}）。" if m_info else ""
                out_p.append(
                    {
                        "scope": str(pp.get("scope") or "整题"),
                        "goal": goal,
                        "model_id": mid,
                        "secondary_models": list(pp.get("suggested_secondary_models") or pp.get("secondary_models") or []),
                        "solution_summary": summary,
                        "anchors": list(pp.get("anchors") or []),
                        "taxonomy_intents": list(pp.get("suggested_taxonomy_intents") or pp.get("taxonomy_intents") or []),
                        "technique_tags": list(pp.get("suggested_technique_tags") or pp.get("technique_tags") or []),
                        "part_curriculum_nodes": list(pp.get("suggested_part_curriculum_nodes") or pp.get("part_curriculum_nodes") or []),
                        "attribution_source": "local_rule",
                    }
                )
            return out_p

        candidate_raw: dict[str, Any] | None = None
        accepted_via: str | None = None

        if not reasons:
            if not pc:
                reasons.append("no_preclassify_signal")
            elif isinstance(draft_attr, dict):
                candidate_raw = {
                    "qid": qid,
                    "source_key": sk,
                    "status": "usable",
                    "reasons": [],
                    **draft_attr,
                    "attribution_source": "llm_inline",
                }
                pc_domain = str(pc.get("domain") or "").strip()
                da_domain = str(draft_attr.get("domain") or "").strip()
                pc_nodes = {str(n).strip() for n in (pc.get("curriculum_nodes") or []) if str(n).strip()}
                da_nodes = {str(n).strip() for n in (draft_attr.get("curriculum_nodes") or []) if str(n).strip()}
                pc_parts = [pp for pp in (pc.get("parts") or []) if isinstance(pp, dict)]
                da_parts = [dp for dp in (draft_attr.get("parts") or []) if isinstance(dp, dict)]

                # Path (a): High-confidence preclassify agreement (no images, needs_llm != True).
                path_a_errs: list[str] = []
                if pc.get("has_images"):
                    path_a_errs.append("preclassify_has_images")
                if pc_needs_llm is True:
                    path_a_errs.append("preclassify_needs_llm")
                if pc_conf != "high":
                    path_a_errs.append(f"preclassify_not_high:{pc_conf or 'missing'}")
                if pc_domain and da_domain and pc_domain != da_domain and "mixed" not in (pc_domain, da_domain):
                    path_a_errs.append(f"preclassify_domain_disagree:{pc_domain}!={da_domain}")
                pc_models = {
                    str(pp.get("suggested_model_id") or pp.get("model_id") or "").strip()
                    for pp in pc_parts
                    if str(pp.get("suggested_model_id") or pp.get("model_id") or "").strip()
                }
                if pc.get("model_id"):
                    pc_models.add(str(pc["model_id"]))
                da_models = {str(dp.get("model_id") or "").strip() for dp in da_parts if str(dp.get("model_id") or "").strip()}
                band_tag = pc_conf or "missing"
                if pc_models and da_models and not (pc_models & da_models):
                    path_a_errs.append(f"preclassify_{band_tag}_model_disagree:{sorted(pc_models)}!={sorted(da_models)}")
                if not da_nodes:
                    path_a_errs.append("empty_curriculum_nodes")
                elif pc_nodes and not (pc_nodes & da_nodes):
                    path_a_errs.append(f"preclassify_{band_tag}_curriculum_disagree")

                # Path (b): Double-Independent Consensus (high/medium preclassify + multimodal solve inline draft).
                path_b_ok = False
                if path_a_errs and pc_conf in ("high", "medium") and pc_domain and da_domain == pc_domain and da_nodes and (pc_nodes & da_nodes) and pc_parts and da_parts:
                    pc_by_scope = {str(pp.get("scope") or "整题").strip(): pp for pp in pc_parts}
                    da_by_scope = {str(dp.get("scope") or "整题").strip(): dp for dp in da_parts}
                    if set(pc_by_scope.keys()) == set(da_by_scope.keys()):
                        all_parts_agree = True
                        for sc_k, pp in pc_by_scope.items():
                            pc_top1 = str(pp.get("suggested_model_id") or pp.get("model_id") or "").strip()
                            da_mid = str(da_by_scope[sc_k].get("model_id") or "").strip()
                            s1, mg = _pc_part_score_margin(pp, pc)
                            if (
                                not pc_top1
                                or pc_top1 != da_mid
                                or s1 < consensus_min_score
                                or mg < consensus_min_margin
                            ):
                                all_parts_agree = False
                                break
                        path_b_ok = all_parts_agree

                if not path_a_errs:
                    accepted_via = "high_preclassify"
                elif path_b_ok:
                    accepted_via = "double_consensus"
                else:
                    reasons.extend(path_a_errs)
            else:
                # No inline draft_attribution: strictly require Path (a) high-confidence preclassify.
                if pc.get("has_images"):
                    reasons.append("preclassify_has_images")
                if pc_needs_llm is True:
                    reasons.append("preclassify_needs_llm")
                if pc_conf != "high":
                    reasons.append(f"preclassify_not_high:{pc_conf or 'missing'}")
                if not reasons and pc.get("parts") and pc.get("curriculum_nodes"):
                    candidate_raw = {
                        "qid": qid,
                        "source_key": sk,
                        "domain": pc.get("domain"),
                        "curriculum_nodes": list(pc.get("curriculum_nodes") or []),
                        "status": "usable",
                        "reasons": [],
                        "parts": _preclassify_parts_to_raw(pc),
                        "attribution_source": "local_rule",
                    }
                    accepted_via = "high_preclassify"
                elif not reasons:
                    reasons.append("preclassify_incomplete_for_auto_accept")

        if not reasons and candidate_raw is not None:
            # Check non-empty curriculum_nodes, mega-bucket, or complex multi-part guard.
            cand_parts = candidate_raw.get("parts") or []
            if not (candidate_raw.get("curriculum_nodes") or []):
                reasons.append("empty_curriculum_nodes")
            elif any(str(p.get("model_id") or "") in mega_bucket_models for p in cand_parts if isinstance(p, dict)):
                reasons.append("mega_bucket_or_unassigned_model")
            elif len(cand_parts) >= 3:
                reasons.append("complex_multipart_3plus")

        if not reasons and candidate_raw is not None:
            try:
                hydrate_and_validate_classification(
                    raw_entries=[candidate_raw],
                    ready_by_key={sk: ready_by_key[sk]},
                    exp_by_id=exp_by_id,
                    verdicts_by_key={sk: verdict},
                    valid_curriculum_ids=valid_curriculum_ids,
                    semantic_version=semantic_version,
                    curriculum_kind_by_id=curriculum_kind_by_id,
                )
            except Exception as exc:
                reasons.append(f"hydration_failed:{exc}")

        if reasons:
            needs_audit_answers.append(a)
            audit_reasons_by_key[sk] = reasons
        else:
            assert candidate_raw is not None
            auto_accepted_entries.append(candidate_raw)
            auto_accept_paths[accepted_via or "high_preclassify"] += 1

    return {
        "auto_accepted_entries": auto_accepted_entries,
        "needs_audit_answers": needs_audit_answers,
        "audit_reasons_by_key": audit_reasons_by_key,
        "stats": {
            "total": len(ready_answers),
            "auto_accepted": len(auto_accepted_entries),
            "auto_accept_paths": dict(auto_accept_paths),
            "needs_audit": len(needs_audit_answers),
            "reason_counts": dict(Counter(r.split(":")[0] for rs in audit_reasons_by_key.values() for r in rs)),
        },
    }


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
    preflight_by_key: dict[str, dict[str, Any]] | None = None,
    scoped_catalog: bool = False,
    audit_mode: bool = False,
    preclassify_by_key: dict[str, dict[str, Any]] | None = None,
    audit_reasons_by_key: dict[str, list[str]] | None = None,
    include_allowed_goals: bool = True,
) -> list[TransportJob]:
    """Pack dynamic classification / classify_audit jobs supporting preflight injection, scoped catalog & 2x2 grid sheets."""
    if not ready_answers:
        return []
    work_dir = Path(work_dir).resolve()
    pub_cls = work_dir / "public/classify"
    pub_cls.mkdir(parents=True, exist_ok=True)
    if scoped_catalog:
        catalog_file = build_scoped_classify_catalog(
            curriculum_info=curriculum_info,
            items=ready_answers,
            dest=pub_cls / "classify_catalog_scoped.md",
            preclassify_by_key=preclassify_by_key,
            include_allowed_goals=include_allowed_goals,
        )
    else:
        catalog_file = build_dynamic_classify_catalog(
            curriculum_info=curriculum_info,
            dest=pub_cls / "classify_catalog_dynamic.md",
            include_allowed_goals=include_allowed_goals,
        )
    effective_text_batch_size = (
        DEFAULT_AUDIT_TEXT_BATCH_SIZE if (audit_mode and text_batch_size == 12) else text_batch_size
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

    t_cap = max(1, effective_text_batch_size)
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

        pf_map = preflight_by_key or {}
        pc_map = preclassify_by_key or {}
        ar_map = audit_reasons_by_key or {}
        catalog_name = Path(catalog_file["path"]).name
        mode_title = "Retrieval V3 精审归属批次" if audit_mode else "Retrieval V2 分类批次"
        lines = [
            f"# {mode_title} {jid}（共 {len(grp)} 题）",
            "请严格依据动态词表输出单个 JSON：`{\"batch_id\":\"...\",\"entries\":[{\"qid\":1,\"source_key\":\"...\",\"domain\":\"...\",\"curriculum_nodes\":[],\"status\":\"usable|needs_review|abstained\",\"reasons\":[],\"parts\":[{\"scope\":\"...\",\"goal\":\"...\",\"model_id\":\"...\",\"secondary_models\":[],\"part_curriculum_nodes\":[],\"technique_tags\":[],\"solution_summary\":\"...\",\"anchors\":[],\"variants\":[],\"taxonomy_intents\":[]}]}]}`。",
            "严禁篡改解答、严禁将多小问折叠成整题、严禁编造不在词表中的节点/模型/意图；无匹配教材节点时用 `[]` 并给具体 `reasons`。",
            "若一道多问综合题跨多个册次（如同时含 `pep:8a:*` 与 `pep:8b:*`），请在各分问显式填写 `part_curriculum_nodes`（取自整题 `curriculum_nodes` 对应子集）以防单问被误判为跨册；单册题可省略或填 `[]`。",
            "若某题附有 `预检告警（preflight_audit）`，必须逐条核验：凡确认存在题干残缺、图题不符、条件矛盾或解答硬错者，严禁判为 `usable`，必须标 `needs_review` 并写入明确 `reasons`。",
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
            pf_rec = pf_map.get(sk) or {}
            hard_f = list(pf_rec.get("hard_flags") or [])
            soft_f = list(pf_rec.get("soft_flags") or [])
            pf_lines: list[str] = []
            if scopes == ["整题"] and re.search(r"[（(]\s*1\s*[）)]", stem_read):
                pf_lines.append(
                    "- 【分问硬红线】本题系统合法分问仅有 `['整题']`（题干中的 `(1)/(2)` 位于公式内部而非独立小问），"
                    "禁止拆分公式编号为多问，`parts` 必须且仅能输出单条 `\"scope\":\"整题\"`！"
                )
            if hard_f or soft_f:
                pf_lines.append(
                    f"- 预检告警（preflight_audit）：hard={hard_f} | soft={soft_f}（若核实属实请判 needs_review 并填具体 reasons）"
                )
            if sk in ar_map and ar_map[sk]:
                pf_lines.append(f"- 精审触发原因：{ar_map[sk]}")
            if sk in pc_map and pc_map[sk]:
                pc = pc_map[sk]
                top_nodes = [
                    nc.get("node_id") for nc in (pc.get("node_candidates") or [])[:5] if isinstance(nc, dict)
                ] or list(pc.get("curriculum_nodes") or [])
                part_hints = []
                for pp in pc.get("parts") or []:
                    if not isinstance(pp, dict):
                        continue
                    mcands = [mc.get("model_id") for mc in (pp.get("model_candidates") or [])[:6] if isinstance(mc, dict)]
                    part_hints.append(
                        f"{pp.get('scope')}:{pp.get('suggested_model_id') or pp.get('model_id')}"
                        f"(goal={pp.get('suggested_goal') or pp.get('goal')},cand={mcands})"
                    )
                pf_lines.append(
                    f"- 本地预归属参考（仅供参考，以题干/解答/实图为准）：band={pc.get('confidence_band') or pc.get('confidence')}, "
                    f"domain={pc.get('domain')}, node_candidates={top_nodes}, parts={part_hints or pc.get('top_models')}"
                )
            if isinstance(a.get("draft_attribution"), dict):
                da = a["draft_attribution"]
                pf_lines.append(
                    f"- 求解阶段初稿归属（仅供参考，核误请纠偏）：domain={da.get('domain')}, "
                    f"nodes={da.get('curriculum_nodes')}, parts={[(p.get('scope'), p.get('goal'), p.get('model_id')) for p in (da.get('parts') or []) if isinstance(p, dict)]}"
                )
            lines.extend(
                [
                    f"## Q{qid} | {a.get('question_type') or ''} | {sk}",
                    f"- 章节：{a.get('chapter') or ''} / {a.get('lesson') or ''} | 必覆盖分问：{scopes}",
                    f"- 题图附件（按题面顺序）：{'；'.join(q_img_refs) if q_img_refs else '无'} | 答案图附件：{'；'.join(ans_img_refs) if ans_img_refs else '无'}",
                    *pf_lines,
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
            f"请根据附件《{catalog_name}》和《{pkt.name}》完成 {len(grp)} 道题的 Retrieval 归属判定{sheet_hint}，"
            f"返回单个严格 JSON 代码块，所有节点、模型、锚点、意图必须精确来自词表，每问显式提供 `taxonomy_intents` 数组。"
            f"请逐张核对所附 PNG 题图、预检告警（preflight_audit）与准确教材节次（如最简二次根式归属 pep:8b:19.2），确保 `solution_summary` 严格忠实于实图与解答。"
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
                metadata={"batch_id": jid, "qids": [int(a["qid"]) for a in grp], "audit_mode": bool(audit_mode)},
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
    auto_enforce_default_intents: bool = True,
    semantic_version: int = 2,
    curriculum_kind_by_id: dict[str, str] | None = None,
) -> dict[str, Any]:
    """Strictly validate classification entries (zero silent filtering/truncation) and assemble final V2/V3 sidecar."""
    models = load_models_catalogue()
    anchors = load_anchors_catalogue()
    is_v3 = int(semantic_version) >= 3
    valid_goals = load_valid_goals(models, canonical_only=False)
    valid_intents = load_valid_taxonomy_intents(models)
    valid_tech_tags = load_valid_technique_tags()
    kind_map = curriculum_kind_by_id or {}

    seen_keys: set[str] = set()
    final_entries: list[dict[str, Any]] = []
    errors: list[str] = []

    for ent in raw_entries:
        if not isinstance(ent, dict):
            errors.append("Malformed classification entry (expected JSON object)")
            continue
        sk = str(ent.get("source_key") or "").strip()
        if sk not in ready_by_key:
            errors.append(f"Classification output contains unknown source_key: {sk!r}")
            continue
        if sk in seen_keys:
            errors.append(f"Duplicate classification entry for {sk}")
            continue
        seen_keys.add(sk)

        row = ready_by_key[sk]
        qid = int(row["qid"])
        if ent.get("qid") is not None:
            try:
                if int(ent["qid"]) != qid:
                    errors.append(f"{sk} classification qid mismatch: {ent.get('qid')} != {qid}")
            except (TypeError, ValueError):
                errors.append(f"{sk} classification invalid qid: {ent.get('qid')!r}")
        e = exp_by_id[qid]
        verdict = verdicts_by_key[sk]

        # Ensure classifier never mutated answer_html if echoed.
        if "solution_draft" in ent and isinstance(ent["solution_draft"], dict):
            if ent["solution_draft"].get("html") != row.get("answer_html"):
                errors.append(f"{sk} classifier attempted to alter frozen solution_draft.html")

        cls_status = str(ent.get("status") or "").strip()
        if cls_status not in VALID_STATUSES:
            errors.append(f"{sk} invalid status {cls_status!r}")
            final_status = "usable"
        else:
            # Conservative status floor: classifier can lower status, never raise above verdict max_status.
            max_status = verdict["max_status"]
            final_status = cls_status if STATUS_RANK[cls_status] <= STATUS_RANK[max_status] else max_status

        domain = str(ent.get("domain") or "").strip()
        if domain == "unknown" and final_status != "usable":
            pass
        elif domain not in VALID_DOMAINS:
            errors.append(f"{sk} invalid domain {domain!r}; expected {sorted(VALID_DOMAINS)}")

        reasons: list[str] = list(verdict.get("reasons") or [])
        for r in ent.get("reasons") or []:
            rs = str(r).strip()
            if rs and rs not in reasons:
                reasons.append(rs)

        # Strict curriculum_nodes validation (zero silent dropping; reject edition/volume per V3_CONTRACT Section 3).
        raw_nodes = ent.get("curriculum_nodes")
        nodes: list[str] = []
        if not isinstance(raw_nodes, list):
            errors.append(f"{sk} curriculum_nodes must be a list")
        else:
            for nid in raw_nodes:
                ns = str(nid).strip()
                if ns not in valid_curriculum_ids:
                    errors.append(f"{sk} unknown curriculum_node {ns!r} (refusing silent filter)")
                    continue
                if kind_map.get(ns) in ("edition", "volume"):
                    errors.append(f"{sk} curriculum_node {ns!r} has non-teachable kind={kind_map.get(ns)!r}")
                    continue
                if ns in nodes:
                    errors.append(f"{sk} duplicate curriculum_node {ns!r}")
                    continue
                nodes.append(ns)

        # Strict parts validation & scope alignment (zero silent collapsing of multi-part questions).
        raw_parts = ent.get("parts")
        native_scopes = native_original_scopes(e)
        allowed_scopes = {"整题", *native_scopes, *(s.split("·")[0] for s in native_scopes)}
        seen_part_scopes: set[str] = set()
        clean_parts: list[dict[str, Any]] = []
        if not isinstance(raw_parts, list):
            errors.append(f"{sk} parts must be a list")
            raw_parts = []
        else:
            if final_status == "usable" and not raw_parts:
                errors.append(f"{sk} usable profile requires non-empty parts")
            if len(raw_parts) > 50:
                errors.append(f"{sk} exceeds 50 parts ({len(raw_parts)})")

        q_vols = {m.group(1) for n in nodes if (m := _NODE_VOL_RE.match(n))}
        is_multi_vol_multi_part = is_v3 and len(q_vols) > 1 and len(raw_parts) > 1

        for p in raw_parts:
            if not isinstance(p, dict):
                errors.append(f"{sk} malformed part object")
                continue
            scope = str(p.get("scope") or "").strip()
            m_lbl = re.fullmatch(r"(?:第)?[（(](\d+)[）)](?:问)?(·[①②③④⑤⑥⑦⑧⑨⑩])?", scope)
            if m_lbl:
                scope = f"第（{m_lbl.group(1)}）问" + (m_lbl.group(2) or "")
            if scope not in allowed_scopes and allowed_scopes == {"整题"} and len(raw_parts) == 1 and scope == "第（1）问":
                scope = "整题"
            if scope not in allowed_scopes:
                errors.append(f"{sk} invalid part scope {scope!r}; allowed={sorted(allowed_scopes)}")
            elif scope in seen_part_scopes:
                errors.append(f"{sk} duplicate part scope {scope!r}")
            else:
                seen_part_scopes.add(scope)

            raw_goal = str(p.get("goal") or "").strip()
            goal = normalize_goal(raw_goal) if is_v3 else raw_goal
            if raw_goal not in valid_goals:
                errors.append(f"{sk} {scope} invalid goal {raw_goal!r}")
            elif final_status == "usable" and normalize_goal(goal) == "unknown":
                errors.append(f"{sk} {scope} usable profile forbids goal='unknown'")

            raw_mid = str(p.get("model_id") or "").strip()
            resolved_m = resolve_model_entry(raw_mid, models, allow_legacy_alias=(not is_v3))
            if resolved_m is None:
                errors.append(f"{sk} {scope} unknown model_id {raw_mid!r}")
                mid = raw_mid
                m_info: dict[str, Any] | None = None
            else:
                mid, m_info = (resolved_m[0], resolved_m[1]) if is_v3 else (raw_mid, resolved_m[1])
                if m_info["domain"] != "mixed" and domain not in ("mixed", "unknown") and m_info["domain"] != domain:
                    errors.append(f"{sk} {scope} model {mid} domain={m_info['domain']} conflicts with domain={domain}")
                if is_v3 and final_status == "usable":
                    allowed_m_goals = set(m_info.get("allowed_goals") or [])
                    if allowed_m_goals and goal not in allowed_m_goals:
                        errors.append(
                            f"{sk} {scope} canonical goal {goal!r} not in {mid}.allowed_goals={sorted(allowed_m_goals)}"
                        )

            sec_raw = p.get("secondary_models")
            if sec_raw is None:
                sec_raw = []
            sec: list[str] = []
            if not isinstance(sec_raw, list) or len(sec_raw) > 2:
                errors.append(f"{sk} {scope} secondary_models must be a list of 0..2 models")
            else:
                for sm in sec_raw:
                    sms = str(sm).strip()
                    res_sm = resolve_model_entry(sms, models, allow_legacy_alias=(not is_v3))
                    if res_sm is None or sms == mid or res_sm[0] == mid or sms == "composite_unassigned" or sms in sec:
                        errors.append(f"{sk} {scope} invalid secondary_model {sms!r}")
                    else:
                        sec.append(res_sm[0] if is_v3 else sms)

            summary = str(p.get("solution_summary") or "").strip()
            if not summary or len(summary) > 400:
                errors.append(f"{sk} {scope} solution_summary must be 1..400 chars (got {len(summary)})")

            intents: list[str] = []
            if "taxonomy_intents" not in p or not isinstance(p["taxonomy_intents"], list):
                errors.append(f"{sk} {scope} must explicitly provide taxonomy_intents list (use [] if none)")
            else:
                for ti in p["taxonomy_intents"]:
                    tis = str(ti).strip()
                    if tis not in valid_intents or tis in intents:
                        errors.append(f"{sk} {scope} invalid or duplicate taxonomy_intent {tis!r}")
                    else:
                        intents.append(tis)
            if auto_enforce_default_intents and m_info is not None:
                for dti in m_info.get("default_taxonomy_intents") or []:
                    dtis = str(dti).strip()
                    if dtis and dtis in valid_intents and dtis not in intents:
                        intents.append(dtis)

            part_anchors_raw = p.get("anchors") or []
            part_anchors: list[str] = []
            if not isinstance(part_anchors_raw, list):
                errors.append(f"{sk} {scope} part anchors must be list of anchor IDs")
            else:
                for aid in part_anchors_raw:
                    as_str = str(aid).strip()
                    if as_str not in anchors:
                        errors.append(f"{sk} {scope} unknown anchor ID {as_str!r}")
                    elif as_str not in part_anchors:
                        part_anchors.append(as_str)

            if is_v3:
                part_obj: dict[str, Any] = {
                    "scope": scope,
                    "goal": goal,
                    "model_id": mid,
                    "secondary_models": sec,
                    "solution_summary": summary,
                    "anchors": part_anchors,
                    "taxonomy_intents": intents,
                }
            else:
                part_obj = {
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
            if p.get("technique_tags"):
                raw_tags = p["technique_tags"]
                if not isinstance(raw_tags, list) or len(raw_tags) > 6:
                    errors.append(f"{sk} {scope} technique_tags must be a list of 0..6 tags")
                else:
                    clean_tags: list[str] = []
                    for tg in raw_tags:
                        tgs = str(tg).strip()
                        if not tgs:
                            continue
                        if valid_tech_tags and tgs not in valid_tech_tags:
                            errors.append(f"{sk} {scope} unknown technique_tag {tgs!r}")
                        elif tgs not in clean_tags:
                            clean_tags.append(tgs)
                    if clean_tags:
                        part_obj["technique_tags"] = clean_tags
            if p.get("part_curriculum_nodes"):
                raw_pnodes = p["part_curriculum_nodes"]
                if not isinstance(raw_pnodes, list) or len(raw_pnodes) > 8:
                    errors.append(f"{sk} {scope} part_curriculum_nodes must be a list of 0..8 nodes")
                else:
                    clean_pnodes: list[str] = []
                    for pn in raw_pnodes:
                        pns = str(pn).strip()
                        if pns not in valid_curriculum_ids:
                            errors.append(f"{sk} {scope} unknown part_curriculum_node {pns!r}")
                        elif kind_map.get(pns) in ("edition", "volume"):
                            errors.append(f"{sk} {scope} non-teachable part_curriculum_node {pns!r}")
                        elif pns not in clean_pnodes:
                            clean_pnodes.append(pns)
                    if clean_pnodes:
                        part_obj["part_curriculum_nodes"] = clean_pnodes
            if is_multi_vol_multi_part and not part_obj.get("part_curriculum_nodes") and m_info is not None:
                hint_set: set[str] = {str(h).strip() for h in (m_info.get("curriculum_node_hints") or []) if str(h).strip()}
                for sm_id in sec:
                    sm_info = models.get(sm_id)
                    if sm_info:
                        hint_set.update(str(h).strip() for h in (sm_info.get("curriculum_node_hints") or []) if str(h).strip())
                if hint_set:
                    matched_pnodes = [n for n in nodes if n in hint_set]
                    if not matched_pnodes:
                        hint_vc: set[tuple[str, str]] = set()
                        for h in hint_set:
                            mv, mc = _NODE_VOL_RE.match(h), _NODE_CH_RE.search(h)
                            if mv and mc:
                                hint_vc.add((mv.group(1), mc.group(1)))
                        if hint_vc:
                            matched_pnodes = [
                                n
                                for n in nodes
                                if (mv := _NODE_VOL_RE.match(n)) is not None
                                and (mc := _NODE_CH_RE.search(n)) is not None
                                and (mv.group(1), mc.group(1)) in hint_vc
                            ]
                    if matched_pnodes and len(matched_pnodes) < len(nodes):
                        part_obj["part_curriculum_nodes"] = matched_pnodes
            attr_src = str(p.get("attribution_source") or ent.get("attribution_source") or "").strip()
            if attr_src:
                if attr_src not in VALID_ATTRIBUTION_SOURCES:
                    errors.append(f"{sk} {scope} invalid attribution_source {attr_src!r}")
                else:
                    part_obj["attribution_source"] = attr_src

            clean_parts.append(part_obj)

        # For usable multi-part questions, verify every explicit native leaf scope is covered (no silent collapse).
        if final_status == "usable" and native_scopes != ["整题"]:
            missing_leaves = [s for s in native_scopes if s not in seen_part_scopes]
            if missing_leaves:
                errors.append(
                    f"{sk} usable multi-part question missing native leaf scopes: {missing_leaves} "
                    f"(got {sorted(seen_part_scopes)})"
                )

        if final_status != "usable" and not reasons:
            errors.append(f"{sk} non-usable status={final_status} requires explicit reasons")

        top_anchors: list[dict[str, Any]] = []
        if ent.get("anchors"):
            if not isinstance(ent["anchors"], list):
                errors.append(f"{sk} top-level anchors must be a list")
            else:
                for aobj in ent["anchors"]:
                    if not isinstance(aobj, dict):
                        errors.append(f"{sk} top-level anchor item must be an object")
                        continue
                    aid = str(aobj.get("id") or "").strip()
                    ascope = str(aobj.get("scope") or "").strip()
                    arel = str(aobj.get("relation") or "").strip()
                    if aid not in anchors:
                        errors.append(f"{sk} unknown top-level anchor id {aid!r}")
                    elif ascope not in seen_part_scopes:
                        errors.append(f"{sk} top-level anchor scope {ascope!r} not in parts {sorted(seen_part_scopes)}")
                    elif arel not in VALID_ANCHOR_RELATIONS:
                        errors.append(f"{sk} invalid top-level anchor relation {arel!r}")
                    else:
                        top_anchors.append({"id": aid, "scope": ascope, "relation": arel})

        provenance = f"{verdict['provenance_summary']}；分类模型={model_name}；规则={RULES_VERSION}"
        entry: dict[str, Any] = {
            "source_key": sk,
            **{k: e[k] for k in BINDINGS},
            "binding_mode": binding_mode,
            "profile_revision": int(e["profile_revision"]),
            "semantic_version": 3 if is_v3 else 2,
            "quality_version": 2 if is_v3 else 1,
            "status": final_status,
            "domain": domain,
            "reasons": reasons,
            "curriculum_nodes": nodes,
            "parts": clean_parts,
            **({} if is_v3 else {"anchors": top_anchors}),
            "provenance": provenance,
        }
        if row.get("answer_html") is not None:
            entry["solution_draft"] = {
                "html": row["answer_html"],
                "origin": verdict["origin"],
                "verification": verdict["verification"],
            }
        elif final_status == "usable":
            errors.append(f"{sk} usable entry cannot omit solution_draft")
        final_entries.append(entry)

    missing_keys = set(ready_by_key.keys()) - seen_keys
    if missing_keys:
        errors.append(f"Classification output missing source_keys: {sorted(missing_keys)[:10]}")

    if errors:
        if len(errors) == 1:
            raise ValueError(errors[0])
        shown = errors[:20]
        extra = f"\n... (+{len(errors) - len(shown)} more)" if len(errors) > len(shown) else ""
        raise ValueError(
            f"Classification batch failed with {len(errors)} validation errors:\n"
            + "\n".join(f"- {err}" for err in shown)
            + extra
        )

    return payload(final_entries, version=(3 if is_v3 else 2))
