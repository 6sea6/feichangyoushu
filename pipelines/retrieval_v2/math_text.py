"""Convert HTML + Presentation MathML into compact, formula-preserving readable text for LLM prompts."""
from __future__ import annotations

import re
import xml.etree.ElementTree as ET
from html import unescape
from html.parser import HTMLParser

SVG_RE = re.compile(r"<svg\b[^>]*>.*?</svg\s*>", re.I | re.S)
MATH_RE = re.compile(r"<math\b[^>]*>.*?</math\s*>", re.I | re.S)
VOID_TAGS = {"img", "br", "hr", "input", "meta", "link", "source", "wbr"}
BLOCK_TAGS = {"p", "div", "section", "article", "li", "tr", "h1", "h2", "h3", "h4", "blockquote", "br"}
HTML_TAGS = VOID_TAGS | BLOCK_TAGS | set(
    "span table td th tbody thead tfoot ul ol sub sup b i u strong em small "
    "header footer h5 h6 figure figcaption pre code a script style".split()
)
# Consume whole recognized tags so a comparison in a quoted attribute stays intact.
HTML_OR_LT_RE = re.compile(
    r"<!--.*?-->|</?(?:" + "|".join(sorted(HTML_TAGS)) + r")(?=[\s/>])"
    r"""(?:[^<>"']|"[^"]*"|'[^']*')*>|<""",
    re.I | re.S,
)


def _local(tag: str) -> str:
    return tag.rsplit("}", 1)[-1].lower()


def _group_script(text: str) -> str:
    if len(text) > 1 and not (text.startswith("(") and text.endswith(")")):
        return f"({text})"
    return text


def _render_node(el: ET.Element) -> str:
    tag = _local(el.tag)
    children = list(el)
    if tag in ("mi", "mn", "mo", "mtext", "ms"):
        return (el.text or "").strip()
    if tag == "mspace":
        return " "
    if tag == "mfrac" and len(children) >= 2:
        num, den = _render_node(children[0]), _render_node(children[1])
        return f"({num})/({den})"
    if tag == "msqrt":
        inner = "".join(_render_node(c) for c in children)
        return f"√({inner})"
    if tag == "mroot" and len(children) >= 2:
        rad, idx = _render_node(children[0]), _render_node(children[1])
        if idx == "3":
            return f"∛({rad})"
        if idx == "4":
            return f"∜({rad})"
        return f"root[{idx}]({rad})"
    if tag == "msup" and len(children) >= 2:
        base, sup = _render_node(children[0]), _render_node(children[1])
        if len(base) > 1 and not base.startswith("("):
            base = f"({base})"
        return f"{base}^{_group_script(sup)}"
    if tag == "msub" and len(children) >= 2:
        base, sub = _render_node(children[0]), _render_node(children[1])
        return f"{base}_{_group_script(sub)}"
    if tag == "msubsup" and len(children) >= 3:
        base, sub, sup = map(_render_node, children[:3])
        return f"{base}_{_group_script(sub)}^{_group_script(sup)}"
    if tag == "mfenced":
        separators = re.sub(r"[ \t\r\n]", "", el.get("separators", ","))
        pieces = []
        for index, child in enumerate(children):
            if index and separators:
                separator = separators[min(index - 1, len(separators) - 1)]
                pieces.append(f"{separator} ")
            pieces.append(_render_node(child))
        return el.get("open", "(") + "".join(pieces) + el.get("close", ")")
    if tag == "mphantom":
        return ""
    if tag == "mover" and len(children) >= 2:
        base, over = _render_node(children[0]), _render_node(children[1])
        if over in ("‾", "¯", "―", "—", "-", "_"):
            return f"overline({base})"
        if over in ("→", "⃗", "⟶"):
            return f"vec({base})"
        if over in ("⌒", "⌢", "︵"):
            return f"arc({base})"
        if over in ("·", "˙", "."):
            return f"dot({base})"
        return f"over({base},{over})"
    if tag == "munder" and len(children) >= 2:
        base, under = _render_node(children[0]), _render_node(children[1])
        return f"{base}_{_group_script(under)}"
    if tag == "munderover" and len(children) >= 3:
        base, under, over = map(_render_node, children[:3])
        return f"{base}_{_group_script(under)}^{_group_script(over)}"
    if tag == "menclose":
        inner = "".join(_render_node(c) for c in children)
        notation = (el.get("notation") or "").lower()
        if "radical" in notation:
            return f"√({inner})"
        if "top" in notation:
            return f"overline({inner})"
        return inner
    if tag == "mmultiscripts" and children:
        base = _render_node(children[0])
        post_parts: list[str] = []
        pre_parts: list[str] = []
        in_pre = False
        idx = 1
        while idx < len(children):
            if _local(children[idx].tag) == "mprescripts":
                in_pre = True
                idx += 1
                continue
            sub_txt = _render_node(children[idx]) if _local(children[idx].tag) != "none" else ""
            sup_txt = (
                _render_node(children[idx + 1])
                if (idx + 1 < len(children) and _local(children[idx + 1].tag) != "none")
                else ""
            )
            seg = (f"_{_group_script(sub_txt)}" if sub_txt else "") + (f"^{_group_script(sup_txt)}" if sup_txt else "")
            if seg:
                (pre_parts if in_pre else post_parts).append(seg)
            idx += 2
        return "".join(pre_parts) + base + "".join(post_parts)
    if tag == "mtable":
        rows = [" ".join(_render_node(td) for td in tr) for tr in children]
        return " { " + " ; ".join(r for r in rows if r.strip()) + " } "
    if tag in ("mrow", "math", "mstyle", "mpadded", "mtd", "mtr"):
        return "".join(_render_node(c) for c in children)
    parts = [el.text or ""]
    for c in children:
        parts.append(_render_node(c))
        parts.append(c.tail or "")
    return "".join(parts)


def mathml_to_text(math_html: str) -> str:
    try:
        # Remove default/unknown entities safely before XML parse
        cleaned = re.sub(r"&(?!amp;|lt;|gt;|quot;|apos;|#)", " ", math_html)
        root = ET.fromstring(cleaned)
        return re.sub(r"\s+", " ", _render_node(root)).strip()
    except Exception:
        return re.sub(r"\s+", " ", unescape(re.sub(r"<[^>]+>", "", math_html))).strip()


class _TextExtractor(HTMLParser):
    def __init__(self) -> None:
        super().__init__()
        self.out: list[str] = []
        self.skip = 0
        self._stack: list[tuple[str, str, int, list[list[str]]]] = []
        # Each stack frame: (tag, mode, depth_marker, buffers)
        # modes: "normal" | "fraction" | "fraction_part" | "sup" | "sub"

    def _emit(self, text: str) -> None:
        for idx in range(len(self._stack) - 1, -1, -1):
            _, mode, _, bufs = self._stack[idx]
            if mode in ("fraction_part", "sup", "sub") and bufs:
                bufs[-1].append(text)
                return
            if mode == "fraction":
                return
        self.out.append(text)

    def handle_starttag(self, tag: str, attrs) -> None:
        t = tag.lower()
        if t in ("script", "style"):
            self.skip += 1
            return
        if self.skip > 0:
            return
        amap = dict(attrs)
        classes = set((amap.get("class") or "").split())
        if t == "span" and "blank" in classes:
            self._emit(" ____ ")
            if t not in VOID_TAGS:
                self._stack.append((t, "normal", 0, []))
            return
        if t == "span" and "fraction" in classes:
            self._stack.append((t, "fraction", 0, []))
            return
        if self._stack and self._stack[-1][1] == "fraction" and t not in VOID_TAGS:
            part_buf: list[str] = []
            self._stack[-1][3].append(part_buf)
            self._stack.append((t, "fraction_part", 0, [part_buf]))
            return
        if t in ("sup", "sub"):
            self._stack.append((t, t, 0, [[]]))
            return
        if t in BLOCK_TAGS:
            self._emit("\n")
        if t not in VOID_TAGS:
            self._stack.append((t, "normal", 0, []))

    def handle_endtag(self, tag: str) -> None:
        t = tag.lower()
        if t in ("script", "style") and self.skip > 0:
            self.skip -= 1
            return
        if self.skip > 0 or not self._stack:
            return
        # Pop matching frame
        for idx in range(len(self._stack) - 1, -1, -1):
            if self._stack[idx][0] == t:
                _, mode, _, bufs = self._stack.pop(idx)
                if mode == "fraction":
                    parts = ["".join(b).strip() for b in bufs]
                    if len(parts) == 2:
                        self._emit(f"({parts[0]})/({parts[1]})")
                    else:
                        self._emit("".join(parts))
                elif mode == "sup":
                    txt = "".join(bufs[0]).strip()
                    if txt:
                        self._emit(f"^{_group_script(txt)}")
                elif mode == "sub":
                    txt = "".join(bufs[0]).strip()
                    if txt:
                        self._emit(f"_{_group_script(txt)}")
                return

    def handle_data(self, data: str) -> None:
        if self.skip == 0:
            self._emit(data)


_SVG_TITLE_RE = re.compile(r"<title\b[^>]*>(.*?)</title\s*>", re.I | re.S)
_SVG_ARIA_RE = re.compile(r'\baria-label\s*=\s*["\']([^"\']+)["\']', re.I)
_PART_HEADING_RE = re.compile(r"(?m)^(?:[（(]([1-9][0-9]?)[）)]|第[（(]([1-9][0-9]?)[）)]问)")


def _replace_svg_with_hint(m: re.Match) -> str:
    raw = m.group(0)
    m_title = _SVG_TITLE_RE.search(raw)
    if m_title:
        title = re.sub(r"\s+", " ", unescape(re.sub(r"<[^>]+>", "", m_title.group(1)))).strip()
        if title:
            return f" [配图:{title[:48]}] "
    m_aria = _SVG_ARIA_RE.search(raw)
    if m_aria:
        aria = re.sub(r"\s+", " ", unescape(m_aria.group(1))).strip()
        if aria:
            return f" [配图:{aria[:48]}] "
    return " [配图] "


def html_to_readable(html: str) -> str:
    if not html:
        return ""
    s = SVG_RE.sub(_replace_svg_with_hint, html)
    slots: list[str] = []

    def _stash(m: re.Match) -> str:
        idx = len(slots)
        slots.append(mathml_to_text(m.group(0)))
        return f" @@MATHSLOT{idx}@@ "

    s = MATH_RE.sub(_stash, s)
    s = HTML_OR_LT_RE.sub(lambda m: "&lt;" if m.group() == "<" else m.group(), s)
    p = _TextExtractor()
    p.feed(s)
    p.close()
    text = unescape("".join(p.out))
    for idx, expr in enumerate(slots):
        text = text.replace(f"@@MATHSLOT{idx}@@", expr)
    lines = [re.sub(r"[ \t]+", " ", ln).strip() for ln in text.splitlines()]
    return "\n".join(ln for ln in lines if ln)


def _trim_preserving_tail(text: str, limit: int) -> str:
    s = text.strip()
    if len(s) <= limit:
        return s
    if limit < 80:
        return s[: max(1, limit - 1)] + "…"
    tail_len = min(110, max(48, limit // 4))
    head_len = max(20, limit - tail_len - 3)
    return s[:head_len].rstrip() + " … " + s[-tail_len:].lstrip()


def format_solution_for_edge_card(
    sol_html_or_text: str,
    *,
    is_html: bool = True,
    max_total_chars: int = 1200,
    min_per_part: int = 260,
) -> str:
    """Format solution text with per-part budget allocation so multi-part 第(2)/(3)问 are never amputated."""
    txt = html_to_readable(sol_html_or_text) if is_html else (sol_html_or_text or "").strip()
    if not txt or len(txt) <= max_total_chars:
        return txt

    # Locate subquestion starts (only first occurrence of each sequential part number).
    matches: list[tuple[int, int]] = []
    seen_nums: set[int] = set()
    for m in _PART_HEADING_RE.finditer(txt):
        num = int(m.group(1) or m.group(2))
        if num not in seen_nums and num == len(seen_nums) + 1:
            seen_nums.add(num)
            matches.append((num, m.start()))

    if len(matches) < 2:
        return _trim_preserving_tail(txt, max_total_chars)

    segments: list[str] = []
    preamble = txt[: matches[0][1]].strip()
    if preamble:
        segments.append(_trim_preserving_tail(preamble, min(180, max_total_chars // 6)))
    used = sum(len(s) for s in segments)
    rem_budget = max(min_per_part * len(matches), max_total_chars - used)
    per_part_budget = max(min_per_part, rem_budget // len(matches))

    for idx, (_num, pos) in enumerate(matches):
        end = matches[idx + 1][1] if idx + 1 < len(matches) else len(txt)
        part_txt = txt[pos:end].strip()
        segments.append(_trim_preserving_tail(part_txt, per_part_budget))
    return "\n".join(segments)
