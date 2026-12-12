"""Deterministic preflight source/metadata/OCR audit before LLM classification or answering."""
from __future__ import annotations

import re
from collections import Counter
from html import unescape
from common import *
from scopes import native_original_scopes, prose

SOURCE_DB = PROJECT / "dev-runtime/test-data/workspace/bank.sqlite3"
BLANK_RE = re.compile(
    r'class=["\'][^"\']*\bblank\b|class=["\'][^"\']*\bfill-blank\b|_{2,}|（\s*）|\(\s*\)|（[\u3000\s]+）'
)
MATH_RE = re.compile(r"<math\b[^>]*>.*?</math\s*>", re.I | re.S)
EMPTY_MTEXT = r"<mtext\b[^>]*>\s*</mtext\s*>"
MATH_BLANK_RE = re.compile(
    rf"<mo\b[^>]*>\s*(?:(?P<half>\()|（)\s*</mo\s*>\s*"
    rf"{EMPTY_MTEXT}\s*<mo\b[^>]*>\s*(?(half)\)|）)\s*</mo\s*>",
    re.I,
)
FENCED_BLANK_RE = re.compile(
    rf"<mfenced\b[^>]*>\s*(?:{EMPTY_MTEXT}|<mrow\b[^>]*>\s*{EMPTY_MTEXT}\s*</mrow\s*>|)\s*</mfenced\s*>",
    re.I,
)
OPTION_HTML_RE = re.compile(r'class=["\'][^"\']*\boptions\b', re.I)
OPTION_TEXT_RE = re.compile(r"(?:^|[\s\n])A[\.．、\s].*?(?:^|[\s\n])B[\.．、\s]", re.S)
DECIMAL_SCRIPT_RE = re.compile(
    r"</(?:mrow|mn|mi|mo)>\s*<(?:mo|mn|mtext)[^>]*>\s*\.\s*</(?:mo|mn|mtext)>\s*</(?:msup|msub|msubsup)>",
    re.I | re.S,
)
DUP_CHAR_RE = re.compile(r"第第\d+题")
LEADING_GLUE_RE = re.compile(r"^\s*\d{1,2}(?:[下列已知若求计算化简分解判断填空把如用设在当]|\[20\d{2})")


def has_math_blank(html: str) -> bool:
    for math in MATH_RE.finditer(html):
        markup = unescape(math.group())
        if MATH_BLANK_RE.search(markup) or FENCED_BLANK_RE.search(markup):
            return True
    return False


def inspect_question(q: dict, e: dict) -> dict:
    pages = e.get("pages") or []
    html = "\n".join(pg.get("html") or "" for pg in pages)
    text = prose(html) or e.get("source_semantic_text") or ""
    qtype = q["question_type"]
    hard_flags: list[str] = []
    soft_flags: list[str] = []

    if qtype == "待判断":
        hard_flags.append("pending_question_type: 题型为待判断，疑似非习题知识卡片或总结页")

    if qtype == "选择题":
        if not OPTION_HTML_RE.search(html) and not OPTION_TEXT_RE.search(text):
            hard_flags.append("mcq_missing_options: 标为选择题但源HTML/文本缺少选项A/B/C/D")

    if qtype == "填空题":
        if not (BLANK_RE.search(html) or BLANK_RE.search(unescape(text)) or has_math_blank(html)):
            hard_flags.append("fill_missing_blank: 标为填空题但源HTML无<span class='blank'>或下划线/括号空位")

    if qtype == "解答题":
        blanks = len(re.findall(r'class=["\'][^"\']*\bblank\b', html))
        scopes = native_original_scopes(e)
        if blanks == 1 and scopes == ["整题"] and len(text.strip()) <= 90 and not re.search(r"求证|证明|解答|先化简", text):
            soft_flags.append("solution_single_blank: 标为解答题但仅含单个填空槽且题干较短，核查是否应为填空题")

    if DECIMAL_SCRIPT_RE.search(html):
        hard_flags.append("mathml_decimal_script_ocr: 疑似MathML小数点掉落至上下标标签(OCR错位)")

    # Detect duplicate parent subitem numbers like (1)(2)(4)(4)(5)
    nums = [
        int(m.group(1))
        for m in re.finditer(r"(?:^|[\n\r\s；;。\.])[（(]\s*([1-9][0-9]?)\s*[）)]", prose(html, nested=True))
    ]
    if len(nums) >= 3 and len(nums) != len(set(nums)) and nums[0] == 1:
        # Ignore MCQ choices like A.(1)(2) B.(1)(3)
        if qtype != "选择题":
            hard_flags.append(f"duplicate_subitem_number: 非选择题分问序号出现重复/跳号 {nums}")

    if DUP_CHAR_RE.search(text):
        soft_flags.append("ocr_dup_prefix: 题干含重复字符（如'第第N题'）")
    if LEADING_GLUE_RE.search(text):
        soft_flags.append("leading_number_glue: 题首疑似粘连原卷题号")

    return {
        "qid": q["qid"],
        "source_key": q["source_key"],
        "question_type": qtype,
        "chapter": q["chapter"],
        "lesson": q["lesson"],
        "scopes_hint": native_original_scopes(e),
        "hard_flags": hard_flags,
        "soft_flags": soft_flags,
    }


def audit_wave(name: str) -> dict:
    w = wave(name)
    sel = read(w / "selected.json")
    exp = exported()
    items = [inspect_question(q, exp[q["qid"]]) for q in sel]
    hard = [x for x in items if x["hard_flags"]]
    soft = [x for x in items if x["soft_flags"]]
    counts = Counter(f.split(":")[0] for x in hard for f in x["hard_flags"])
    soft_counts = Counter(f.split(":")[0] for x in soft for f in x["soft_flags"])
    report = {
        "wave": name,
        "total": len(items),
        "hard_flag_count": len(hard),
        "soft_flag_count": len(soft),
        "hard_flag_types": dict(counts),
        "soft_flag_types": dict(soft_counts),
        "hard_items": hard,
        "soft_items": soft,
    }
    write(w / "preflight_audit.json", report)
    return report


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--wave", choices=[*WAVES, "all"], required=True)
    args = ap.parse_args()
    targets = list(WAVES) if args.wave == "all" else [args.wave]
    for name in targets:
        rep = audit_wave(name)
        print(
            f"[{name}] total={rep['total']} hard={rep['hard_flag_count']} {rep['hard_flag_types']} "
            f"soft={rep['soft_flag_count']} {rep['soft_flag_types']}"
        )


if __name__ == "__main__":
    main()
