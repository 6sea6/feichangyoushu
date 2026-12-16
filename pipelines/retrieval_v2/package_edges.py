"""Pure directed recommendation-edge planning, conservative mirroring, judging jobs,
concept firewall / linting, and dual-file (full incremental + internal subset) packaging.

Takes immutable snapshots only; never mutates SQLite or imports legacy wave/backfill scripts.
"""
from __future__ import annotations

from collections import Counter
import hashlib
import json
from pathlib import Path
import re
import time
from typing import Any

from common import PIPE, digest, payload, read, render, write
from PIL import Image, ImageDraw
from lint_edges import (
    BOILERPLATE_DIFF_RE,
    ch_bucket,
    concept_scope,
    has_8b_theorem_node,
    is_8a_only,
    lint_entries,
    valid_scopes,
)
from math_text import html_to_readable
from prepare_package_batch import extract_ordered_page_assets
from web_runner import MAX_ATTACHMENTS, TransportJob

EDGE_RULES_VERSION = "package_edges_v2_2026_12_16_r2"
EDGE_GUIDE_PATH = PIPE / "EDGE_GUIDE_V2.md"
VALID_TIERS = frozenset({"equivalent", "variant", "related", "reject"})

DIRECTIONAL_PRONOUN_RE = re.compile(
    r"本题|候选题|源题|目标题|前者|后者|[ABＡＢ甲乙]\s*题",
    re.I,
)
IMPLICIT_DIRECTION_RE = re.compile(
    r"更难|更易|更简单|较难|较易|先学|后学|前置|后续|进阶|铺垫|拓广|延伸|加深|由浅入深|"
    r"多一问|少一问|多一步|少一步|只考(?:其中)?一步|局部练习|作为前置|高于|低于|超出",
    re.I,
)
DIFF_SIDES_RE = re.compile(
    r"^\s*(?:本题|源题)[：:]\s*(.+?)；\s*候选题[：:]\s*(.+?)\s*$",
    re.S,
)
SIDE_LABEL_RE = re.compile(r"(?:本题|源题|候选题)[：:]")
HARD_LINT_WARNING_CODES = frozenset(
    {
        "cross_grade_8a_to_8b_default",
        "ch16_ch17_reverse_default",
        "asymmetric_multipart_whole_default",
    }
)


def _canon_sha(obj: Any) -> str:
    return hashlib.sha256(
        json.dumps(obj, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode("utf-8")
    ).hexdigest()


def edge_logical_key(e: dict[str, Any]) -> tuple[str, str, str, str]:
    return (e["source_key"], e["source_scope"], e["target_key"], e["target_scope"])


def _edge_bindings_current(e: dict[str, Any], docs_by_key: dict[str, dict[str, Any]]) -> bool:
    sdoc = docs_by_key.get(e["source_key"])
    tdoc = docs_by_key.get(e["target_key"])
    if not sdoc or not tdoc:
        return False
    return (
        e.get("source_digest") == sdoc.get("content_digest")
        and e.get("source_asset_hashes") == sdoc.get("asset_hashes")
        and e.get("target_digest") == tdoc.get("content_digest")
        and e.get("target_asset_hashes") == tdoc.get("asset_hashes")
    )


def build_directed_edge_plan(
    *,
    candidates_doc: dict[str, Any],
    selected_keys: list[str],
    profiles_by_key: dict[str, dict[str, Any]],
    existing_edges: list[dict[str, Any]],
    changed_evidence_keys: set[str] | None = None,
    baseline_candidates_doc: dict[str, Any] | None = None,
) -> dict[str, Any]:
    """Split full-bank Top-K candidates into directed N->All (A) and O->N (B) plans."""
    docs_by_id = {int(d["id"]): d for d in candidates_doc.get("documents") or []}
    docs_by_key = {d["source_key"]: d for d in candidates_doc.get("documents") or []}
    sources = list(candidates_doc.get("sources") or [])

    source_keys_u = {docs_by_id[int(s["id"])]["source_key"] for s in sources if int(s["id"]) in docs_by_id}
    if source_keys_u != set(docs_by_key.keys()):
        raise ValueError(
            f"Candidates documents/sources key set mismatch: "
            f"docs={len(docs_by_key)} sources={len(source_keys_u)}"
        )

    selected_set = set(selected_keys)
    eligible_n = sorted(selected_set & source_keys_u)
    excluded_targets = sorted(selected_set - source_keys_u)
    eligible_o = source_keys_u - selected_set
    changed = set(changed_evidence_keys or set())

    # Index existing edges by directed pair (sk, tk) -> list of 4-tuple edges.
    existing_by_pair: dict[tuple[str, str], list[dict[str, Any]]] = {}
    for e in existing_edges:
        existing_by_pair.setdefault((e["source_key"], e["target_key"]), []).append(e)

    # Optional T0 baseline pairs for updated-package rank diff reporting.
    t0_pairs: set[tuple[str, str]] = set()
    if baseline_candidates_doc is not None:
        t0_docs = {int(d["id"]): d["source_key"] for d in baseline_candidates_doc.get("documents") or []}
        for s in baseline_candidates_doc.get("sources") or []:
            sk0 = t0_docs.get(int(s["id"]))
            if not sk0:
                continue
            for c in s.get("candidates") or []:
                tk0 = t0_docs.get(int(c["id"]))
                if tk0:
                    t0_pairs.add((sk0, tk0))

    plan_a: list[dict[str, Any]] = []
    plan_b: list[dict[str, Any]] = []
    already_covered: list[dict[str, Any]] = []
    stale_or_recheck: list[dict[str, Any]] = []
    oo_total = 0
    oo_missing = 0
    nn_total = 0
    no_total = 0
    on_total = 0
    old_affected_sources: set[str] = set()

    for s in sources:
        sid = int(s["id"])
        sk = docs_by_id[sid]["source_key"]
        s_in_n = sk in selected_set
        for rank, c in enumerate(s.get("candidates") or [], 1):
            tid = int(c["id"])
            tk = docs_by_id[tid]["source_key"]
            t_in_n = tk in selected_set
            pair = (sk, tk)

            if not s_in_n and not t_in_n:
                oo_total += 1
                if pair not in existing_by_pair:
                    oo_missing += 1
                continue

            if s_in_n and t_in_n:
                direction_class = "NN"
                nn_total += 1
            elif s_in_n and not t_in_n:
                direction_class = "NO"
                no_total += 1
            else:
                direction_class = "ON"
                on_total += 1
                old_affected_sources.add(sk)

            prior_list = existing_by_pair.get(pair) or []
            evidence_changed = (sk in changed) or (tk in changed)
            all_prior_valid = bool(prior_list) and all(
                _edge_bindings_current(pe, docs_by_key)
                and sk in profiles_by_key
                and tk in profiles_by_key
                and pe["source_scope"] in valid_scopes(profiles_by_key[sk])
                and pe["target_scope"] in valid_scopes(profiles_by_key[tk])
                for pe in prior_list
            )

            item = {
                "source_key": sk,
                "target_key": tk,
                "source_id": sid,
                "target_id": tid,
                "rank": rank,
                "score": c.get("score"),
                "signals": list(c.get("signals") or []),
                "direction_class": direction_class,
                "entered_vs_t0": (pair not in t0_pairs) if baseline_candidates_doc is not None else None,
                "has_existing_edges": bool(prior_list),
                "existing_edge_keys": [list(edge_logical_key(pe)) for pe in prior_list],
            }

            if all_prior_valid and not evidence_changed:
                already_covered.append(item)
                continue

            if prior_list:
                stale_or_recheck.append(
                    {
                        **item,
                        "recheck_reason": "evidence_changed" if evidence_changed else "existing_binding_or_scope_stale",
                    }
                )

            if s_in_n:
                plan_a.append(item)
            else:
                plan_b.append(item)

    a_pairs = {(x["source_key"], x["target_key"]) for x in plan_a}
    b_pairs = {(x["source_key"], x["target_key"]) for x in plan_b}
    mutual_cross = sorted(
        [(sk, tk) for (sk, tk) in a_pairs if (tk, sk) in b_pairs]
    )

    return {
        "schema_version": 1,
        "rules_version": EDGE_RULES_VERSION,
        "counts": {
            "corpus_usable_U": len(source_keys_u),
            "selected_targets": len(selected_keys),
            "eligible_N": len(eligible_n),
            "excluded_targets": len(excluded_targets),
            "other_usable_O": len(eligible_o),
            "NN_candidates": nn_total,
            "NO_candidates": no_total,
            "ON_candidates": on_total,
            "OO_candidates": oo_total,
            "OO_missing_unmanaged": oo_missing,
            "old_affected_sources": len(old_affected_sources),
            "already_covered": len(already_covered),
            "stale_or_recheck": len(stale_or_recheck),
            "plan_A_count": len(plan_a),
            "plan_B_count": len(plan_b),
            "total_planned_directions": len(plan_a) + len(plan_b),
            "mutual_cross_pairs": len(mutual_cross),
        },
        "eligible_N": eligible_n,
        "excluded_targets": excluded_targets,
        "plan_A": plan_a,
        "plan_B": plan_b,
        "already_covered": already_covered,
        "stale_or_recheck": stale_or_recheck,
        "mutual_cross_pairs": [list(p) for p in mutual_cross],
    }


def try_conservative_mirror(
    *,
    reverse_edge: dict[str, Any],
    docs_by_key: dict[str, dict[str, Any]],
    profiles_by_key: dict[str, dict[str, Any]],
) -> tuple[dict[str, Any] | None, str]:
    """Attempt a strictly conservative mirror of finalized (B -> A) into (A -> B).

    Returns (mirrored_edge, reason_code). Never mirrors `related`, directional wording,
    implicit difficulty/prerequisite language, cross-grade defaults, or asymmetric scopes.
    """
    src_b = reverse_edge["source_key"]
    dst_a = reverse_edge["target_key"]
    sdoc_b = docs_by_key.get(src_b)
    tdoc_a = docs_by_key.get(dst_a)
    sp_b = profiles_by_key.get(src_b)
    tp_a = profiles_by_key.get(dst_a)
    if not (sdoc_b and tdoc_a and sp_b and tp_a):
        return None, "missing_endpoint_profile_or_doc"

    if not _edge_bindings_current(reverse_edge, docs_by_key):
        return None, "reverse_edge_binding_stale"

    tier = str(reverse_edge.get("tier") or "")
    if tier not in ("equivalent", "variant", "reject"):
        return None, f"tier_{tier}_not_mirrorable"

    ss_b = reverse_edge["source_scope"]
    ts_a = reverse_edge["target_scope"]
    if ss_b not in valid_scopes(sp_b) or ts_a not in valid_scopes(tp_a):
        return None, "reverse_scope_invalid"

    # Whole-question vs multi-part asymmetric scope never mirrored.
    if (len(sp_b["parts"]) > 1 and ss_b == "整题" and len(tp_a["parts"]) == 1) or (
        len(tp_a["parts"]) > 1 and ts_a == "整题" and len(sp_b["parts"]) == 1
    ):
        return None, "asymmetric_multipart_whole"

    reason = (reverse_edge.get("reason_zh") or "").strip()
    diff = (reverse_edge.get("diff_zh") or "").strip()
    if not (15 <= len(reason) <= 80):
        return None, "reason_length_out_of_mirror_bounds"
    if DIRECTIONAL_PRONOUN_RE.search(reason) or IMPLICIT_DIRECTION_RE.search(reason):
        return None, "directional_wording_in_reason"
    if IMPLICIT_DIRECTION_RE.search(diff):
        return None, "implicit_direction_in_diff"

    m = DIFF_SIDES_RE.match(diff)
    if not m:
        return None, "diff_not_strict_two_sided_format"
    left_b, right_a = m.group(1).strip(), m.group(2).strip()
    if not left_b or not right_a or SIDE_LABEL_RE.search(left_b) or SIDE_LABEL_RE.search(right_a):
        return None, "diff_side_empty_or_nested_label"

    swapped_diff = f"本题：{right_a}；候选题：{left_b}"
    if len(swapped_diff) < 12 or BOILERPLATE_DIFF_RE.match(swapped_diff):
        return None, "swapped_diff_weak_or_boilerplate"

    # Check grade/chapter direction rules for the NEW direction (A -> B).
    if tier in ("equivalent", "variant"):
        if sp_b["status"] != "usable" or tp_a["status"] != "usable":
            return None, "endpoint_not_usable"
        if sp_b["domain"] != tp_a["domain"]:
            return None, "cross_domain"
        if concept_scope(tp_a, ts_a) != concept_scope(sp_b, ss_b):
            return None, "concept_firewall"
        if is_8a_only(tp_a) and has_8b_theorem_node(sp_b):
            return None, "cross_grade_8a_to_8b_blocked"
        sb, tb = ch_bucket(tp_a), ch_bucket(sp_b)
        if ("16" in sb and "17" not in sb and "17" in tb and "16" not in tb) or (
            "17" in sb and "16" not in sb and "16" in tb and "17" not in tb
        ):
            return None, "ch16_ch17_reverse_blocked"

    mirrored = {
        "source_key": dst_a,
        "source_scope": ts_a,
        "target_key": src_b,
        "target_scope": ss_b,
        "tier": tier,
        "reason_zh": reason,
        "diff_zh": swapped_diff,
        "source_digest": tdoc_a["content_digest"],
        "source_asset_hashes": dict(tdoc_a["asset_hashes"]),
        "target_digest": sdoc_b["content_digest"],
        "target_asset_hashes": dict(sdoc_b["asset_hashes"]),
        "judged_at": reverse_edge["judged_at"],
        "provenance": f"{reverse_edge['provenance']} [conservative_mirror:{EDGE_RULES_VERSION}]",
    }

    lint_rep = lint_entries([mirrored], profiles_by_key, prior_edges=[reverse_edge])
    if lint_rep["error_count"] > 0:
        return None, f"lint_error:{sorted(lint_rep['error_types'])}"
    hard_warns = [w["code"] for w in lint_rep["warnings"] if w["code"] in HARD_LINT_WARNING_CODES]
    if hard_warns:
        return None, f"lint_hard_warning:{sorted(set(hard_warns))}"

    return mirrored, "mirrored_ok"


def apply_mirrors_for_plan_b(
    *,
    plan_b: list[dict[str, Any]],
    finalized_a_edges: list[dict[str, Any]],
    existing_edges: list[dict[str, Any]],
    docs_by_key: dict[str, dict[str, Any]],
    profiles_by_key: dict[str, dict[str, Any]],
) -> dict[str, Any]:
    """Try conservative mirroring for plan_B from finalized A edges + existing baseline edges."""
    rev_pool: dict[tuple[str, str], list[dict[str, Any]]] = {}
    for e in [*existing_edges, *finalized_a_edges]:
        rev_pool.setdefault((e["source_key"], e["target_key"]), []).append(e)

    mirrored_edges: list[dict[str, Any]] = []
    remaining_b: list[dict[str, Any]] = []
    audit_log: list[dict[str, Any]] = []

    for item in plan_b:
        sk, tk = item["source_key"], item["target_key"]
        rev_candidates = rev_pool.get((tk, sk)) or []
        if len(rev_candidates) != 1:
            reason = "no_reverse_edge" if not rev_candidates else f"multi_scope_reverse({len(rev_candidates)})"
            remaining_b.append(item)
            audit_log.append({"pair": [sk, tk], "decision": "judge_independently", "reason": reason})
            continue
        rev = rev_candidates[0]
        mirrored, code = try_conservative_mirror(
            reverse_edge=rev,
            docs_by_key=docs_by_key,
            profiles_by_key=profiles_by_key,
        )
        if mirrored is not None:
            mirrored_edges.append(mirrored)
            audit_log.append(
                {
                    "pair": [sk, tk],
                    "decision": "mirrored",
                    "reason": code,
                    "origin_k": list(edge_logical_key(rev)),
                    "mirrored_k": list(edge_logical_key(mirrored)),
                }
            )
        else:
            remaining_b.append(item)
            audit_log.append(
                {
                    "pair": [sk, tk],
                    "decision": "judge_independently",
                    "reason": code,
                    "origin_k": list(edge_logical_key(rev)),
                }
            )

    return {
        "mirrored_edges": mirrored_edges,
        "remaining_plan_b": remaining_b,
        "audit_log": audit_log,
        "mirrored_count": len(mirrored_edges),
        "remaining_count": len(remaining_b),
    }


def _ensure_asset_pngs(
    *,
    asset_paths: list[Path],
    cache_dir: Path,
    tmp_dir: Path | None = None,
) -> dict[str, Path]:
    """Convert approved .svg/.webp/.png assets into crisp RGB PNGs cached under cache_dir."""
    cache_dir.mkdir(parents=True, exist_ok=True)
    out_map: dict[str, Path] = {}
    svgs_to_render: list[tuple[str, Path, Path]] = []

    seen_svg: set[str] = set()
    for p in asset_paths:
        rp = p.resolve()
        key = str(rp)
        if key in out_map or key in seen_svg or not rp.is_file():
            continue
        dst = cache_dir / f"{rp.stem}.png"
        if dst.is_file():
            out_map[key] = dst
            continue
        if rp.suffix.lower() == ".svg":
            seen_svg.add(key)
            svgs_to_render.append((key, rp, dst))
        else:
            with Image.open(rp) as im:
                rgba = im.convert("RGBA")
                white = Image.new("RGB", rgba.size, "white")
                white.paste(rgba, mask=rgba.getchannel("A"))
                white.save(dst, "PNG")
            out_map[key] = dst

    if svgs_to_render:
        render([rp for _, rp, _ in svgs_to_render], cache_dir, tmp_dir=tmp_dir)
        for key, _rp, dst in svgs_to_render:
            if dst.is_file():
                out_map[key] = dst
    return out_map


def _pack_pngs_for_job(
    *,
    labeled_pngs: list[tuple[str, Path]],
    out_dir: Path,
    max_attachments: int,
) -> tuple[list[dict[str, str]], dict[str, str]]:
    """Pack labeled (label, png_path) into <= max_attachments crisp PNGs (individual if <= max, else 2x2 grids)."""
    if not labeled_pngs:
        return [], {}
    out_dir.mkdir(parents=True, exist_ok=True)
    attachments: list[dict[str, str]] = []
    loc_by_label: dict[str, str] = {}

    if len(labeled_pngs) <= max_attachments:
        for idx, (lbl, src) in enumerate(labeled_pngs, 1):
            safe = re.sub(r"[^A-Za-z0-9_.-]+", "_", lbl)[:40]
            dst = out_dir / f"IMG_{idx:02d}_{safe}.png"
            dst.write_bytes(src.read_bytes())
            attachments.append({"path": str(dst.resolve()), "sha256": digest(dst)})
            loc_by_label[lbl] = dst.name
        return attachments, loc_by_label

    # 2x2 labeled grid sheets (up to 4 figures per sheet => up to 32 figures in 8 sheets!).
    from PIL import ImageFont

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
        sheet = Image.new("RGB", (cell_w * 2, (cell_h + header_h) * 2), "white")
        draw = ImageDraw.Draw(sheet)
        draw.line([(cell_w, 0), (cell_w, sheet.height)], fill="#cbd5e1", width=2)
        draw.line([(0, cell_h + header_h), (sheet.width, cell_h + header_h)], fill="#cbd5e1", width=2)
        sheet_name = f"SHEET_{sheet_num:02d}.png"
        for q_i, (lbl, src) in enumerate(chunk):
            gx, gy = (q_i % 2) * cell_w, (q_i // 2) * (cell_h + header_h)
            draw.rectangle([(gx + 2, gy + 2), (gx + cell_w - 2, gy + header_h - 2)], fill="#f1f5f9")
            draw.text((gx + 12, gy + 8), f"[{quad_names[q_i]}] {lbl}", fill="#0f172a", font=header_font)
            with Image.open(src) as im:
                pic = im.convert("RGB")
                pic.thumbnail((cell_w - 24, cell_h - 16), Image.Resampling.LANCZOS)
                px = gx + (cell_w - pic.width) // 2
                py = gy + header_h + (cell_h - pic.height) // 2
                sheet.paste(pic, (px, py))
            loc_by_label[lbl] = f"{sheet_name}[{quad_names[q_i]}]"
        dst = out_dir / sheet_name
        sheet.save(dst, "PNG")
        attachments.append({"path": str(dst.resolve()), "sha256": digest(dst)})
    return attachments, loc_by_label


def build_edge_jobs(
    *,
    work_dir: Path,
    stage_name: str,
    planned_items: list[dict[str, Any]],
    docs_by_key: dict[str, dict[str, Any]],
    questions_by_key: dict[str, dict[str, Any]],
    drafts_by_key: dict[str, dict[str, Any]],
    profiles_by_key: dict[str, dict[str, Any]],
    model: str = "gemini-neon-task",
    text_pairs_per_job: int = 36,
    img_pairs_per_job: int = 20,
    tmp_dir: Path | None = None,
) -> list[TransportJob]:
    """Pack directed pair judging jobs with SVG->PNG rendering, 2x2 grid sheets, rich part cards, and <= 10 attachments."""
    if not planned_items:
        return []
    work_dir = Path(work_dir).resolve()
    pub_dir = work_dir / "public" / stage_name
    pub_dir.mkdir(parents=True, exist_ok=True)
    png_cache_dir = work_dir / "public/_img_png_cache"

    guide_file = pub_dir / "edge_guide_v2.md"
    guide_text = EDGE_GUIDE_PATH.read_text(encoding="utf-8") if EDGE_GUIDE_PATH.is_file() else "# Edge Guide V2\n"
    guide_file.write_text(guide_text, encoding="utf-8")
    guide_attach = {"path": str(guide_file.resolve()), "sha256": digest(guide_file)}

    # Split pure-text pairs from image-bearing pairs for optimal batch density & visual accuracy.
    text_items: list[dict[str, Any]] = []
    img_items: list[dict[str, Any]] = []
    all_asset_paths: list[Path] = []
    for item in planned_items:
        p_imgs = [
            Path(p)
            for k in (item["source_key"], item["target_key"])
            for p in (docs_by_key[k].get("approved_images") or [])
            if Path(p).is_file()
        ]
        if p_imgs:
            img_items.append(item)
            all_asset_paths.extend(p_imgs)
        else:
            text_items.append(item)

    png_map = _ensure_asset_pngs(asset_paths=all_asset_paths, cache_dir=png_cache_dir, tmp_dir=tmp_dir)

    max_img_slots = MAX_ATTACHMENTS - 2  # reserve 2 for guide + packet.md => 8 attachments (up to 32 figs in 2x2 sheets)
    max_figs_per_img_job = max_img_slots * 4

    batches: list[tuple[str, list[dict[str, Any]]]] = []
    for i in range(0, len(text_items), text_pairs_per_job):
        batches.append(("text", text_items[i : i + text_pairs_per_job]))

    cur: list[dict[str, Any]] = []
    cur_figs: set[str] = set()
    for item in img_items:
        pair_figs = {
            str(Path(p).resolve())
            for k in (item["source_key"], item["target_key"])
            for p in (docs_by_key[k].get("approved_images") or [])
            if str(Path(p).resolve()) in png_map
        }
        if cur and (len(cur) >= img_pairs_per_job or len(cur_figs | pair_figs) > max_figs_per_img_job):
            batches.append(("img", cur))
            cur, cur_figs = [], set()
        cur.append(item)
        cur_figs |= pair_figs
    if cur:
        batches.append(("img", cur))

    jobs: list[TransportJob] = []
    for idx, (kind, grp) in enumerate(batches, 1):
        jid = f"{stage_name}_{idx:03d}_{kind}"
        j_pub_dir = pub_dir / jid
        j_pub_dir.mkdir(parents=True, exist_ok=True)
        involved_keys = sorted({x["source_key"] for x in grp} | {x["target_key"] for x in grp})

        # Build labeled PNG list for this job in exact page reading order (e.g. A, B, C, D).
        labeled_pngs: list[tuple[str, Path]] = []
        key_img_labels: dict[str, list[str]] = {}
        for sk in involved_keys:
            doc = docs_by_key[sk]
            q = questions_by_key.get(sk) or {}
            qid = doc.get("id", "")
            raw_by_name = {
                Path(p).name: str(Path(p).resolve())
                for p in (doc.get("approved_images") or [])
                if str(Path(p).resolve()) in png_map
            }
            ordered_rels = extract_ordered_page_assets(q.get("pages") or [], doc.get("asset_hashes") or {})
            ordered_imgs: list[tuple[str, str]] = []
            seen_names: set[str] = set()
            for rel, flbl in ordered_rels:
                nm = Path(rel).name
                if nm in raw_by_name and nm not in seen_names:
                    seen_names.add(nm)
                    ordered_imgs.append((flbl, raw_by_name[nm]))
            for p in doc.get("approved_images") or []:
                rp_str = str(Path(p).resolve())
                nm = Path(p).name
                if rp_str in png_map and nm not in seen_names:
                    seen_names.add(nm)
                    ordered_imgs.append((f"f{len(ordered_imgs) + 1}", rp_str))
            for flbl, rp_str in ordered_imgs:
                lbl = f"Q{qid}_{sk.split(':')[-1]}" if len(ordered_imgs) == 1 else f"Q{qid}_{sk.split(':')[-1]}_{flbl}"
                labeled_pngs.append((lbl, png_map[rp_str]))
                key_img_labels.setdefault(sk, []).append(lbl)

        attach_imgs, loc_by_label = _pack_pngs_for_job(
            labeled_pngs=labeled_pngs,
            out_dir=j_pub_dir,
            max_attachments=max_img_slots,
        )

        lines = [
            f"# 有向推荐边精判任务 {jid}（共 {len(grp)} 个有向对，类型：{kind}）",
            "请严格逐对独立判定每个有向对（source -> target），禁止把互逆方向合并或复用对方理由。",
            '返回单个严格 JSON 代码块：`{"batch_id":"...","entries":[{"source_key":"...","source_scope":"...","target_key":"...","target_scope":"...","tier":"equivalent|variant|related|reject","reason_zh":"...","diff_zh":"本题：...；候选题：..."}]}`',
            "",
            "## 一、涉及题目完整卡片（每题仅列一次）",
        ]
        for sk in involved_keys:
            doc = docs_by_key[sk]
            q = questions_by_key.get(sk) or {}
            prof = profiles_by_key.get(sk) or {}
            draft = drafts_by_key.get(sk) or {}
            draft_html = ((draft.get("draft") or {}).get("html") if isinstance(draft, dict) else "") or ""
            stem_txt = html_to_readable("\n".join(p.get("html") or "" for p in q.get("pages") or [])) or doc.get("stem_text") or ""
            sol_txt = html_to_readable(draft_html) or doc.get("solution_text") or ""
            if len(sol_txt) > 650:
                sol_txt = sol_txt[:650] + "…"
            allowed_sc = sorted(valid_scopes(prof)) if prof else ["整题"]
            parts_desc = "；".join(
                f"{p['scope']}[goal={p['goal']}|model={p.get('model_id') or ''}"
                f"{'+' + ','.join(p['secondary_models']) if p.get('secondary_models') else ''}]:{p.get('solution_summary') or ''}"
                for p in (prof.get("parts") or [])
            )
            img_locs = [loc_by_label[lbl] for lbl in key_img_labels.get(sk, []) if lbl in loc_by_label]
            lines.extend(
                [
                    f"### {sk} | Q{doc.get('id', '')} | {q.get('question_type') or ''} | domain={doc.get('domain')} | 合法分问={allowed_sc}",
                    f"- 教材节点：{doc.get('curriculum_nodes')} | 附图：{', '.join(img_locs) if img_locs else '无'}",
                    f"- 已有分问归属：{parts_desc}",
                    f"- 题干：\n{stem_txt}",
                    f"- 解析：\n{sol_txt}",
                    "",
                ]
            )

        lines.append("## 二、待判有向题对清单（逐条输出，方向不可颠倒，严禁遗漏）")
        for n_i, item in enumerate(grp, 1):
            lines.append(f"{n_i}. `{item['source_key']}` → `{item['target_key']}`")

        pkt = j_pub_dir / f"{jid}_packet.md"
        pkt.write_text("\n".join(lines), encoding="utf-8")
        files = [guide_attach, {"path": str(pkt.resolve()), "sha256": digest(pkt)}, *attach_imgs]
        img_hint = "本批附有清晰 PNG 题图（或 2×2 标注拼图 SHEET_*.png），请务必核图判断几何条件与图形结构。" if attach_imgs else "本批为纯文字题对。"
        prompt = (
            f"请作为初中数学教研与检索精判专家，完整阅读附件《edge_guide_v2.md》和《{pkt.name}》，逐条独立精判全部 {len(grp)} 个有向推荐对。\n"
            f"{img_hint}\n"
            f"### 硬性红线（本机脚本自动校验，任一违例即退回）\n"
            f"1. **概念题防火墙**：凡任一侧所选分问 `goal` 为 `definition` 或 `recall_properties`，而另一侧为实作计算/求解/证明时，`tier` 最高只能给 `\"related\"`，严禁 `\"equivalent\"` 或 `\"variant\"`！\n"
            f"2. **跨学段与正逆运算红线**：源题仅含八上节点（`pep:8a:*`）而目标题含八下定理节点（`pep:8b:19/20/21.*`）时，默认最高 `\"related\"`；整式乘法（16章）与因式分解（17章）互为逆运算，默认最高 `\"related\"`。\n"
            f"3. **粒度守恒**：多问综合题与单问题在 `\"equivalent\"`/`\"variant\"` 档下，多问侧必须精确绑定到实际匹配的子问（如 `\"第（1）问\"`），严禁粗绑 `\"整题\"`！所有 `source_scope`/`target_scope` 必须取自卡片“合法分问”列表。\n"
            f"4. **文案规范**：`reason_zh` 严格 20–75 字，客观陈述共同方法或拒绝理由（**严禁**出现“本题/候选题/源题/目标题/前者/后者/A题/B题”等顺序代词）；`diff_zh` 必须严格采用 `本题：…；候选题：…` 双侧格式（两侧均具体非空且不含套话）。\n"
            f"5. **核图纠偏，禁止盲从摘要**：`reason_zh`/`diff_zh` 凡涉及图形性质（如轴对称、中心对称、平行、垂直、作图痕迹等），必须以所附 PNG 题图与题干为准；若卡片“已有分问归属”摘要含与实图不符或未核实的断言（如把非中心对称标志误称“中心对称干扰项”），严禁照抄，须据实客观描述。\n"
            f"6. 仅输出单个严格 ```json 代码块，顶层为 `{{\"batch_id\":\"{jid}\",\"entries\":[...]}}`，精确覆盖全部 {len(grp)} 个有向对，方向不可颠倒。"
        )
        jobs.append(
            TransportJob(
                job_id=jid,
                stage=stage_name,
                input_sha256=_canon_sha({"jid": jid, "model": model, "files": [f["sha256"] for f in files]}),
                model=model,
                prompt=prompt,
                files=files,
                fresh_conversation=True,
                metadata={
                    "batch_id": jid,
                    "expected_pairs": [(x["source_key"], x["target_key"]) for x in grp],
                },
            )
        )
    return jobs


def hydrate_and_validate_edge_output(
    *,
    job: TransportJob,
    parsed: dict[str, Any],
    docs_by_key: dict[str, dict[str, Any]],
    profiles_by_key: dict[str, dict[str, Any]],
    judged_at: str,
    provenance: str,
) -> list[dict[str, Any]]:
    """Strictly hydrate & validate one edge judging batch output (zero silent fallbacks or date hardcoding)."""
    if not isinstance(parsed, dict):
        raise ValueError(f"Edge output {job.job_id} must be a JSON object")
    if parsed.get("batch_id") is not None and parsed.get("batch_id") != job.metadata["batch_id"]:
        raise ValueError(f"Edge output batch_id mismatch: {parsed.get('batch_id')!r}")
    raw_entries = parsed.get("entries")
    if not isinstance(raw_entries, list):
        raise ValueError(f"Edge output {job.job_id} missing entries list")

    expected_pairs = {tuple(p) for p in job.metadata["expected_pairs"]}
    seen_pairs: set[tuple[str, str]] = set()
    seen_k: set[tuple[str, str, str, str]] = set()
    hydrated: list[dict[str, Any]] = []

    for raw in raw_entries:
        if not isinstance(raw, dict):
            raise ValueError(f"Malformed edge entry in {job.job_id}")
        sk = str(raw.get("source_key") or "").strip()
        tk = str(raw.get("target_key") or "").strip()
        ss = str(raw.get("source_scope") or "").strip()
        ts = str(raw.get("target_scope") or "").strip()
        tier = str(raw.get("tier") or "").strip()
        reason = str(raw.get("reason_zh") or "").strip()
        diff = str(raw.get("diff_zh") or "").strip()

        if sk == tk:
            raise ValueError(f"Self-loop rejected in {job.job_id}: {sk}")
        if (sk, tk) not in expected_pairs:
            raise ValueError(f"Unexpected directed pair ({sk} -> {tk}) in {job.job_id}")
        if tier not in VALID_TIERS:
            raise ValueError(f"Invalid tier {tier!r} for ({sk} -> {tk})")
        if not reason or len(reason) > 2000:
            raise ValueError(f"Invalid reason_zh length ({len(reason)}) for ({sk} -> {tk})")
        if len(diff) < 12 or len(diff) > 2000 or BOILERPLATE_DIFF_RE.match(diff):
            raise ValueError(f"Weak or boilerplate diff_zh for ({sk} -> {tk}): {diff!r}")

        sp = profiles_by_key.get(sk)
        tp = profiles_by_key.get(tk)
        if not sp or not tp:
            raise ValueError(f"Missing live profile for ({sk} -> {tk})")
        if ss not in valid_scopes(sp):
            raise ValueError(f"Invalid source_scope {ss!r} for {sk}; allowed={sorted(valid_scopes(sp))}")
        if ts not in valid_scopes(tp):
            raise ValueError(f"Invalid target_scope {ts!r} for {tk}; allowed={sorted(valid_scopes(tp))}")

        k = (sk, ss, tk, ts)
        if k in seen_k:
            raise ValueError(f"Duplicate logical edge key {k} in {job.job_id}")
        seen_k.add(k)
        seen_pairs.add((sk, tk))

        sdoc = docs_by_key[sk]
        tdoc = docs_by_key[tk]
        hydrated.append(
            {
                "source_key": sk,
                "source_scope": ss,
                "target_key": tk,
                "target_scope": ts,
                "tier": tier,
                "reason_zh": reason,
                "diff_zh": diff,
                "source_digest": sdoc["content_digest"],
                "source_asset_hashes": dict(sdoc["asset_hashes"]),
                "target_digest": tdoc["content_digest"],
                "target_asset_hashes": dict(tdoc["asset_hashes"]),
                "judged_at": judged_at,
                "provenance": provenance,
            }
        )

    missing_pairs = expected_pairs - seen_pairs
    if missing_pairs:
        raise ValueError(f"Edge output {job.job_id} missing planned directed pairs: {sorted(missing_pairs)[:10]}")
    return hydrated


def lint_and_firewall_edges(
    *,
    entries: list[dict[str, Any]],
    docs_by_key: dict[str, dict[str, Any]],
    profiles_by_key: dict[str, dict[str, Any]],
    prior_edges: list[dict[str, Any]] | None = None,
    waived_warning_keys: set[tuple[str, str, str, str]] | None = None,
) -> dict[str, Any]:
    """Run unified binding verification, concept firewall, and lint_edges across full-bank profiles."""
    binding_errors: list[dict[str, Any]] = []
    for e in entries:
        if not _edge_bindings_current(e, docs_by_key):
            binding_errors.append({"code": "binding_mismatch", "edge": list(edge_logical_key(e))})

    rep = lint_entries(entries, profiles_by_key, prior_edges=prior_edges)
    waived = waived_warning_keys or set()
    blocking_warnings = [
        w
        for w in rep["warnings"]
        if w["code"] in HARD_LINT_WARNING_CODES and tuple(w["edge"]) not in waived
    ]
    all_errors = [*binding_errors, *rep["errors"]]
    return {
        **rep,
        "binding_error_count": len(binding_errors),
        "blocking_warning_count": len(blocking_warnings),
        "blocking_warnings": blocking_warnings,
        "all_errors": all_errors,
        "passed": len(all_errors) == 0 and len(blocking_warnings) == 0,
    }


def build_dual_edge_deliverables(
    *,
    entries: list[dict[str, Any]],
    selected_keys: list[str],
    docs_by_key: dict[str, dict[str, Any]],
    questions_by_key: dict[str, dict[str, Any]],
    baseline_fingerprint: dict[str, Any],
    pre_edges_by_k: dict[tuple[str, str, str, str], dict[str, Any]],
    publish_dir: Path,
) -> dict[str, Any]:
    """Write package_edges_v1.json, package_edges_internal_v1.json, and package_edges_dependencies.json."""
    publish_dir = Path(publish_dir).resolve()
    publish_dir.mkdir(parents=True, exist_ok=True)
    selected_set = set(selected_keys)

    sorted_entries = sorted(entries, key=edge_logical_key)
    internal_entries = [
        e for e in sorted_entries if e["source_key"] in selected_set and e["target_key"] in selected_set
    ]

    full_path = publish_dir / "package_edges_v1.json"
    internal_path = publish_dir / "package_edges_internal_v1.json"
    deps_path = publish_dir / "package_edges_dependencies.json"

    write(full_path, payload(sorted_entries, edges=True))
    write(internal_path, payload(internal_entries, edges=True))

    external_map: dict[str, dict[str, Any]] = {}
    replaced_prior: list[dict[str, Any]] = []
    cross_count = 0

    for e in sorted_entries:
        k = edge_logical_key(e)
        if k in pre_edges_by_k:
            replaced_prior.append(
                {
                    "edge_key": list(k),
                    "prior_sha256": _canon_sha(pre_edges_by_k[k]),
                    "new_sha256": _canon_sha(e),
                }
            )
        is_cross = (e["source_key"] not in selected_set) or (e["target_key"] not in selected_set)
        if is_cross:
            cross_count += 1
        for side_key, side_scope, side_digest, side_assets in (
            (e["source_key"], e["source_scope"], e["source_digest"], e["source_asset_hashes"]),
            (e["target_key"], e["target_scope"], e["target_digest"], e["target_asset_hashes"]),
        ):
            if side_key in selected_set:
                continue
            rec = external_map.setdefault(
                side_key,
                {
                    "source_key": side_key,
                    "course_id": (questions_by_key.get(side_key) or {}).get("course_id") or "",
                    "content_digest": side_digest,
                    "asset_hashes": side_assets,
                    "required_scopes": set(),
                    "incident_edge_count": 0,
                },
            )
            rec["required_scopes"].add(side_scope)
            rec["incident_edge_count"] += 1

    external_list = [
        {**v, "required_scopes": sorted(v["required_scopes"])}
        for _, v in sorted(external_map.items())
    ]

    deps_doc = {
        "schema_version": 1,
        "not_a_rust_sidecar": True,
        "usage_note": (
            "Choose EITHER package_edges_v1.json (receiving DB already has all external endpoints listed below) "
            "OR package_edges_internal_v1.json (standalone/empty receiving DB with only this package). "
            "Never pass this dependencies file to `retrieval edges-import`."
        ),
        "package_edges_v1": {
            "path": str(full_path),
            "sha256": digest(full_path),
            "entry_count": len(sorted_entries),
            "tier_counts": dict(Counter(e["tier"] for e in sorted_entries)),
        },
        "package_edges_internal_v1": {
            "path": str(internal_path),
            "sha256": digest(internal_path),
            "entry_count": len(internal_entries),
            "tier_counts": dict(Counter(e["tier"] for e in internal_entries)),
        },
        "cross_boundary_edge_count": cross_count,
        "external_endpoint_count": len(external_list),
        "external_endpoints": external_list,
        "replaced_existing_keys": replaced_prior,
        "baseline_fingerprint": baseline_fingerprint,
    }
    write(deps_path, deps_doc)
    return {
        "full_path": str(full_path),
        "internal_path": str(internal_path),
        "dependencies_path": str(deps_path),
        "full_count": len(sorted_entries),
        "internal_count": len(internal_entries),
        "cross_count": cross_count,
        "external_endpoint_count": len(external_list),
    }
