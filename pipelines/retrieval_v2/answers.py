"""Read exact batch outputs and identify every local illustration assignment."""
from common import *
from tikz_svg_flattener import resolve_print_attrs
import re
import xml.etree.ElementTree as ET
from xml.sax.saxutils import escape as _xml_escape, quoteattr as _xml_quoteattr

MARK = re.compile(r"<!--\s*TIKZ\s*:\s*([A-Za-z0-9_.:-]+)\s*-->", re.I)
SVG_BLOCK = re.compile(r"<svg\b[^>]*?/\s*>|<svg\b[^>]*>.*?</svg\s*>", re.I | re.S)
SVG_START = re.compile(r"<svg\b", re.I)
MATH_BLOCK = re.compile(r"<math\b[^>]*>.*?</math\s*>", re.I | re.S)
P_BLOCK = re.compile(r"<p\b[^>]*>(.*?)</p\s*>", re.I | re.S)
TAG_STRIP = re.compile(r"<[^>]+>")
MATHML_NS = "http://www.w3.org/1998/Math/MathML"
WORD_PROBLEM_UNIT_RE = re.compile(r"[元支件辆台棵吨米]|千米|小时|分钟|速度|单价|数量")
RATIONAL_EQ_CUE_RE = re.compile(r"分式方程|去分母|方程两边同乘|最简公分母|列方程")
VERIFY_NONZERO_RE = re.compile(r"≠|!=|不为\s*0|非零|增根|分母为\s*0|无意义|=\s*0|不是原(?:分式)?方程的解|无解")
AUXILIARY_LINE_CUE_RE = re.compile(
    r"作辅助线|添加辅助线"
    r"|过(?:点\s*)?[A-Z][^\n，。；;.]{0,12}作[^\n，。；;.]{1,18}(?:⊥|∥|垂直|平行|的高|的垂线|的平行线)"
    r"|延长\s*[A-Z]{2}[^\n，。；;.]{0,10}(?:至|到)"
    r"|截取\s*[A-Z]{2}\s*="
    r"|取\s*[A-Z]{2}\s*的中点\s*[A-Z][^\n。；;.]{0,14}连接"
    r"|在\s*∠[A-Z]{1,3}[^\n，。；;.]{0,10}作(?:射线|线段)"
    r"|(?:作|画)\s*(?:点\s*)?[A-Z][^\n，。；;.]{0,10}关于[^\n，。；;.]{1,12}的对称点"
)
METHOD_HEADING_RE = re.compile(r"^(?:(?:（\d+）|\(\d+\))?\s*(?:解|证明|作法)[：:]\s*)?(方法[一二三四五六七八九十\d]+)[：:]")

VALID_ORIGINS = frozenset({"blind_solve", "source_solution", "no_reference_solve"})
VALID_VERIFICATIONS = frozenset({"reference_agrees", "source_extracted", "self_checked", "conflict", "uncertain"})
VALID_BINDING_MODES = frozenset({"content", "revision"})


def _local_tag(tag: str) -> str:
    return tag.rsplit("}", 1)[-1]


def _make_sibling_tag(sample_tag: str, local: str) -> str:
    if sample_tag.startswith("{") and "}" in sample_tag:
        ns = sample_tag[1 : sample_tag.index("}")]
        return f"{{{ns}}}{local}"
    return local


def _normalize_math_node(elem: ET.Element) -> bool:
    """Normalize Presentation MathML in-place; returns True if anything changed."""
    changed = False
    children = list(elem)
    if not children:
        return False

    out: list[ET.Element] = []
    open_stack: list[tuple[int, str]] = []
    for ch in children:
        if _normalize_math_node(ch):
            changed = True
        tag = _local_tag(ch.tag)
        if tag == "mo":
            txt = (ch.text or "").strip()
            if txt in ("(", "["):
                open_stack.append((len(out), txt))
            elif txt in (")", "]"):
                want = "(" if txt == ")" else "["
                if open_stack and open_stack[-1][1] == want:
                    open_stack.pop()
            out.append(ch)
            continue
        if tag == "msup" and len(ch) == 2 and _local_tag(ch[0].tag) == "mo":
            close_txt = (ch[0].text or "").strip()
            if close_txt in (")", "]"):
                want = "(" if close_txt == ")" else "["
                if open_stack and open_stack[-1][1] == want:
                    open_idx, _ = open_stack.pop()
                    base_mrow = ET.Element(_make_sibling_tag(ch.tag, "mrow"))
                    for item in out[open_idx:]:
                        base_mrow.append(item)
                    base_mrow.append(ch[0])
                    ch[0] = base_mrow
                    del out[open_idx:]
                    out.append(ch)
                    changed = True
                    continue
        out.append(ch)

    for idx in range(len(out) - 1):
        if (
            _local_tag(out[idx].tag) == "mo"
            and (out[idx].text or "").strip() == "{"
            and _local_tag(out[idx + 1].tag) == "mtable"
            and not out[idx].attrib.get("form")
        ):
            out[idx].attrib["form"] = "prefix"
            changed = True

    if changed and len(out) != len(children):
        elem[:] = out
    elif changed:
        elem[:] = out
    return changed


def _serialize_mathml(elem: ET.Element, *, is_root: bool = False) -> str:
    local = _local_tag(elem.tag)
    attrs: list[str] = []
    if is_root and elem.tag.startswith(f"{{{MATHML_NS}}}"):
        attrs.append(f'xmlns="{MATHML_NS}"')
    for k, v in elem.attrib.items():
        if k == "xmlns":
            continue
        ak = _local_tag(k)
        attrs.append(f"{ak}={_xml_quoteattr(v)}")
    attr_s = (" " + " ".join(attrs)) if attrs else ""
    parts = [f"<{local}{attr_s}>"]
    if elem.text:
        parts.append(_xml_escape(elem.text))
    for ch in elem:
        parts.append(_serialize_mathml(ch, is_root=False))
        if ch.tail:
            parts.append(_xml_escape(ch.tail))
    parts.append(f"</{local}>")
    return "".join(parts)


def normalize_answer_mathml(html: str) -> str:
    """Deterministically normalize Presentation MathML inside answer_html without altering non-MathML HTML.

    Fixes two recurring LLM MathML issues:
    1. `<mo>(</mo>...<msup><mo>)</mo><exp></msup>` -> `<msup><mrow><mo>(</mo>...<mo>)</mo></mrow><exp></msup>`
    2. `<mo ...>{</mo><mtable>` missing `form="prefix"` -> adds `form="prefix"`.
    """
    if not html or "<math" not in html.lower():
        return html

    def _repl(match: re.Match[str]) -> str:
        raw = match.group(0)
        try:
            root = ET.fromstring(raw)
        except ET.ParseError:
            return raw
        if not _normalize_math_node(root):
            return raw
        return _serialize_mathml(root, is_root=True)

    return MATH_BLOCK.sub(_repl, html)


def audit_answer_soft_warnings(
    answer_html: str,
    *,
    question_type: str = "",
    stem_text: str = "",
) -> list[dict[str, str]]:
    """Run deterministic soft quality checks for recurring mathematical/editorial pitfalls."""
    warnings: list[dict[str, str]] = []
    if not answer_html:
        return warnings
    plain_all = TAG_STRIP.sub(" ", answer_html)
    plain_stem = stem_text or ""

    if (
        question_type == "选择题"
        and "轴对称" in plain_stem
        and "中心对称" not in plain_stem
        and "中心对称" in plain_all
    ):
        warnings.append(
            {
                "code": "unverified_central_symmetry_claim",
                "message": "轴对称选择题解析中提及“中心对称”，请核对题图外轮廓与内部笔画旋转180°后是否真重合，避免误判干扰项。",
            }
        )

    paragraphs = [TAG_STRIP.sub("", m.group(1)).strip() for m in P_BLOCK.finditer(answer_html)]
    has_verify = False
    has_final_reply = any(re.match(r"^(?:（\d+）|\(\d+\))?\s*答[：:]", p) for p in paragraphs)
    is_rational_eq = bool(
        RATIONAL_EQ_CUE_RE.search(plain_stem)
        or re.search(r"分式方程|去分母|最简公分母", plain_all)
        or ("<mfrac" in answer_html.lower() and RATIONAL_EQ_CUE_RE.search(plain_all))
    )

    for p in paragraphs:
        if re.match(r"^(?:（\d+）|\(\d+\))?\s*检验[：:]", p):
            has_verify = True
            if "∴" in p:
                warnings.append(
                    {
                        "code": "verify_merged_therefore",
                        "message": "检验段落中混入了“∴”结论，建议将最终结论拆分为独立段落（应用题用“答：...”）。",
                    }
                )
            if is_rational_eq and not VERIFY_NONZERO_RE.search(p):
                warnings.append(
                    {
                        "code": "rational_verify_missing_nonzero",
                        "message": "分式方程检验段落未显式写出最简公分母非零（≠0）或增根检验。",
                    }
                )

    if (
        has_verify
        and not has_final_reply
        and question_type in ("解答题", "综合题", "")
        and WORD_PROBLEM_UNIT_RE.search(plain_stem)
        and "求" in plain_stem
    ):
        warnings.append(
            {
                "code": "application_missing_final_answer",
                "message": "实际应用题含检验段但缺少独立“答：...”作答段落。",
            }
        )

    compact_stem = re.sub(r"\s+", "", plain_stem)

    def _has_new_auxiliary_line(text_segment: str) -> bool:
        for m in AUXILIARY_LINE_CUE_RE.finditer(text_segment):
            phrase = re.sub(r"\s+", "", m.group(0))
            if phrase and phrase not in compact_stem:
                return True
        return False

    total_figures = len(MARK.findall(answer_html)) + len(SVG_START.findall(answer_html))
    non_premise_text = "\n".join(p for p in paragraphs if not p.startswith("∵"))
    if _has_new_auxiliary_line(non_premise_text) and total_figures == 0:
        warnings.append(
            {
                "code": "auxiliary_line_missing_figure",
                "message": "几何解析中显式添加了辅助线，但缺少对应的 <!--TIKZ:<stem>--> 插图槽位或嵌入式 <svg>。",
            }
        )

    # Check multi-method solutions where >=2 methods add auxiliary lines but share fewer figures.
    method_indices = [idx for idx, p in enumerate(paragraphs) if METHOD_HEADING_RE.match(p)]
    if len(method_indices) >= 2:
        aux_method_count = 0
        for pos, start_idx in enumerate(method_indices):
            end_idx = method_indices[pos + 1] if pos + 1 < len(method_indices) else len(paragraphs)
            seg_text = "\n".join(p for p in paragraphs[start_idx:end_idx] if not p.startswith("∵"))
            if _has_new_auxiliary_line(seg_text):
                aux_method_count += 1
        if aux_method_count >= 2 and total_figures < aux_method_count:
            warnings.append(
                {
                    "code": "multi_method_shared_auxiliary_figure",
                    "message": (
                        f"解析包含 {aux_method_count} 种带辅助线的解法，但仅配 {total_figures} 幅图；"
                        "不同辅助线解法应分别配独立插图槽位（如 q<qid>_m1、q<qid>_m2）。"
                    ),
                }
            )

    return warnings


def _normalize_spec(spec: dict, qid: int, index: int, total: int) -> dict:
    stem = str(spec.get("stem") or spec.get("figure_id") or (f"q{qid}" if total == 1 else f"q{qid}_f{index + 1}")).strip()
    if not re.fullmatch(r"[A-Za-z0-9_.-]+", stem):
        raise ValueError(f"Q{qid} invalid figure stem {stem!r}")
    out = dict(spec)
    out["qid"] = qid
    out["stem"] = stem
    if "slot" not in out:
        out["slot"] = stem
    # Validate print metadata early so bad role/complexity/half-axis fails before TikZ rendering.
    resolve_print_attrs(out)
    return out


def entries_for(batch, data):
    expected = {q["qid"]: q for q in batch["questions"]}
    rows = data["answers"]
    by_id = {int(a["qid"]): a for a in rows}
    if len(by_id) != len(rows) or by_id.keys() != expected.keys():
        raise ValueError(f"{batch['batch_id']} missing, duplicate or unexpected qid")
    specs_by_qid: dict[int, list[dict]] = {}
    for spec in data.get("figure_specs", []):
        qid = int(spec["qid"])
        if qid not in expected:
            raise ValueError(f"Unknown figure specification qid={qid}")
        specs_by_qid.setdefault(qid, []).append(spec)

    answers, figures = [], []
    for qid, q in expected.items():
        a = by_id[qid]
        if a["source_key"] != q["source_key"] or not a["answer_html"].strip():
            raise ValueError(f"Invalid answer identity or empty HTML Q{qid}")
        merged = {**q, "answer_html": a["answer_html"]}
        for opt_field in ("origin", "verification", "binding_mode", "profile_revision", "provenance", "status", "reasons"):
            if opt_field in a and a[opt_field] is not None:
                merged[opt_field] = a[opt_field]
        answers.append(merged)

        placeholders = [m.group(1).strip() for m in MARK.finditer(a["answer_html"])]
        if len(placeholders) != len(set(placeholders)):
            raise ValueError(f"Q{qid} duplicate TIKZ placeholder tokens: {placeholders}")
        raw_specs = specs_by_qid.get(qid, [])
        norm_specs = [_normalize_spec(sp, qid, i, len(raw_specs)) for i, sp in enumerate(raw_specs)]
        stems = [sp["stem"] for sp in norm_specs]
        if len(stems) != len(set(stems)):
            raise ValueError(f"Q{qid} duplicate figure_spec stems: {stems}")
        if placeholders and norm_specs:
            # Allow legacy single-figure mismatch only when 1 placeholder & 1 spec; multi-slot must match 1:1.
            if len(placeholders) != len(norm_specs):
                raise ValueError(
                    f"Q{qid} placeholder count ({len(placeholders)}: {placeholders}) "
                    f"does not match figure_specs count ({len(norm_specs)}: {stems})"
                )
            if len(placeholders) > 1 and set(placeholders) != set(stems):
                raise ValueError(
                    f"Q{qid} multi-slot placeholders {placeholders} do not match figure_specs stems {stems}"
                )
            if len(placeholders) == 1 and placeholders[0] != norm_specs[0]["stem"]:
                norm_specs[0]["slot"] = placeholders[0]

        reasons = []
        if placeholders:
            reasons.append("placeholder")
        if SVG_START.search(a["answer_html"]):
            reasons.append("handwritten_svg")
        if norm_specs:
            reasons.append("figure_spec")
        if q.get("need_draw") and not reasons:
            reasons.append("required_figure_omitted")
        if reasons:
            if len(norm_specs) > 1:
                for sp in norm_specs:
                    figures.append(
                        dict(
                            qid=qid,
                            stem=sp["stem"],
                            slot=sp["slot"],
                            batch_id=batch["batch_id"],
                            reasons=reasons,
                            figure_specs=[sp],
                        )
                    )
            else:
                stem = norm_specs[0]["stem"] if norm_specs else (placeholders[0] if len(placeholders) == 1 else f"q{qid}")
                slot = norm_specs[0]["slot"] if norm_specs else (placeholders[0] if len(placeholders) == 1 else stem)
                figures.append(
                    dict(
                        qid=qid,
                        stem=stem,
                        slot=slot,
                        batch_id=batch["batch_id"],
                        reasons=reasons,
                        figure_specs=norm_specs,
                    )
                )
    return answers, figures


def collect(w, complete=True):
    answers, figures, reports = [], [], {}
    for batch in read(w / "batches/manifest.json"):
        bid = batch["batch_id"]
        p = w / "batches" / bid / "output.json"
        if not complete and not p.exists():
            reports[bid] = {"status": "pending"}
            continue
        data = read(p)
        rows, needed = entries_for(batch, data)
        answers.extend(rows)
        figures.extend(needed)
        reports[bid] = data.get("_mcp_meta", {}).get("native_validate", {})
        reports[bid]["handwritten_svg_qids"] = [f["qid"] for f in needed if "handwritten_svg" in f["reasons"]]
    return answers, figures, reports


def answer_sidecar(
    rows,
    exp,
    *,
    default_binding_mode: str = "content",
    default_provenance: str = "gemini-web MCP gemini-neon-task batch validation",
):
    if default_binding_mode not in VALID_BINDING_MODES:
        raise ValueError(f"Invalid default_binding_mode: {default_binding_mode}")
    entries = []
    for a in rows:
        e = exp[a["qid"]]
        origin = a.get("origin") or a.get("origin_hint") or "no_reference_solve"
        verification = a.get("verification") or "self_checked"
        binding_mode = a.get("binding_mode") or default_binding_mode
        if origin not in VALID_ORIGINS:
            raise ValueError(f"Q{a['qid']} invalid solution_draft.origin: {origin}")
        if verification not in VALID_VERIFICATIONS:
            raise ValueError(f"Q{a['qid']} invalid solution_draft.verification: {verification}")
        if binding_mode not in VALID_BINDING_MODES:
            raise ValueError(f"Q{a['qid']} invalid binding_mode: {binding_mode}")
        prof_rev = int(a.get("profile_revision") or e.get("profile_revision") or 1)
        status = a.get("status") or "needs_review"
        reasons = list(a.get("reasons") or ["neon_batch_check"])
        if verification == "conflict":
            status = "needs_review"
        elif verification == "uncertain":
            status = "abstained"
        entries.append(
            dict(
                source_key=e["source_key"],
                **{k: e[k] for k in BINDINGS},
                binding_mode=binding_mode,
                profile_revision=prof_rev,
                semantic_version=2,
                quality_version=1,
                status=status,
                domain=a.get("domain") or "mixed",
                reasons=reasons,
                curriculum_nodes=list(a.get("curriculum_nodes") or []),
                parts=list(a.get("parts") or []),
                solution_draft=dict(html=a["answer_html"], origin=origin, verification=verification),
                provenance=a.get("provenance") or default_provenance,
            )
        )
    return payload(entries)


FORBIDDEN_REMOTE_FIELDS = frozenset(
    {"origin", "verification", "binding_mode", "profile_revision", "provenance", "status", "reasons"}
)
VALID_FIGURE_KINDS = frozenset({"construction", "grid", "coordinate", "auxiliary"})
STRICT_ROLES = frozenset({"diagram", "grid", "composite", "flowchart"})
STRICT_COMPLEXITIES = frozenset({"simple", "standard", "complex"})
ALLOWED_SOLVE_ANSWER_KEYS = frozenset(
    {
        "qid",
        "source_key",
        "answer_html",
        "scope_conclusions",
        "self_check",
        "no_figure_reason",
        "draft_attribution",
    }
)


def _strict_normalize_spec(spec: dict, qid: int, allowed_scopes: set[str] | None) -> dict:
    if not isinstance(spec, dict):
        raise ValueError(f"Q{qid} figure_spec must be an object")
    stem = str(spec.get("stem") or "").strip()
    if not stem or not re.fullmatch(rf"q{qid}(?:_[A-Za-z0-9]+)*", stem):
        raise ValueError(f"Q{qid} strict figure stem must match q{qid} or q{qid}_<suffix>, got {stem!r}")
    slot = str(spec.get("slot") or stem).strip()
    if slot != stem:
        raise ValueError(f"Q{qid} strict figure_spec requires slot == stem ({slot!r} != {stem!r})")
    scope = str(spec.get("scope") or "").strip()
    if not scope:
        raise ValueError(f"Q{qid} figure_spec {stem} missing required scope")
    if allowed_scopes is not None and scope not in allowed_scopes:
        raise ValueError(f"Q{qid} figure_spec {stem} scope {scope!r} not in allowed scopes {sorted(allowed_scopes)}")
    kind = str(spec.get("kind") or "").strip()
    if kind not in VALID_FIGURE_KINDS:
        raise ValueError(f"Q{qid} figure_spec {stem} invalid kind {kind!r}; expected {sorted(VALID_FIGURE_KINDS)}")
    description = str(spec.get("description") or "").strip()
    if not description:
        raise ValueError(f"Q{qid} figure_spec {stem} missing required description")
    role = str(spec.get("role") or "").strip()
    if role not in STRICT_ROLES:
        raise ValueError(f"Q{qid} figure_spec {stem} must explicitly set role in {sorted(STRICT_ROLES)}, got {role!r}")
    complexity = str(spec.get("complexity") or "").strip()
    if complexity not in STRICT_COMPLEXITIES:
        raise ValueError(
            f"Q{qid} figure_spec {stem} must explicitly set complexity in {sorted(STRICT_COMPLEXITIES)}, got {complexity!r}"
        )
    out = dict(spec)
    out["qid"] = qid
    out["stem"] = stem
    out["slot"] = stem
    out["scope"] = scope
    out["kind"] = kind
    out["description"] = description
    out["role"] = role
    out["complexity"] = complexity
    # Full panel_grid / width_mm contract validation via flattener helper.
    resolve_print_attrs(out)
    return out


def strict_entries_for(batch: dict, data: dict) -> tuple[list[dict], list[dict]]:
    """Strict package-mode validator for blind-solve batch output (zero silent fallbacks)."""
    if not isinstance(data, dict):
        raise ValueError("Solve batch output must be a JSON object")
    if data.get("batch_id") is not None and data.get("batch_id") != batch["batch_id"]:
        raise ValueError(f"batch_id mismatch: got {data.get('batch_id')!r}, expected {batch['batch_id']!r}")
    unknown_top = set(data.keys()) - {"batch_id", "answers", "figure_specs", "_mcp_meta"}
    if unknown_top:
        raise ValueError(f"Unexpected top-level keys in solve output: {sorted(unknown_top)}")

    expected_list = list(batch["questions"])
    expected = {int(q["qid"]): q for q in expected_list}
    rows = data.get("answers")
    if not isinstance(rows, list):
        raise ValueError(f"{batch['batch_id']} missing answers list")
    by_id: dict[int, dict] = {}
    for a in rows:
        if not isinstance(a, dict) or "qid" not in a:
            raise ValueError(f"{batch['batch_id']} malformed answer item")
        qid = int(a["qid"])
        if qid in by_id:
            raise ValueError(f"{batch['batch_id']} duplicate qid={qid}")
        by_id[qid] = a
    if by_id.keys() != expected.keys():
        raise ValueError(
            f"{batch['batch_id']} qid mismatch: missing={sorted(expected.keys() - by_id.keys())} "
            f"extra={sorted(by_id.keys() - expected.keys())}"
        )

    specs_by_qid: dict[int, list[dict]] = {}
    raw_all_specs = data.get("figure_specs") or []
    if not isinstance(raw_all_specs, list):
        raise ValueError(f"{batch['batch_id']} figure_specs must be a list")
    for spec in raw_all_specs:
        if not isinstance(spec, dict) or "qid" not in spec:
            raise ValueError(f"{batch['batch_id']} malformed figure_spec")
        qid = int(spec["qid"])
        if qid not in expected:
            raise ValueError(f"Unknown figure specification qid={qid}")
        specs_by_qid.setdefault(qid, []).append(spec)

    answers: list[dict] = []
    figures: list[dict] = []
    seen_stems_ci: set[str] = set()

    for q in expected_list:
        qid = int(q["qid"])
        a = by_id[qid]
        forbidden = FORBIDDEN_REMOTE_FIELDS & set(a.keys())
        if forbidden:
            raise ValueError(f"Q{qid} remote output attempted to override local fields: {sorted(forbidden)}")
        unknown_keys = set(a.keys()) - ALLOWED_SOLVE_ANSWER_KEYS
        if unknown_keys:
            raise ValueError(f"Q{qid} unexpected fields in remote solve output: {sorted(unknown_keys)}")
        if a.get("source_key") != q["source_key"]:
            raise ValueError(f"Q{qid} source_key mismatch: {a.get('source_key')!r} != {q['source_key']!r}")
        html = str(a.get("answer_html") or "").strip()
        if not html:
            raise ValueError(f"Q{qid} empty answer_html")
        if SVG_START.search(html):
            raise ValueError(f"Q{qid} handwritten <svg> forbidden in strict package mode; use <!--TIKZ:<stem>-->")
        html = normalize_answer_mathml(html)

        placeholders = [m.group(1).strip() for m in MARK.finditer(html)]
        if len(placeholders) != len(set(placeholders)):
            raise ValueError(f"Q{qid} duplicate TIKZ placeholders: {placeholders}")

        allowed_scopes = set(q["scopes_hint"]) | {"整题"} if q.get("scopes_hint") else None
        raw_specs = specs_by_qid.get(qid, [])
        norm_specs = [_strict_normalize_spec(sp, qid, allowed_scopes) for sp in raw_specs]
        stems = [sp["stem"] for sp in norm_specs]
        for st in stems:
            ci = st.lower()
            if ci in seen_stems_ci:
                raise ValueError(f"Q{qid} Windows case-insensitive figure stem collision: {st!r}")
            seen_stems_ci.add(ci)

        if set(placeholders) != set(stems) or len(placeholders) != len(stems):
            raise ValueError(
                f"Q{qid} strict placeholder/figure_specs bijection failed: "
                f"placeholders={placeholders}, specs={stems}"
            )

        if q.get("need_draw") and not norm_specs and not str(a.get("no_figure_reason") or "").strip():
            raise ValueError(f"Q{qid} marked need_draw=True but omitted figure_specs without no_figure_reason")

        soft_warnings = audit_answer_soft_warnings(
            html,
            question_type=str(q.get("question_type") or ""),
            stem_text=str(q.get("readable_text") or q.get("source_semantic_text") or ""),
        )
        merged = {
            **q,
            "answer_html": html,
            "scope_conclusions": a.get("scope_conclusions") or [],
            "self_check": a.get("self_check") or {},
            "soft_warnings": soft_warnings,
        }
        if a.get("no_figure_reason"):
            merged["no_figure_reason"] = str(a["no_figure_reason"]).strip()
        if "draft_attribution" in a and a["draft_attribution"] is not None:
            da = a["draft_attribution"]
            if not isinstance(da, dict):
                raise ValueError(f"Q{qid} draft_attribution must be a JSON object when provided")
            merged["draft_attribution"] = da
        answers.append(merged)

        spec_by_stem = {sp["stem"]: sp for sp in norm_specs}
        for stem in placeholders:
            sp = spec_by_stem[stem]
            figures.append(
                {
                    "figure_id": stem,
                    "qid": qid,
                    "source_key": q["source_key"],
                    "stem": stem,
                    "slot": stem,
                    "scope": sp["scope"],
                    "batch_id": batch["batch_id"],
                    "reasons": ["placeholder", "figure_spec"],
                    "figure_specs": [sp],
                }
            )

    return answers, figures


def strict_answer_sidecar(
    rows: list[dict],
    exp: dict[int, dict],
    *,
    default_binding_mode: str = "content",
) -> dict:
    """Assemble strict V2 sidecar where origin, verification, status, and provenance are locally signed."""
    if default_binding_mode not in VALID_BINDING_MODES:
        raise ValueError(f"Invalid default_binding_mode: {default_binding_mode}")
    entries = []
    for a in rows:
        qid = int(a["qid"])
        e = exp[qid]
        binding_mode = a.get("binding_mode") or default_binding_mode
        if binding_mode not in VALID_BINDING_MODES:
            raise ValueError(f"Q{qid} invalid binding_mode: {binding_mode}")
        prof_rev = int(e["profile_revision"])
        status = a.get("status")
        if status not in ("usable", "needs_review", "abstained"):
            raise ValueError(f"Q{qid} strict_answer_sidecar requires explicit valid status, got {status!r}")
        provenance = str(a.get("provenance") or "").strip()
        if not provenance:
            raise ValueError(f"Q{qid} strict_answer_sidecar requires explicit non-empty provenance")
        reasons = list(a.get("reasons") or [])
        if status != "usable" and not reasons:
            raise ValueError(f"Q{qid} non-usable status={status!r} requires explicit reasons")

        entry: dict = {
            "source_key": e["source_key"],
            **{k: e[k] for k in BINDINGS},
            "binding_mode": binding_mode,
            "profile_revision": prof_rev,
            "semantic_version": 2,
            "quality_version": 1,
            "status": status,
            "domain": a.get("domain") or "mixed",
            "reasons": reasons,
            "curriculum_nodes": list(a.get("curriculum_nodes") or []),
            "parts": list(a.get("parts") or []),
            "provenance": provenance,
        }

        html = a.get("answer_html")
        if html is not None:
            origin = a.get("origin")
            verification = a.get("verification")
            if origin not in VALID_ORIGINS:
                raise ValueError(f"Q{qid} strict_answer_sidecar requires explicit origin, got {origin!r}")
            if verification not in VALID_VERIFICATIONS:
                raise ValueError(f"Q{qid} strict_answer_sidecar requires explicit verification, got {verification!r}")
            if status == "usable" and verification in ("conflict", "uncertain"):
                raise ValueError(f"Q{qid} cannot mark status='usable' with verification={verification!r}")
            entry["solution_draft"] = {
                "html": html,
                "origin": origin,
                "verification": verification,
            }
        elif status == "usable":
            raise ValueError(f"Q{qid} usable entry cannot omit solution_draft")

        entries.append(entry)
    return payload(entries)
