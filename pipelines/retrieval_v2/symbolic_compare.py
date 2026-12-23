"""Zero-eval exact symbolic math comparator for Retrieval V3 reference verification.

Supports exact algebraic, radical, factorization, coordinate, equation/inequality,
and per-scope multi-part comparison using a strict recursive-descent parser directly
into SymPy exact objects (Rational, sqrt, root, Symbol, Tuple, Relational).
Never calls eval(), exec(), or arbitrary sympify() on untrusted strings; fails closed
to 'uncertain' on prose, approximations, conditionals, or unparseable expressions.
"""
from __future__ import annotations

from dataclasses import dataclass
from decimal import Decimal, InvalidOperation
from fractions import Fraction
from html import unescape
import re
from typing import Any
import xml.etree.ElementTree as ET

import sympy as sp

from math_text import html_to_readable

FULLWIDTH_MATH_TRANS = str.maketrans(
    "０１２３４５６７８９＋－−×·⋅÷／（）［］，＝＜＞≤≥≠ＡＢＣＤＥＦＧＨＩＪＫＬＭＮＯＰＱＲＳＴＵＶＷＸＹＺａｂｃｄｅｆｇｈｉｊｋｌｍｎｏｐｑｒｓｔｕｖｗｘｙｚ",
    "0123456789+--***//()[],=<>≤≥≠ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz",
)
SUPERSCRIPT_DIGITS = {
    "⁰": "0", "¹": "1", "²": "2", "³": "3", "⁴": "4",
    "⁵": "5", "⁶": "6", "⁷": "7", "⁸": "8", "⁹": "9",
}
APPROX_OR_PROSE_RE = re.compile(
    r"约|大约|保留|精确到|略|证明|如图|如图所示|理由|答[：:]|∴|∵|当|若|如果|满足|否则|分别|依次|对应|sin|cos|tan|cot|log|ln|\.\.\.|…",
    re.I,
)
FACTOR_STEM_RE = re.compile(r"因式分解|分解因式")
SIMPLIFY_RADICAL_STEM_RE = re.compile(r"最简二次根式|化简")
MAX_TOKENS = 96
MAX_EXPONENT_ABS = 20
MAX_DEPTH = 14


@dataclass(frozen=True)
class ParsedMath:
    kind: str  # "expr" | "tuple" | "eq" | "rel"
    value: Any  # SymPy Expr | tuple[Expr,...] | tuple[str, Expr, Expr]
    is_factored_top: bool = False
    has_unsimplified_radical: bool = False


class _ParseError(ValueError):
    pass


def _expand_unicode_superscripts(s: str) -> str:
    out: list[str] = []
    i = 0
    n = len(s)
    while i < n:
        ch = s[i]
        if ch in SUPERSCRIPT_DIGITS:
            digits = []
            while i < n and s[i] in SUPERSCRIPT_DIGITS:
                digits.append(SUPERSCRIPT_DIGITS[s[i]])
                i += 1
            out.append("^(" + "".join(digits) + ")")
        else:
            out.append(ch)
            i += 1
    return "".join(out)


def _normalize_math_text(raw: str) -> str:
    s = unescape(raw or "").strip()
    s = _expand_unicode_superscripts(s)
    s = s.translate(FULLWIDTH_MATH_TRANS)
    s = s.replace("≤", "<=").replace("≥", ">=").replace("≠", "!=")
    s = s.replace("−", "-").replace("–", "-").replace("—", "-")
    s = s.replace("∙", "*").replace("•", "*")
    s = re.sub(r"\s+", " ", s).strip()
    return s


def _tokenize(s: str) -> list[tuple[str, str]]:
    tokens: list[tuple[str, str]] = []
    i = 0
    n = len(s)
    while i < n:
        if len(tokens) >= MAX_TOKENS:
            raise _ParseError("too many tokens")
        ch = s[i]
        if ch.isspace():
            i += 1
            continue
        if s[i : i + 2] in ("<=", ">=", "!="):
            tokens.append(("REL", s[i : i + 2]))
            i += 2
            continue
        if ch in ("<", ">", "="):
            tokens.append(("EQ" if ch == "=" else "REL", ch))
            i += 1
            continue
        if ch in "+-*/^(),":
            tokens.append((ch, ch))
            i += 1
            continue
        if ch == "[":
            tokens.append(("(", "("))
            i += 1
            continue
        if ch == "]":
            tokens.append((")", ")"))
            i += 1
            continue
        if ch in ("√", "∛", "∜"):
            tokens.append(("ROOT", ch))
            i += 1
            continue
        if ch == "π":
            tokens.append(("PI", "pi"))
            i += 1
            continue
        if ch.isdigit() or (ch == "." and i + 1 < n and s[i + 1].isdigit()):
            j = i
            dots = 0
            while j < n and (s[j].isdigit() or s[j] == "."):
                if s[j] == ".":
                    dots += 1
                j += 1
            if dots > 1:
                raise _ParseError("malformed number")
            tokens.append(("NUM", s[i:j]))
            i = j
            continue
        if ch.isascii() and ch.isalpha():
            # Check for explicit 'pi' or 'sqrt' tokens; otherwise split single-letter math variables (e.g. 2xy -> 2*x*y).
            low_rem = s[i:].lower()
            if low_rem.startswith("sqrt") and (i + 4 >= n or not s[i + 4].isalpha()):
                tokens.append(("ROOT", "√"))
                i += 4
                continue
            if low_rem.startswith("pi") and (i + 2 >= n or not s[i + 2].isalpha()):
                tokens.append(("PI", "pi"))
                i += 2
                continue
            # Single variable letter (optionally with single-digit subscript like x_1).
            var = ch
            j = i + 1
            if j + 1 < n and s[j] == "_" and s[j + 1].isdigit():
                k = j + 1
                while k < n and s[k].isdigit():
                    k += 1
                var = s[i:k]
                j = k
            tokens.append(("VAR", var))
            i = j
            continue
        raise _ParseError(f"unsupported char {ch!r}")
    return tokens


class _RDParser:
    def __init__(self, tokens: list[tuple[str, str]]) -> None:
        self.tokens = tokens
        self.pos = 0
        self.depth = 0
        self.has_unsimplified_radical = False

    def peek(self) -> tuple[str, str] | None:
        return self.tokens[self.pos] if self.pos < len(self.tokens) else None

    def consume(self, expected: str | None = None) -> tuple[str, str]:
        tok = self.peek()
        if tok is None:
            raise _ParseError("unexpected EOF")
        if expected is not None and tok[0] != expected:
            raise _ParseError(f"expected {expected}, got {tok}")
        self.pos += 1
        return tok

    def _enter(self) -> None:
        self.depth += 1
        if self.depth > MAX_DEPTH:
            raise _ParseError("max nesting depth exceeded")

    def _leave(self) -> None:
        self.depth -= 1

    def parse_top(self) -> ParsedMath:
        if not self.tokens:
            raise _ParseError("empty tokens")
        # Coordinate tuple: (e1, e2, ...) covering the entire input.
        if self.peek() == ("(", "("):
            saved = self.pos
            try:
                self.consume("(")
                items = [self.parse_expr()]
                while self.peek() == (",", ","):
                    self.consume(",")
                    items.append(self.parse_expr())
                self.consume(")")
                if len(items) >= 2 and self.peek() is None:
                    return ParsedMath(
                        kind="tuple",
                        value=tuple(items),
                        has_unsimplified_radical=self.has_unsimplified_radical,
                    )
            except _ParseError:
                pass
            self.pos = saved
            self.depth = 0
            self.has_unsimplified_radical = False

        lhs, lhs_factored = self.parse_expr_with_form()
        nxt = self.peek()
        if nxt is None:
            return ParsedMath(
                kind="expr",
                value=lhs,
                is_factored_top=lhs_factored,
                has_unsimplified_radical=self.has_unsimplified_radical,
            )
        if nxt[0] in ("EQ", "REL"):
            op_kind, op = self.consume()
            rhs, _ = self.parse_expr_with_form()
            if self.peek() is not None:
                raise _ParseError("trailing tokens after relation")
            return ParsedMath(
                kind="eq" if op_kind == "EQ" else "rel",
                value=(op, lhs, rhs),
                has_unsimplified_radical=self.has_unsimplified_radical,
            )
        raise _ParseError(f"unexpected trailing token {nxt}")

    def parse_expr(self) -> sp.Expr:
        expr, _ = self.parse_expr_with_form()
        return expr

    def parse_expr_with_form(self) -> tuple[sp.Expr, bool]:
        self._enter()
        try:
            term, term_factored = self.parse_mul_with_form()
            had_add = False
            while self.peek() is not None and self.peek()[0] in ("+", "-"):
                had_add = True
                op = self.consume()[0]
                rhs, _ = self.parse_mul_with_form()
                term = term + rhs if op == "+" else term - rhs
            return term, (term_factored and not had_add)
        finally:
            self._leave()

    def _starts_implicit_factor(self) -> bool:
        tok = self.peek()
        if tok is None:
            return False
        return tok[0] in ("VAR", "PI", "ROOT", "(")

    def parse_mul_with_form(self) -> tuple[sp.Expr, bool]:
        self._enter()
        try:
            val, f_count, has_pow_poly, has_poly_group = self.parse_unary_with_form()
            while self.peek() is not None:
                tok = self.peek()
                if tok[0] in ("*", "/"):
                    op = self.consume()[0]
                    rhs, rf, rp, rg = self.parse_unary_with_form()
                    if op == "*":
                        val = val * rhs
                        f_count += rf
                        has_pow_poly = has_pow_poly or rp
                        has_poly_group = has_poly_group or rg
                    else:
                        if rhs == 0:
                            raise _ParseError("division by zero")
                        if any(
                            isinstance(node, sp.Pow) and node.exp.is_Rational and not node.exp.is_Integer
                            for node in sp.preorder_traversal(rhs)
                        ):
                            self.has_unsimplified_radical = True
                        val = val / rhs
                        f_count = 0
                        has_pow_poly = False
                        has_poly_group = False
                elif self._starts_implicit_factor():
                    rhs, rf, rp, rg = self.parse_pow_with_form()
                    val = val * rhs
                    f_count += rf
                    has_pow_poly = has_pow_poly or rp
                    has_poly_group = has_poly_group or rg
                else:
                    break
            is_factored = has_pow_poly or (f_count >= 2 and (has_poly_group or bool(val.free_symbols)))
            return val, is_factored
        finally:
            self._leave()

    def parse_unary_with_form(self) -> tuple[sp.Expr, int, bool, bool]:
        tok = self.peek()
        if tok is not None and tok[0] in ("+", "-"):
            op = self.consume()[0]
            val, fc, hp, hg = self.parse_unary_with_form()
            return (-val if op == "-" else val), fc, hp, hg
        return self.parse_pow_with_form()

    def parse_pow_with_form(self) -> tuple[sp.Expr, int, bool, bool]:
        base, is_group_add = self.parse_atom()
        is_nontrivial_num = bool(base.is_Number and base not in (1, -1))
        factor_weight = 1 if (base.free_symbols or is_group_add or is_nontrivial_num) else 0
        if self.peek() == ("^", "^"):
            self.consume("^")
            exp_val, _, _, _ = self.parse_unary_with_form()
            if not exp_val.is_Integer or abs(int(exp_val)) > MAX_EXPONENT_ABS:
                raise _ParseError("unsupported exponent")
            exp_int = int(exp_val)
            return sp.Pow(base, exp_int), factor_weight, (is_group_add and exp_int >= 2), is_group_add
        return base, factor_weight, False, is_group_add

    def _check_radical_simplified(self, rad: sp.Expr, index: int) -> None:
        if index == 2 and rad.is_Rational:
            num, den = sp.fraction(rad)
            if den != 1:
                self.has_unsimplified_radical = True
                return
            if num.is_Integer and int(num) > 1:
                factors = sp.factorint(int(num))
                if any(exp >= 2 for exp in factors.values()):
                    self.has_unsimplified_radical = True

    def parse_atom(self) -> tuple[sp.Expr, bool]:
        tok = self.peek()
        if tok is None:
            raise _ParseError("expected atom")
        kind, val = tok
        if kind == "NUM":
            self.consume("NUM")
            try:
                fr = Fraction(Decimal(val))
                return sp.Rational(fr.numerator, fr.denominator), False
            except (InvalidOperation, ValueError) as exc:
                raise _ParseError(str(exc)) from exc
        if kind == "PI":
            self.consume("PI")
            return sp.pi, False
        if kind == "VAR":
            self.consume("VAR")
            return sp.Symbol(val), False
        if kind == "ROOT":
            self.consume("ROOT")
            idx = 2 if val == "√" else (3 if val == "∛" else 4)
            if self.peek() == ("(", "("):
                self.consume("(")
                rad = self.parse_expr()
                self.consume(")")
            else:
                rad, _ = self.parse_atom()
            self._check_radical_simplified(rad, idx)
            expr = sp.sqrt(rad) if idx == 2 else sp.root(rad, idx)
            return expr, False
        if kind == "(":
            self.consume("(")
            inner, _ = self.parse_expr_with_form()
            self.consume(")")
            return inner, isinstance(inner, sp.Add)
        raise _ParseError(f"unexpected atom {tok}")


def parse_symbolic_math(fragment_html: str) -> ParsedMath | None:
    """Safely parse a single HTML/MathML/plain-text math fragment into ParsedMath (or None)."""
    frag = (fragment_html or "").strip()
    if not frag:
        return None
    # Reject complex multi-element prose / tables / images / SVG.
    if re.search(r"<(?:svg|img|table|ul|ol|div)\b", frag, flags=re.I):
        return None
    readable = html_to_readable(frag).strip()
    if not readable or "\n" in readable or len(readable) > 180:
        return None
    if APPROX_OR_PROSE_RE.search(readable):
        return None
    norm = _normalize_math_text(readable)
    if not norm:
        return None
    # Strip trailing period.
    norm = norm.rstrip(".").strip()
    if not norm:
        return None
    try:
        tokens = _tokenize(norm)
        parser = _RDParser(tokens)
        return parser.parse_top()
    except _ParseError:
        return None


def parse_symbolic_math_branches(
    fragment_html: str,
    *,
    unit_canonical: dict[str, str] | None = None,
    unit_keys_desc: list[str] | None = None,
) -> list[tuple[ParsedMath, str]] | None:
    """Parse an atom (optionally with trailing unit and/or single '±') into 1 or 2 exact (ParsedMath, unit) branches."""
    frag = (fragment_html or "").strip()
    if not frag:
        return None
    if re.search(r"<(?:svg|img|table|ul|ol|div)\b", frag, flags=re.I):
        return None
    readable = html_to_readable(frag).strip()
    if not readable or "\n" in readable or len(readable) > 180:
        return None
    if APPROX_OR_PROSE_RE.search(readable):
        return None
    body = readable.rstrip(".。 ").strip()
    unit = ""
    if unit_canonical and unit_keys_desc:
        for u in unit_keys_desc:
            if body.endswith(u):
                cand = body[: -len(u)].strip()
                if cand:
                    body = cand
                    unit = unit_canonical[u]
                    break
    if "±" in body:
        if body.count("±") > 1:
            return None
        plus_s = body.replace("±", "+", 1).lstrip("+").strip()
        minus_s = body.replace("±", "-", 1).strip()
        p1 = parse_symbolic_math(plus_s)
        p2 = parse_symbolic_math(minus_s)
        if p1 is None or p2 is None:
            return None
        return [(p1, unit), (p2, unit)]
    parsed = parse_symbolic_math(body)
    if parsed is None:
        return None
    return [(parsed, unit)]


def compare_symbolic_unordered_sets(
    blind_items: list[tuple[ParsedMath, str]],
    ref_items: list[tuple[ParsedMath, str]],
    *,
    stem_text: str = "",
) -> tuple[str, str]:
    """Compare two unordered branch sets (e.g. from '或' / '±') using exact symbolic equivalence."""
    b_units = {u for _, u in blind_items}
    r_units = {u for _, u in ref_items}
    if b_units != r_units:
        if "" in b_units or "" in r_units:
            return "uncertain", f"一侧带单位一侧未带单位（{sorted(b_units)} vs {sorted(r_units)}），需核对题面预印单位"
        return "conflict", f"单位不一致：{sorted(b_units)} vs {sorted(r_units)}"

    # Deduplicate each side by exact equivalence (preserving any uncertain form flags).
    if len(blind_items) != len(ref_items):
        return "conflict", f"解集分支数不一致（{len(blind_items)} vs {len(ref_items)}）"

    used_ref: set[int] = set()
    uncertain_reasons: list[str] = []
    for bm, bu in blind_items:
        matched_idx = None
        uncertain_idx = None
        uncertain_msg = ""
        for idx, (rm, ru) in enumerate(ref_items):
            if idx in used_ref or bu != ru:
                continue
            v, basis = parsed_math_equivalent(bm, rm, stem_text=stem_text)
            if v == "agree":
                matched_idx = idx
                break
            if v == "uncertain" and uncertain_idx is None:
                uncertain_idx = idx
                uncertain_msg = basis
        if matched_idx is not None:
            used_ref.add(matched_idx)
        elif uncertain_idx is not None:
            used_ref.add(uncertain_idx)
            uncertain_reasons.append(uncertain_msg)
        else:
            return "conflict", "符号代数/根式解集与参考答案不等价"

    if uncertain_reasons:
        return "uncertain", uncertain_reasons[0]
    return "agree", "符号代数/根式解集精确等价"


def _exprs_equal(a: sp.Expr, b: sp.Expr) -> bool:
    try:
        diff = sp.expand(a - b)
        if diff == 0:
            return True
        if sp.simplify(diff) == 0:
            return True
        # Handle nested radicals / rationalized denominators via radsimp.
        if sp.simplify(sp.radsimp(a) - sp.radsimp(b)) == 0:
            return True
        return False
    except Exception:
        return False


def _normalize_rel(op: str, lhs: sp.Expr, rhs: sp.Expr) -> tuple[str, sp.Expr]:
    """Normalize inequality so standard form is (op, expr) meaning `expr <op> 0` with op in ('<', '<=', '!=')."""
    if op == "<":
        return "<", sp.expand(lhs - rhs)
    if op == "<=":
        return "<=", sp.expand(lhs - rhs)
    if op == ">":
        return "<", sp.expand(rhs - lhs)
    if op == ">=":
        return "<=", sp.expand(rhs - lhs)
    return "!=", sp.expand(lhs - rhs)


def _proportional_nonzero(e1: sp.Expr, e2: sp.Expr, *, require_positive: bool = False) -> bool:
    if e1 == 0 and e2 == 0:
        return True
    if e1 == 0 or e2 == 0:
        return False
    try:
        ratio = sp.simplify(e1 / e2)
        if not ratio.is_Number or ratio.free_symbols:
            return False
        if ratio == 0:
            return False
        if require_positive and not (ratio.is_positive is True):
            return False
        return True
    except Exception:
        return False


def parsed_math_equivalent(
    a: ParsedMath,
    b: ParsedMath,
    *,
    stem_text: str = "",
) -> tuple[str, str]:
    """Compare two ParsedMath items; returns (verdict in {'agree','conflict','uncertain'}, basis)."""
    if a.kind != b.kind:
        return "uncertain", f"结构类型不同（{a.kind} vs {b.kind}），转独立核对"

    if a.kind == "tuple":
        if len(a.value) != len(b.value):
            return "conflict", f"坐标/元组维数不同（{len(a.value)} vs {len(b.value)}）"
        for x, y in zip(a.value, b.value):
            if not _exprs_equal(x, y):
                return "conflict", f"符号元组分量不等（{x} vs {y}）"
        return "agree", "符号元组/坐标各分量完全等价"

    if a.kind == "eq":
        _, l1, r1 = a.value
        _, l2, r2 = b.value
        d1 = sp.expand(l1 - r1)
        d2 = sp.expand(l2 - r2)
        if _proportional_nonzero(d1, d2, require_positive=False):
            return "agree", "等式两边符号完全等价"
        return "conflict", f"等式不等价（{l1}={r1} vs {l2}={r2}）"

    if a.kind == "rel":
        op1, l1, r1 = a.value
        op2, l2, r2 = b.value
        n_op1, d1 = _normalize_rel(op1, l1, r1)
        n_op2, d2 = _normalize_rel(op2, l2, r2)
        if n_op1 != n_op2:
            return "conflict", f"不等关系符号方向或严格性不一致（{op1} vs {op2}）"
        req_pos = n_op1 in ("<", "<=")
        if _proportional_nonzero(d1, d2, require_positive=req_pos):
            return "agree", "不等式/非等式符号完全等价"
        return "conflict", f"不等式不等价（{l1}{op1}{r1} vs {l2}{op2}{r2}）"

    # kind == "expr"
    ea: sp.Expr = a.value
    eb: sp.Expr = b.value
    if not _exprs_equal(ea, eb):
        return "conflict", f"符号代数/根式结果不等（{ea} vs {eb}）"

    # Guard 1: factorization form check (prevent unfactored x^2-1 matching (x-1)(x+1)).
    if FACTOR_STEM_RE.search(stem_text or ""):
        if a.is_factored_top != b.is_factored_top or not (a.is_factored_top and b.is_factored_top):
            return "uncertain", "因式分解题代数等值但因式乘积形态需复核（防未分解或半分解误放行）"
        return "agree", "因式分解结果代数等价且均为因式乘积形态"

    # Guard 2: simplified radical form check (prevent unsimplified √12 matching 2√3 when simplifying).
    if SIMPLIFY_RADICAL_STEM_RE.search(stem_text or "") and (
        a.has_unsimplified_radical or b.has_unsimplified_radical
    ):
        return "uncertain", "根式代数等值但含未化简根号形态，转独立核对"

    return "agree", "符号代数/根式表达式精确等价"


_SCOPE_SPLIT_RE = re.compile(
    r"(?:^|\n|[；;。！？])\s*(?:第\s*)?[（(]([1-9][0-9]?)[）)](?:\s*问)?\s*[：:、.．]?\s*"
)


def split_html_by_numbered_scopes(html: str, expected_scopes: list[str]) -> dict[str, str] | None:
    """Split a multi-part HTML answer into per-scope readable segments when explicit (1),(2)... markers align."""
    if not html or not expected_scopes or expected_scopes == ["整题"]:
        return None
    # Only support clean parent scopes 第（1）问..第（k）问 (nested ·① stays uncertain fail-closed).
    expected_nums: list[tuple[int, str]] = []
    for sc in expected_scopes:
        m = re.fullmatch(r"第（(\d+)）问", sc)
        if not m:
            return None
        expected_nums.append((int(m.group(1)), sc))

    txt = html_to_readable(html)
    if not txt:
        return None
    hits: list[tuple[int, int, int]] = []
    seen: set[int] = set()
    for m in _SCOPE_SPLIT_RE.finditer(txt):
        num = int(m.group(1))
        if num not in seen and num == len(seen) + 1:
            seen.add(num)
            hits.append((num, m.start(), m.end()))
    if len(hits) != len(expected_nums) or [h[0] for h in hits] != [n for n, _ in expected_nums]:
        return None
    out: dict[str, str] = {}
    for idx, ((_num, _st, end), (_, sc)) in enumerate(zip(hits, expected_nums)):
        nxt = hits[idx + 1][1] if idx + 1 < len(hits) else len(txt)
        out[sc] = txt[end:nxt].strip()
    return out


def extract_terminal_conclusion(scope_text: str) -> str:
    """Extract the final compact mathematical conclusion from a short per-scope answer segment."""
    lines = [ln.strip() for ln in (scope_text or "").splitlines() if ln.strip()]
    if not lines:
        return ""
    last = lines[-1]
    # Strip common conclusion prefixes (∴ / 原式= / 答案： / 解得 / 即)
    last = re.sub(r"^(?:解[：:]|答[：:]|∴|即|故|解得|原式\s*=\s*)+", "", last).strip()
    # If chained equalities "= ... = final", keep the final RHS only when no prose precedes it.
    if "=" in last and not re.search(r"^[a-zA-Z]\s*=", last):
        parts = [p.strip() for p in last.split("=")]
        if parts[-1]:
            last = parts[-1]
    return last.rstrip(".。 ").strip()
