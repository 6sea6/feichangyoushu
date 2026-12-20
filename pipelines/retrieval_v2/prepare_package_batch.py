"""Prepare and post-validate an isolated Retrieval V2 answer-authoring batch for any course package.

Unlike historical wave scripts bound to `qa/v2_full_2160` and 492-question baselines, this tool
consumes any `feichang-math.exe retrieval export` JSON directly:
  1. Preserves exact source bindings (`source_key`, `expected_revision`, `profile_revision`,
     `content_digest`, `asset_hashes`, `answer_digest`).
  2. Isolates short/formal `reference_answer_html` into `reference_answers_sealed.json` so blind
     solving has zero answer leakage, and assigns accurate `origin_hint` (`blind_solve` vs
     `no_reference_solve`).
  3. Packs deterministic batches under `<work-dir>/batches/` compatible with `answers.py`,
     `02b_prepare_tikz_groups.py`, and `02c_embed_wave_tikz.py --batch-dir <work-dir>`.
  4. Provides `--validate-ready` to run post-embed native `retrieval validate --data-dir` and
     enforce zero `style_warnings` before delivery.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import tempfile
import threading
from pathlib import Path
from typing import Any, Callable

from answers import answer_sidecar, strict_answer_sidecar
from common import BINDINGS, PIPE, SVG, digest, native, read, render, shards, write
from math_text import html_to_readable
from scopes import native_original_scopes

DEFAULT_GLOBAL_PNG_CACHE_DIR = Path(r"F:\LAB\AGENT\antigravity\cache\rendered_pngs")

DRAW_CUE_RE = re.compile(
    r"(?:画(?:出|一个|一幅|图)|作(?:出|图|对称|垂直平分线|角平分线)|尺规作图|补全图形|在网格中|在数轴上(?:表示|找出)|在图中标出)",
    re.S,
)
FIGURE_GROUP_RE = re.compile(
    r"<div\b[^>]*class=[\"'][^\"']*\bfigure-group\b[^\"']*[\"'][^>]*>(.*?)</div>\s*(?:</div>)?",
    re.I | re.S,
)
IMG_TAG_RE = re.compile(r"<img\b[^>]*>", re.I | re.S)
SRC_ATTR_RE = re.compile(r"\bsrc\s*=\s*[\"']([^\"']+)[\"']", re.I)
ALT_ATTR_RE = re.compile(r"\balt\s*=\s*[\"']([^\"']*)[\"']", re.I)
CAPTION_RE = re.compile(r"<div\b[^>]*class=[\"'][^\"']*\bfigure-caption\b[^\"']*[\"'][^>]*>(.*?)</div>", re.I | re.S)
HTML_TAG_RE = re.compile(r"<[^>]+>")
MAX_TOTAL_ATTACHMENTS = 10
RESERVED_TEXT_ATTACHMENTS = 2  # combined rules+examples doc + questions.md


def _sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _infer_need_draw(entry: dict, question_type: str = "") -> bool:
    if question_type == "选择题":
        return False
    text = str(entry.get("source_semantic_text") or "")
    return bool(DRAW_CUE_RE.search(text))


def _sanitize_label(raw: str, fallback: str) -> str:
    cleaned = HTML_TAG_RE.sub("", raw or "").strip()
    m_opt = re.fullmatch(r"([A-Ha-h])\.?", cleaned)
    if m_opt:
        return m_opt.group(1).upper()
    m_opt_alt = re.search(r"选项\s*([A-Ha-h])\b", cleaned)
    if m_opt_alt:
        return m_opt_alt.group(1).upper()
    cleaned = re.sub(r"\s+", "", cleaned)
    return cleaned[:18] if cleaned else fallback


def extract_ordered_page_assets(pages: list[dict], asset_hashes: dict[str, str]) -> list[tuple[str, str]]:
    """Return `(rel_path, human_label)` ordered by actual appearance in `pages[].html` (e.g. A, B, C, D)."""
    if not asset_hashes:
        return []
    by_name = {Path(rel).name: rel for rel in asset_hashes}
    joined = "\n".join(str(pg.get("html") or "") for pg in (pages or []))

    # First collect figure-group captions keyed by asset filename.
    caption_by_rel: dict[str, str] = {}
    for m_grp in re.finditer(
        r"<div\b[^>]*class=[\"'][^\"']*\bfigure-group\b[^\"']*[\"'][^>]*>(.*?)</div>(?=\s*(?:<div\b|$))",
        joined,
        flags=re.I | re.S,
    ):
        body = m_grp.group(1)
        m_src = SRC_ATTR_RE.search(body)
        if not m_src:
            continue
        rel = by_name.get(Path(m_src.group(1)).name)
        if not rel:
            continue
        m_cap = CAPTION_RE.search(body)
        if m_cap:
            cap_txt = HTML_TAG_RE.sub("", m_cap.group(1)).strip()
            if cap_txt:
                caption_by_rel[rel] = cap_txt

    ordered: list[tuple[str, str]] = []
    seen: set[str] = set()
    for m_img in IMG_TAG_RE.finditer(joined):
        tag = m_img.group(0)
        m_src = SRC_ATTR_RE.search(tag)
        if not m_src:
            continue
        rel = by_name.get(Path(m_src.group(1)).name)
        if not rel or rel in seen:
            continue
        seen.add(rel)
        fallback = f"fig{len(ordered) + 1}"
        cap = caption_by_rel.get(rel)
        if not cap:
            # Also peek immediately after <img> for sibling <div class="figure-caption">...</div>
            tail = joined[m_img.end() : m_img.end() + 180]
            m_tail_cap = re.match(
                r"\s*<div\b[^>]*class=[\"'][^\"']*\bfigure-caption\b[^\"']*[\"'][^>]*>(.*?)</div>",
                tail,
                flags=re.I | re.S,
            )
            if m_tail_cap:
                cap = HTML_TAG_RE.sub("", m_tail_cap.group(1)).strip()
        if not cap:
            m_alt = ALT_ATTR_RE.search(tag)
            cap = m_alt.group(1).strip() if m_alt else ""
        ordered.append((rel, _sanitize_label(cap, fallback)))

    for rel in asset_hashes:
        if rel not in seen:
            seen.add(rel)
            ordered.append((rel, f"fig{len(ordered) + 1}"))
    return ordered


def _is_c_drive(path: Path) -> bool:
    return path.drive.rstrip(":").upper() == "C"


def resolve_global_png_cache_dir(fallback_dir: Path | None = None) -> Path:
    """Resolve the shared immutable <asset_sha256>.png cache directory (F: default, env override, batch fallback, NEVER C:)."""
    override = os.environ.get("RETRIEVAL_V2_PNG_CACHE_DIR", "").strip()
    if override:
        cand = Path(override).expanduser().resolve()
        if _is_c_drive(cand):
            raise ValueError(f"RETRIEVAL_V2_PNG_CACHE_DIR must not reside on C: drive: {cand}")
        return cand
    if Path("F:/").exists():
        return DEFAULT_GLOBAL_PNG_CACHE_DIR
    if fallback_dir is not None:
        fb = Path(fallback_dir).resolve()
        if not _is_c_drive(fb):
            return fb
    return (PIPE.parents[1] / ".build/rendered_pngs").resolve()


def balanced_chunks(items: list[Any], max_per_chunk: int) -> list[list[Any]]:
    """Split items into minimum count of evenly balanced chunks (avoiding tiny tail batches)."""
    if not items:
        return []
    cap = max(1, int(max_per_chunk))
    count = (len(items) + cap - 1) // cap
    return [chunk for chunk in shards(list(items), count) if chunk]


def _pack_greedy_constrained(
    items: list[Any],
    *,
    max_items: int,
    max_weight: int,
    weight_fn: Callable[[Any], int],
) -> list[list[Any]]:
    groups: list[list[Any]] = []
    cur: list[Any] = []
    cur_w = 0
    for item in items:
        w = int(weight_fn(item))
        if cur and (len(cur) >= max_items or cur_w + w > max_weight):
            groups.append(cur)
            cur, cur_w = [], 0
        cur.append(item)
        cur_w += w
    if cur:
        groups.append(cur)
    return groups


def pack_balanced_constrained(
    items: list[Any],
    *,
    max_items: int,
    max_weight: int,
    weight_fn: Callable[[Any], int],
) -> list[list[Any]]:
    """Pack items respecting max_items & max_weight while balancing tail chunks without adding extra batches."""
    if not items:
        return []
    greedy = _pack_greedy_constrained(items, max_items=max_items, max_weight=max_weight, weight_fn=weight_fn)
    k = len(greedy)
    if k <= 1:
        return greedy
    bal_cap = (len(items) + k - 1) // k
    if bal_cap < max_items:
        balanced = _pack_greedy_constrained(items, max_items=bal_cap, max_weight=max_weight, weight_fn=weight_fn)
        if len(balanced) <= k:
            return balanced
    return greedy


def render_approved_assets_to_png(
    asset_paths: list[Path],
    cache_dir: Path | None = None,
    *,
    tmp_dir: Path | None = None,
    asset_sha_by_path: dict[str, str] | None = None,
    use_global_cache: bool = True,
) -> dict[str, Path]:
    """Convert approved .svg/.webp/.png assets into immutable RGB PNGs cached by <asset_sha256>.png."""
    from PIL import Image

    effective_cache_dir = (
        resolve_global_png_cache_dir(cache_dir)
        if use_global_cache
        else Path(cache_dir).resolve()
    )
    effective_cache_dir.mkdir(parents=True, exist_ok=True)
    sha_hints = asset_sha_by_path or {}
    out_map: dict[str, Path] = {}
    svgs_by_sha: dict[str, tuple[Path, Path, list[str]]] = {}

    for p in asset_paths:
        rp = Path(p).resolve()
        key = str(rp)
        if key in out_map or not rp.is_file():
            continue
        sha = sha_hints.get(key) or digest(rp)
        dst = effective_cache_dir / f"{sha}.png"
        if dst.is_file() and dst.stat().st_size > 0:
            out_map[key] = dst
            continue
        if rp.suffix.lower() == ".svg":
            if SVG.is_file():
                if sha in svgs_by_sha:
                    svgs_by_sha[sha][2].append(key)
                else:
                    svgs_by_sha[sha] = (rp, dst, [key])
            else:
                out_map[key] = rp
        else:
            try:
                tmp_png = effective_cache_dir / f".{sha}.{os.getpid()}.{threading.get_ident()}.tmp.png"
                with Image.open(rp) as im:
                    rgba = im.convert("RGBA")
                    white = Image.new("RGB", rgba.size, "white")
                    white.paste(rgba, mask=rgba.getchannel("A"))
                    white.save(tmp_png, "PNG")
                tmp_png.replace(dst)
                out_map[key] = dst
            except Exception:
                out_map[key] = rp

    if svgs_by_sha:
        stage_root = Path(tmp_dir).resolve() if tmp_dir is not None else (effective_cache_dir / "_tmp")
        stage_root.mkdir(parents=True, exist_ok=True)
        try:
            with tempfile.TemporaryDirectory(dir=stage_root) as stage_str:
                stage = Path(stage_str)
                in_dir = stage / "in"
                out_dir = stage / "out"
                in_dir.mkdir(parents=True, exist_ok=True)
                out_dir.mkdir(parents=True, exist_ok=True)
                staged_svgs: list[Path] = []
                for sha, (rp, _dst, _keys) in svgs_by_sha.items():
                    staged = in_dir / f"{sha}.svg"
                    shutil.copyfile(rp, staged)
                    staged_svgs.append(staged)
                render(staged_svgs, out_dir, tmp_dir=stage_root)
                for sha, (rp, dst, keys) in svgs_by_sha.items():
                    rendered = out_dir / f"{sha}.png"
                    if rendered.is_file() and rendered.stat().st_size > 0:
                        tmp_png = effective_cache_dir / f".{sha}.{os.getpid()}.{threading.get_ident()}.tmp.png"
                        try:
                            with Image.open(rendered) as im:
                                if im.mode in ("RGBA", "LA") or (im.mode == "P" and "transparency" in im.info):
                                    rgba = im.convert("RGBA")
                                    white = Image.new("RGB", rgba.size, "white")
                                    white.paste(rgba, mask=rgba.getchannel("A"))
                                    white.save(tmp_png, "PNG")
                                else:
                                    shutil.copyfile(rendered, tmp_png)
                            tmp_png.replace(dst)
                        except Exception:
                            shutil.copyfile(rendered, dst)
                        for key in keys:
                            out_map[key] = dst
                    else:
                        for key in keys:
                            out_map[key] = rp
        except Exception:
            for _sha, (rp, _dst, keys) in svgs_by_sha.items():
                for key in keys:
                    out_map[key] = rp
    return out_map


_CIRCLED_DIGITS = {
    **{chr(0x2460 + i): str(i + 1) for i in range(20)},  # ①..⑳
    **{chr(0x2474 + i): str(i + 1) for i in range(20)},  # ⑴..⒇
}


def sanitize_image_label(label: str, *, fallback: str = "fig", max_len: int = 24) -> str:
    """Convert raw figure labels (e.g. '图①', '选项A', '示意图') into clean ASCII tokens without '__' ambiguity."""
    text = str(label or "").strip()
    if text:
        chars = []
        for ch in text:
            if ch in _CIRCLED_DIGITS:
                chars.append(_CIRCLED_DIGITS[ch])
            elif 0xFF10 <= ord(ch) <= 0xFF19:
                chars.append(chr(ord(ch) - 0xFEE0))
            elif 0xFF21 <= ord(ch) <= 0xFF3A or 0xFF41 <= ord(ch) <= 0xFF5A:
                chars.append(chr(ord(ch) - 0xFEE0))
            else:
                chars.append(ch)
        text = "".join(chars)
        m_fig = re.fullmatch(r"图\s*(\d+[A-Za-z]?)", text)
        m_opt = re.fullmatch(r"选项\s*([A-Za-z0-9]+)", text)
        if m_fig:
            text = f"fig{m_fig.group(1)}"
        elif m_opt:
            text = f"opt{m_opt.group(1)}"
    safe = re.sub(r"[^A-Za-z0-9_.-]+", "_", text)
    safe = re.sub(r"_+", "_", safe).strip("_.-")[:max_len]
    return safe or fallback


def pack_labeled_pngs_for_job(
    *,
    labeled_pngs: list[tuple[str, Path]],
    out_dir: Path,
    max_attachments: int,
    img_prefix: str = "IMG",
    sheet_prefix: str = "SHEET",
) -> tuple[list[dict[str, str]], dict[str, str]]:
    """Pack labeled (label, png_path) into <= max_attachments crisp PNGs (individual if <= max, else compact 1x1/2x1/2x2 sheets)."""
    if not labeled_pngs:
        return [], {}
    from PIL import Image, ImageDraw, ImageFont

    out_dir.mkdir(parents=True, exist_ok=True)
    attachments: list[dict[str, str]] = []
    loc_by_label: dict[str, str] = {}

    if len(labeled_pngs) <= max_attachments:
        for idx, (lbl, src) in enumerate(labeled_pngs, 1):
            safe = sanitize_image_label(lbl, fallback=f"fig{idx}", max_len=40)
            ext = src.suffix.lower() or ".png"
            dst = out_dir / f"{img_prefix}_{idx:02d}_{safe}{ext}"
            dst.write_bytes(src.read_bytes())
            attachments.append({"path": str(dst.resolve()), "sha256": digest(dst)})
            loc_by_label[lbl] = dst.name
        return attachments, loc_by_label

    # Compact labeled grid sheets (up to 4 figures per sheet => up to max_attachments*4 figures).
    # Trailing chunks of 1 or 2 figures use compact 1x1 or 2x1 canvases instead of empty 2x2 quadrants.
    quad_names = ("TL", "TR", "BL", "BR")
    cell_w, cell_h, header_h = 800, 560, 42
    header_font = None
    for fpath in ("C:/Windows/Fonts/arialbd.ttf", "C:/Windows/Fonts/arial.ttf", "C:/Windows/Fonts/msyh.ttc"):
        if Path(fpath).is_file():
            try:
                header_font = ImageFont.truetype(fpath, 22)
                break
            except Exception:
                pass
    for s_idx in range(0, len(labeled_pngs), 4):
        chunk = labeled_pngs[s_idx : s_idx + 4]
        sheet_num = s_idx // 4 + 1
        cols = 1 if len(chunk) == 1 else 2
        rows = 1 if len(chunk) <= 2 else 2
        sheet = Image.new("RGB", (cell_w * cols, (cell_h + header_h) * rows), "white")
        draw = ImageDraw.Draw(sheet)
        if cols == 2:
            draw.line([(cell_w, 0), (cell_w, sheet.height)], fill="#cbd5e1", width=2)
        if rows == 2:
            draw.line([(0, cell_h + header_h), (sheet.width, cell_h + header_h)], fill="#cbd5e1", width=2)
        sheet_name = f"{sheet_prefix}_{sheet_num:02d}.png"
        for q_i, (lbl, src) in enumerate(chunk):
            gx, gy = (q_i % cols) * cell_w, (q_i // cols) * (cell_h + header_h)
            draw.rectangle([(gx + 2, gy + 2), (gx + cell_w - 2, gy + header_h - 2)], fill="#f1f5f9")
            header_text = lbl if len(chunk) == 1 else f"[{quad_names[q_i]}] {lbl}"
            draw.text((gx + 12, gy + 8), header_text, fill="#0f172a", font=header_font)
            with Image.open(src) as im:
                if im.mode in ("RGBA", "LA") or (im.mode == "P" and "transparency" in im.info):
                    rgba = im.convert("RGBA")
                    pic = Image.new("RGB", rgba.size, "white")
                    pic.paste(rgba, mask=rgba.getchannel("A"))
                else:
                    pic = im.convert("RGB")
                pic.thumbnail((cell_w - 24, cell_h - 16), Image.Resampling.LANCZOS)
                px = gx + (cell_w - pic.width) // 2
                py = gy + header_h + (cell_h - pic.height) // 2
                sheet.paste(pic, (px, py))
            loc_by_label[lbl] = sheet_name if len(chunk) == 1 else f"{sheet_name}[{quad_names[q_i]}]"
        dst = out_dir / sheet_name
        sheet.save(dst, "PNG")
        attachments.append({"path": str(dst.resolve()), "sha256": digest(dst)})
    return attachments, loc_by_label


def _load_source_keys(path: Path | None) -> set[str] | None:
    if path is None:
        return None
    raw = path.read_text(encoding="utf-8-sig").strip()
    if not raw:
        return set()
    if raw.startswith("[") or raw.startswith("{"):
        parsed = json.loads(raw)
        if isinstance(parsed, list):
            return {str(x).strip() for x in parsed if str(x).strip()}
        if isinstance(parsed, dict) and isinstance(parsed.get("source_keys"), list):
            return {str(x).strip() for x in parsed["source_keys"] if str(x).strip()}
        raise ValueError(f"Unsupported JSON shape in --source-keys {path}")
    return {line.strip() for line in raw.splitlines() if line.strip() and not line.strip().startswith("#")}


def _strip_reference_fields(entry: dict) -> dict:
    """Return a copy of an export entry with reference_answer_html removed."""
    return {k: v for k, v in entry.items() if k != "reference_answer_html"}


def prepare_batch(
    *,
    export_json: Path,
    work_dir: Path,
    data_dir: Path | None = None,
    source_keys: set[str] | None = None,
    metadata_by_key: dict[str, dict] | None = None,
    binding_mode: str = "content",
    batch_size: int = 12,
    max_images_per_batch: int = 7,
    img_batch_size: int = 8,
    allow_grid_sheets: bool = True,
) -> dict:
    if binding_mode not in ("content", "revision"):
        raise ValueError(f"Invalid binding_mode: {binding_mode}")
    if batch_size < 1 or max_images_per_batch < 1 or img_batch_size < 1:
        raise ValueError("batch_size, img_batch_size, and max_images_per_batch must be >= 1")
    if max_images_per_batch + RESERVED_TEXT_ATTACHMENTS > MAX_TOTAL_ATTACHMENTS:
        raise ValueError(
            f"max_images_per_batch ({max_images_per_batch}) + {RESERVED_TEXT_ATTACHMENTS} text files "
            f"exceeds attachment limit {MAX_TOTAL_ATTACHMENTS}"
        )
    max_img_slots = max_images_per_batch
    max_figs_per_batch = (max_img_slots * 4) if allow_grid_sheets else max_img_slots
    effective_img_batch_size = min(batch_size, img_batch_size)

    doc = read(export_json)
    if doc.get("format") != "math-bank-retrieval-input":
        raise ValueError(f"Expected format='math-bank-retrieval-input', got {doc.get('format')!r}")
    entries = list(doc.get("entries") or [])
    if source_keys is not None:
        entries = [e for e in entries if e.get("source_key") in source_keys]
        found_keys = {e.get("source_key") for e in entries}
        missing = sorted(source_keys - found_keys)
        if missing:
            raise ValueError(f"Requested source_keys missing from export JSON: {missing[:10]}")
    if not entries:
        raise ValueError("No matching entries found in export JSON")

    seen_keys: set[str] = set()
    seen_ids: set[int] = set()
    for e in entries:
        sk = e.get("source_key")
        qid = int(e["id"])
        if not sk or sk in seen_keys:
            raise ValueError(f"Missing or duplicate source_key in export JSON: {sk!r}")
        if qid in seen_ids:
            raise ValueError(f"Duplicate id in export JSON: {qid}")
        seen_keys.add(sk)
        seen_ids.add(qid)
        for field in BINDINGS:
            if field not in e:
                raise ValueError(f"{sk} missing required binding field {field}")

    work_dir = work_dir.resolve()
    work_dir.mkdir(parents=True, exist_ok=True)
    private_dir = work_dir / "private"
    public_dir = work_dir / "public"
    private_dir.mkdir(parents=True, exist_ok=True)
    public_dir.mkdir(parents=True, exist_ok=True)

    # Full native export (including reference_answer_html) lives strictly under private/.
    write(private_dir / "exported.json", {**doc, "entries": entries})
    # Sanitized snapshot for 02b/02c/validate_ready strips reference_answer_html.
    write(work_dir / "exported.json", {**doc, "entries": [_strip_reference_fields(e) for e in entries]})

    meta_map = metadata_by_key or {}
    sealed_refs: dict[str, dict] = {}
    questions_meta: list[dict] = []
    for e in entries:
        qid = int(e["id"])
        sk = e["source_key"]
        qmeta = meta_map.get(sk) or {}
        ref_html = str(e.get("reference_answer_html") or "").strip()
        has_ref = bool(ref_html)
        if has_ref:
            sealed_refs[sk] = {
                "qid": qid,
                "source_key": sk,
                "answer_digest": e["answer_digest"],
                "reference_answer_html": ref_html,
            }
        asset_hashes = e.get("asset_hashes") or {}
        ordered_assets = extract_ordered_page_assets(e.get("pages") or [], asset_hashes)
        img_entries: list[dict] = []
        if data_dir is not None:
            for rel, fig_label in ordered_assets:
                expected_sha = asset_hashes[rel]
                p = Path(data_dir) / "assets" / Path(rel).name
                if not p.is_file():
                    raise FileNotFoundError(f"Q{qid} approved asset missing in data_dir: {p}")
                actual_sha = digest(p)
                if actual_sha != expected_sha:
                    raise ValueError(
                        f"Q{qid} asset digest mismatch for {rel}: actual={actual_sha} expected={expected_sha}"
                    )
                img_entries.append({"rel": rel, "label": fig_label, "path": str(p.resolve()), "sha256": actual_sha})
        if len(img_entries) > max_figs_per_batch:
            raise ValueError(
                f"Q{qid} ({sk}) has {len(img_entries)} approved images exceeding max_figs_per_batch={max_figs_per_batch}; "
                f"board/split images before solving"
            )
        scopes_hint = native_original_scopes(e)
        pages_readable = "\n\n".join(
            html_to_readable(pg.get("html") or "") for pg in (e.get("pages") or []) if (pg.get("html") or "").strip()
        )
        qtype_val = qmeta.get("question_type") or e.get("question_type") or ""
        questions_meta.append(
            {
                "qid": qid,
                "source_key": sk,
                "question_type": qtype_val,
                "chapter": qmeta.get("chapter") or e.get("chapter") or "",
                "lesson": qmeta.get("lesson") or e.get("lesson") or "",
                "domain": qmeta.get("domain") or e.get("domain") or "mixed",
                "profile_revision": int(e.get("profile_revision") or 1),
                "binding_mode": binding_mode,
                "origin_hint": "blind_solve" if has_ref else "no_reference_solve",
                "has_reference_answer": has_ref,
                "need_draw": _infer_need_draw(e, qtype_val),
                "scopes_hint": scopes_hint,
                "asset_count": len(asset_hashes),
                "approved_images": [x["path"] for x in img_entries],
                "approved_image_specs": img_entries,
                "source_semantic_text": e.get("source_semantic_text") or "",
                "readable_text": pages_readable or e.get("source_semantic_text") or "",
                "content_digest": e["content_digest"],
                "answer_digest": e["answer_digest"],
                "expected_revision": e["expected_revision"],
            }
        )

    # Seal formal reference answers strictly under private/ (plus legacy path mirrored without leaking to public/).
    write(private_dir / "reference_answers_sealed.json", sealed_refs)

    # Pack into text-only and image-bearing batches respecting attachment slots (balanced tails + 2x2 grid sheets).
    text_qs = [q for q in questions_meta if q["asset_count"] == 0]
    img_qs = [q for q in questions_meta if q["asset_count"] > 0]
    packed_groups: list[tuple[str, list[dict]]] = []
    for chunk in balanced_chunks(text_qs, batch_size):
        packed_groups.append(("text", chunk))
    for chunk in pack_balanced_constrained(
        img_qs,
        max_items=effective_img_batch_size,
        max_weight=max_figs_per_batch,
        weight_fn=lambda q: int(q["asset_count"]),
    ):
        packed_groups.append(("img", chunk))

    png_cache_dir = public_dir / "_img_png_cache"
    all_img_paths = [Path(spec["path"]) for q in questions_meta for spec in q["approved_image_specs"]]
    sha_by_path = {
        str(Path(spec["path"]).resolve()): spec["sha256"]
        for q in questions_meta
        for spec in q["approved_image_specs"]
        if spec.get("sha256")
    }
    png_map = (
        render_approved_assets_to_png(
            all_img_paths,
            png_cache_dir,
            tmp_dir=work_dir / "tmp",
            asset_sha_by_path=sha_by_path,
        )
        if all_img_paths
        else {}
    )

    rules_path = PIPE / "ANSWER_RULES_V2.md"
    rules_sha = _sha256_bytes(rules_path.read_bytes()) if rules_path.is_file() else ""
    manifest: list[dict] = []
    for idx, (kind, grp) in enumerate(packed_groups, 1):
        bid = f"pkg_{idx:03d}_{kind}"
        bdir = work_dir / "batches" / bid
        bdir.mkdir(parents=True, exist_ok=True)
        pub_bdir = public_dir / "batches" / bid
        pub_bdir.mkdir(parents=True, exist_ok=True)

        # Render/stage labeled PNG attachments in exact page reading order (individual if <= max_img_slots, else 2x2 grids).
        labeled_pngs: list[tuple[str, Path]] = []
        seen_rendered: dict[str, str] = {}
        q_label_keys: dict[int, list[tuple[str, str]]] = {}
        for q in grp:
            q_pairs: list[tuple[str, str]] = []
            specs = q["approved_image_specs"]
            used_labels = {k for k, _ in labeled_pngs}
            for fig_idx, spec in enumerate(specs, 1):
                src_p = str(Path(spec["path"]).resolve())
                rendered_p = png_map.get(src_p, Path(src_p))
                rkey = str(rendered_p.resolve())
                lbl = spec.get("label") or (f"fig{fig_idx}" if len(specs) > 1 else "fig")
                if rkey not in seen_rendered:
                    fallback = f"fig{fig_idx}" if len(specs) > 1 else "fig"
                    safe_lbl = sanitize_image_label(lbl, fallback=fallback, max_len=24)
                    uniq_lbl = f"Q{q['qid']}_{safe_lbl}"
                    if uniq_lbl in used_labels:
                        uniq_lbl = f"Q{q['qid']}_{safe_lbl}_{fig_idx}"
                    if uniq_lbl in used_labels:
                        uniq_lbl = f"Q{q['qid']}_{safe_lbl}_{len(labeled_pngs) + 1}"
                    used_labels.add(uniq_lbl)
                    seen_rendered[rkey] = uniq_lbl
                    labeled_pngs.append((uniq_lbl, rendered_p))
                q_pairs.append((lbl, seen_rendered[rkey]))
            q_label_keys[q["qid"]] = q_pairs
        upload_images, loc_by_label = pack_labeled_pngs_for_job(
            labeled_pngs=labeled_pngs,
            out_dir=pub_bdir,
            max_attachments=max_img_slots,
        )
        img_refs_by_qid: dict[int, list[str]] = {
            q["qid"]: [f"{lbl}={loc_by_label[uniq]}" for lbl, uniq in q_label_keys[q["qid"]] if uniq in loc_by_label]
            for q in grp
        }
        uses_grid_sheets = any(Path(a["path"]).name.startswith("SHEET_") for a in upload_images)
        if len(upload_images) + RESERVED_TEXT_ATTACHMENTS > MAX_TOTAL_ATTACHMENTS:
            raise ValueError(
                f"Batch {bid} attachment count {len(upload_images) + RESERVED_TEXT_ATTACHMENTS} > {MAX_TOTAL_ATTACHMENTS}"
            )

        # Public batch payload strips reference_answer_html, answer_digest, and host paths.
        batch_questions = [
            {
                "qid": q["qid"],
                "source_key": q["source_key"],
                "question_type": q["question_type"],
                "chapter": q["chapter"],
                "lesson": q["lesson"],
                "domain": q["domain"],
                "profile_revision": q["profile_revision"],
                "binding_mode": q["binding_mode"],
                "origin_hint": q["origin_hint"],
                "need_draw": q["need_draw"],
                "scopes_hint": q["scopes_hint"],
                "approved_images": q["approved_images"],
                "asset_attachment_map": img_refs_by_qid[q["qid"]],
            }
            for q in grp
        ]

        batch_input = {
            "batch_id": bid,
            "kind": kind,
            "binding_mode": binding_mode,
            "rules_sha256": rules_sha,
            "n_images": len(upload_images),
            "questions": batch_questions,
        }
        write(bdir / "input.json", batch_input)

        md_lines = [
            f"# 课程包标准答案编写批次 {bid}（共 {len(grp)} 题）",
            "",
            "请严格遵守所附规范文档与八类答案范本，返回单个严格 JSON 代码块；一题多解须克制，仅当确有难度与步骤相当、不超纲的不同解法时才按需分列 `方法一：`、`方法二：`、`方法三：` 等（不限于 2 种），严禁为普通计算、常规证明、常规选择/填空题硬凑伪多解。",
            "严禁手写 `<svg>`；凡作图题或几何解析（含选择/填空/解答）涉及添加辅助线，必须在对应位置写 `<!--TIKZ:<stem>-->`（不同辅助线解法各自独立槽位，如 `q<qid>_m1`、`q<qid>_m2`），并在顶层 `figure_specs[]` 完整标明 `qid`/`stem`/`slot`/`scope`（须为 `整题` 或源题分问）/`kind`/`description`/`role`/`complexity` 及组合图 `panel_grid`。",
            "请同时为每题输出结构化 `scope_conclusions`（逐问最终结论、单位、条件与自检证据），不要填写 `origin`/`verification`/`status`/`provenance` 等本机签定字段。",
            *(
                ["本批题图已按 2×2 标注拼图 `SHEET_*.png` 打包，请严格按每题“题图附件”标注的象限 `[TL/TR/BL/BR]` 逐图核对。"]
                if uses_grid_sheets
                else []
            ),
            "",
        ]
        for q in grp:
            scopes_str = "、".join(q["scopes_hint"])
            img_map_str = "；".join(img_refs_by_qid[q["qid"]]) if img_refs_by_qid[q["qid"]] else "无"
            md_lines.extend(
                [
                    f"## Q{q['qid']} | {q['question_type'] or '未标型'} | {q['source_key']}",
                    f"- 章节：{q['chapter']} / {q['lesson']} | 建议分问：{scopes_str} | need_draw: `{q['need_draw']}` | 配图数：`{q['asset_count']}`",
                    f"- 题图附件（按题面顺序）：{img_map_str}",
                    f"- 题干内容：\n{q['readable_text']}",
                    "",
                ]
            )
        questions_md_text = "\n".join(md_lines)
        (bdir / "prompt_context.md").write_text(questions_md_text, encoding="utf-8")
        pub_q_path = pub_bdir / "questions.md"
        pub_q_path.write_text(questions_md_text, encoding="utf-8")

        upload_files = [{"path": str(pub_q_path.resolve()), "sha256": digest(pub_q_path)}, *upload_images]
        write(
            pub_bdir / "upload_manifest.json",
            {
                "batch_id": bid,
                "kind": kind,
                "n_images": len(upload_images),
                "upload_files": upload_files,
            },
        )

        manifest.append(
            {
                "batch_id": bid,
                "kind": kind,
                "count": len(grp),
                "n_images": len(upload_images),
                "qids": [q["qid"] for q in grp],
                "questions": batch_questions,
                "questions_md": str(pub_q_path.resolve()),
                "upload_files": upload_files,
            }
        )

    write(work_dir / "batches" / "manifest.json", manifest)

    fp_hasher = hashlib.sha256()
    fp_hasher.update(rules_sha.encode("ascii"))
    fp_hasher.update(binding_mode.encode("ascii"))
    for q in questions_meta:
        fp_hasher.update(
            json.dumps(
                [q["source_key"], q["expected_revision"], q["content_digest"], q["answer_digest"]],
                ensure_ascii=False,
            ).encode("utf-8")
        )
    summary = {
        "schema_version": 2,
        "export_json": str(export_json.resolve()),
        "private_export_json": str((private_dir / "exported.json").resolve()),
        "sealed_references_json": str((private_dir / "reference_answers_sealed.json").resolve()),
        "data_dir": str(data_dir.resolve()) if data_dir is not None else None,
        "work_dir": str(work_dir),
        "binding_mode": binding_mode,
        "rules_sha256": rules_sha,
        "fingerprint": fp_hasher.hexdigest(),
        "question_count": len(questions_meta),
        "sealed_reference_count": len(sealed_refs),
        "no_reference_count": len(questions_meta) - len(sealed_refs),
        "need_draw_count": sum(1 for q in questions_meta if q["need_draw"]),
        "batch_count": len(manifest),
        "batches": [{"batch_id": b["batch_id"], "kind": b["kind"], "count": b["count"], "n_images": b["n_images"]} for b in manifest],
    }
    write(work_dir / "batch_summary.json", summary)
    return summary


def validate_ready_batch(
    *,
    work_dir: Path,
    data_dir: Path | None = None,
    allow_style_warnings: bool = False,
    exe: Path | None = None,
    tmp_dir: Path | None = None,
    strict: bool = False,
    pre_classify: bool = False,
) -> dict:
    """Validate final post-embed `answers_ready.json` via native `retrieval validate`."""
    work_dir = work_dir.resolve()
    summary = read(work_dir / "batch_summary.json")
    ws = Path(data_dir) if data_dir is not None else (Path(summary["data_dir"]) if summary.get("data_dir") else None)
    if ws is None:
        raise ValueError("Missing --data-dir (and batch_summary.json has no data_dir)")
    ready = read(work_dir / "answers_ready.json")
    exp_path = (
        Path(summary["private_export_json"])
        if summary.get("private_export_json") and Path(summary["private_export_json"]).is_file()
        else work_dir / "exported.json"
    )
    exp = {e["id"]: e for e in read(exp_path)["entries"]}
    rows_for_check = ready["answers"]
    if pre_classify:
        # Before Stage 3 classification, `parts` is intentionally empty; Rust requires status='needs_review' when parts=[].
        # Full `status='usable'` quality validation runs immediately after Stage 3 classification.
        rows_for_check = [
            {
                **r,
                "status": "needs_review",
                "reasons": list(r.get("reasons") or []) or ["pre_classify_ready_check"],
                "parts": [],
                "curriculum_nodes": [],
            }
            for r in rows_for_check
        ]
    if strict:
        sidecar = strict_answer_sidecar(
            rows_for_check,
            exp,
            default_binding_mode=summary.get("binding_mode", "content"),
        )
    else:
        sidecar = answer_sidecar(
            rows_for_check,
            exp,
            default_binding_mode=summary.get("binding_mode", "content"),
            default_provenance="new-package retrieval_v2 post-embed validation",
        )
    sidecar_path = work_dir / "answers_ready_sidecar.json"
    write(sidecar_path, sidecar)
    report = native("validate", ws, "--sidecar", sidecar_path, exe=exe, tmp_dir=tmp_dir)
    write(work_dir / "post_embed_validate.json", report)
    if report.get("valid") is not True or report.get("source_checked") is not True:
        raise ValueError(f"Post-embed native validation failed valid/source_checked: {report}")
    if int(report.get("entries", -1)) != len(sidecar["entries"]):
        raise ValueError(f"Post-embed entry count mismatch: {report.get('entries')} != {len(sidecar['entries'])}")
    warnings = report.get("style_warnings") or []
    counts = report.get("style_warning_counts") or {}
    if (warnings or counts) and not allow_style_warnings:
        raise ValueError(
            f"Post-embed native validation reported {len(warnings)} style_warnings "
            f"({counts}); fix all warnings or pass --allow-style-warnings"
        )
    return report


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--work-dir", type=Path, required=True, help="Isolated output batch directory (on F: drive)")
    ap.add_argument("--export-json", type=Path, help="Output of `feichang-math.exe retrieval export`")
    ap.add_argument("--data-dir", type=Path, help="Isolated workspace directory for asset resolution & native validation")
    ap.add_argument("--source-keys", type=Path, help="Optional newline or JSON list of source_key values to include")
    ap.add_argument("--binding-mode", choices=("content", "revision"), default="content")
    ap.add_argument("--batch-size", type=int, default=12)
    ap.add_argument("--max-images", type=int, default=7)
    ap.add_argument("--validate-ready", action="store_true", help="Run post-embed native validation on answers_ready.json")
    ap.add_argument("--allow-style-warnings", action="store_true", help="Do not fail --validate-ready on style_warnings")
    args = ap.parse_args()

    if args.validate_ready:
        report = validate_ready_batch(
            work_dir=args.work_dir,
            data_dir=args.data_dir,
            allow_style_warnings=args.allow_style_warnings,
        )
        print(json.dumps(report, ensure_ascii=False, indent=2))
        return 0

    if not args.export_json:
        ap.error("--export-json is required unless --validate-ready is specified")
    summary = prepare_batch(
        export_json=args.export_json,
        work_dir=args.work_dir,
        data_dir=args.data_dir,
        source_keys=_load_source_keys(args.source_keys),
        binding_mode=args.binding_mode,
        batch_size=args.batch_size,
        max_images_per_batch=args.max_images,
    )
    print(json.dumps(summary, ensure_ascii=False, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
