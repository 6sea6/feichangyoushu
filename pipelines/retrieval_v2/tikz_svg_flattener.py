"""Flatten PyMuPDF path-outlined SVGs (produced by XeLaTeX -> PDF -> PyMuPDF via
`create-touch-math-courseware/scripts/compile_math.py`) into pure inline `<svg>` markup
100% compliant with `crates/core/src/question_edit.rs` SAFE_TAGS and SAFE_ATTRIBUTES.
"""

from __future__ import annotations

import copy
import re
import xml.etree.ElementTree as ET
from pathlib import Path

SAFE_SVG_TAGS = frozenset(
    {"svg", "g", "path", "line", "polyline", "polygon", "circle", "ellipse", "rect", "text"}
)
SAFE_SVG_ATTRS = frozenset(
    {
        "id",
        "class",
        "width",
        "height",
        "viewBox",
        "d",
        "x",
        "y",
        "x1",
        "y1",
        "x2",
        "y2",
        "cx",
        "cy",
        "r",
        "rx",
        "ry",
        "points",
        "fill",
        "stroke",
        "stroke-width",
        "stroke-dasharray",
        "stroke-linecap",
        "stroke-linejoin",
        "opacity",
        "text-anchor",
        "dominant-baseline",
        "font-size",
        "font-family",
        "font-style",
        "font-weight",
        "transform",
        "xmlns",
        "data-figure-id",
        "data-print-role",
        "data-print-complexity",
        "data-print-width-mm",
    }
)


def _local(tag: str) -> str:
    return tag.rsplit("}", 1)[-1] if "}" in tag else tag


def _combine_transforms(*parts: str | None) -> str | None:
    cleaned = [p.strip() for p in parts if p and p.strip()]
    return " ".join(cleaned) if cleaned else None


def _parse_float(val: str | None) -> float | None:
    if not val:
        return None
    m = re.match(r"^\s*([+-]?\d+(?:\.\d+)?)", val)
    return float(m.group(1)) if m else None


def _clean_attrs(raw_attrs: dict[str, str], *, is_root: bool = False) -> dict[str, str]:
    out: dict[str, str] = {}
    fallback_opacity: float | None = None
    for k, v in raw_attrs.items():
        lk = _local(k)
        # Reject any prefixed attribute (e.g. xlink:href, inkscape:*)
        if "}" in k:
            continue
        if lk in ("fill-opacity", "stroke-opacity"):
            fv = _parse_float(v)
            if fv is not None and fv < 0.999:
                fallback_opacity = fv if fallback_opacity is None else min(fallback_opacity, fv)
            continue
        if lk == "viewbox":
            lk = "viewBox"
        if lk not in SAFE_SVG_ATTRS:
            continue
        if lk == "id" and not is_root:
            # Drop font glyph IDs to avoid duplicate IDs when multiple figures appear on one page
            continue
        if "url(" in v.lower():
            continue
        out[lk] = v
    if fallback_opacity is not None and "opacity" not in out:
        out["opacity"] = f"{fallback_opacity:.3f}".rstrip("0").rstrip(".")
    return out


def _inline_node(node: ET.Element, defs: dict[str, ET.Element], parent_out: ET.Element) -> None:
    tag = _local(node.tag)
    if tag in ("defs", "clipPath", "metadata", "title", "desc", "style", "script"):
        return

    if tag == "use":
        href = None
        for k, v in node.attrib.items():
            if _local(k) == "href":
                href = v
                break
        if not href or not href.startswith("#"):
            return
        ref = defs.get(href[1:])
        if ref is None:
            return

        ux = _parse_float(node.attrib.get("x"))
        uy = _parse_float(node.attrib.get("y"))
        xy_tf = f"translate({ux:g},{uy:g})" if (ux or uy) else None
        use_tf = _combine_transforms(node.attrib.get("transform"), xy_tf)

        ref_copy = copy.deepcopy(ref)
        ref_tag = _local(ref_copy.tag)
        if ref_tag == "path":
            merged_attrs = dict(ref_copy.attrib)
            # Inherit non-transform presentation attrs from <use>
            for k, v in node.attrib.items():
                lk = _local(k)
                if "}" in k or lk in ("href", "x", "y", "transform", "id", "data-text"):
                    continue
                merged_attrs[lk] = v
            combined_tf = _combine_transforms(use_tf, ref_copy.attrib.get("transform"))
            if combined_tf:
                merged_attrs["transform"] = combined_tf
            cleaned = _clean_attrs(merged_attrs)
            if "fill" not in cleaned and "stroke" not in cleaned:
                cleaned["fill"] = "#000000"
            ET.SubElement(parent_out, "path", cleaned)
        else:
            # Wrap non-path ref in a <g> with combined transform
            g_attrs = _clean_attrs({k: v for k, v in node.attrib.items() if _local(k) not in ("href", "x", "y", "id", "data-text")})
            if use_tf:
                g_attrs["transform"] = use_tf
            g_el = ET.SubElement(parent_out, "g", g_attrs)
            _inline_node(ref_copy, defs, g_el)
        return

    if tag not in SAFE_SVG_TAGS:
        # Unwrap unknown container tags (like <symbol> or <switch>) if they have children
        for ch in node:
            _inline_node(ch, defs, parent_out)
        return

    cleaned = _clean_attrs(dict(node.attrib))
    el = ET.SubElement(parent_out, tag, cleaned)
    if node.text and tag == "text":
        el.text = node.text
    for ch in node:
        _inline_node(ch, defs, el)


def flatten_tikz_svg(
    raw_svg: str,
    *,
    pt_to_px: float = 1.3333,
    max_width_px: float = 340.0,
    min_width_px: float = 150.0,
) -> str:
    """Flatten a compiled PyMuPDF TikZ SVG into a standalone whitelist-clean inline `<svg>` string."""
    root = ET.fromstring(raw_svg)
    defs: dict[str, ET.Element] = {}
    for el in root.iter():
        el_id = el.attrib.get("id")
        if el_id:
            defs[el_id] = el

    vb = root.attrib.get("viewBox") or root.attrib.get("viewbox")
    w_pt = _parse_float(root.attrib.get("width"))
    h_pt = _parse_float(root.attrib.get("height"))
    if vb:
        parts = [float(x) for x in re.split(r"[\s,]+", vb.strip()) if x]
        if len(parts) == 4:
            vb_w, vb_h = parts[2], parts[3]
            if w_pt is None:
                w_pt = vb_w
            if h_pt is None:
                h_pt = vb_h
    else:
        vb_w = w_pt or 240.0
        vb_h = h_pt or 180.0
        vb = f"0 0 {vb_w:g} {vb_h:g}"

    # Convert XeLaTeX pt dimensions cleanly to CSS px while keeping proportional bounds
    disp_w = (w_pt or vb_w) * pt_to_px
    disp_h = (h_pt or vb_h) * pt_to_px
    if disp_w > max_width_px and disp_w > 0:
        scale = max_width_px / disp_w
        disp_w *= scale
        disp_h *= scale
    elif disp_w < min_width_px and disp_w > 0:
        # Don't over-blow tiny symbols like Q400/Q403 beyond 1.5x
        scale = min(1.5, min_width_px / disp_w)
        disp_w *= scale
        disp_h *= scale

    out_root = ET.Element(
        "svg",
        {
            "xmlns": "http://www.w3.org/2000/svg",
            "viewBox": vb,
            "width": f"{round(disp_w)}",
            "height": f"{round(disp_h)}",
            "data-print-role": "diagram",
            "data-print-complexity": "standard",
        },
    )

    for ch in root:
        _inline_node(ch, defs, out_root)

    ET.register_namespace("", "http://www.w3.org/2000/svg")
    # Use explicit closing tags (<path ...></path>) so html5ever TokenSink depth tracking
    # (which ignores self_closing on SVG elements) stays flat even for dense grids.
    xml_str = ET.tostring(out_root, encoding="unicode", short_empty_elements=False)
    # Ensure exact clean opening <svg xmlns="..."> without ns0 prefixes
    xml_str = xml_str.replace("ns0:", "").replace(":ns0", "")
    # Verify round-trip parse and zero disallowed tags/attributes
    check = ET.fromstring(xml_str)
    for node in check.iter():
        t = _local(node.tag)
        assert t in SAFE_SVG_TAGS, f"Disallowed tag remained after flatten: {t}"
        for ak, av in node.attrib.items():
            lak = _local(ak)
            assert "}" not in ak, f"Namespaced attr remained: {ak}"
            assert lak in SAFE_SVG_ATTRS, f"Disallowed attr remained: {lak}"
            assert "url(" not in av.lower(), f"url() remained in {lak}"
    return xml_str


if __name__ == "__main__":
    import sys

    if len(sys.argv) < 2:
        print("用法：python tikz_svg_flattener.py <SVG目录>", file=sys.stderr)
        sys.exit(2)
    sample_dir = Path(sys.argv[1])
    for p in sorted(sample_dir.glob("*.svg")):
        raw = p.read_text(encoding="utf-8")
        flat = flatten_tikz_svg(raw)
        print(f"{p.name}: raw={len(raw)}B -> flat={len(flat)}B (OK)")
