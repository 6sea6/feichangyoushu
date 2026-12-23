"""Pure directed recommendation-edge planning, conservative mirroring, judging jobs,
concept firewall / linting, and dual-file (full incremental + internal subset) packaging.

Takes immutable snapshots only; never mutates SQLite or imports legacy wave/backfill scripts.
"""
from __future__ import annotations

from collections import Counter, defaultdict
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
    BOILERPLATE_REASON_RE,
    ch_bucket,
    check_graph_transitivity,
    concept_scope,
    has_8b_theorem_node,
    is_8a_only,
    is_forward_cross_grade,
    lint_entries,
    task_kind_class,
    valid_scopes,
)
from math_text import format_solution_for_edge_card, html_to_readable
from prepare_package_batch import (
    balanced_chunks,
    extract_ordered_page_assets,
    pack_labeled_pngs_for_job,
    render_approved_assets_to_png,
    sanitize_image_label,
)
from web_runner import MAX_ATTACHMENTS, TransportJob

EDGE_RULES_VERSION = "package_edges_v3_2026_12_21_r1"
EDGE_GUIDE_PATH = PIPE / "EDGE_GUIDE_V2.md"
VALID_TIERS = frozenset({"equivalent", "variant", "related", "reject"})
DEFAULT_EDGE_TEXT_PAIRS_PER_JOB = 42
V3_EDGE_TEXT_PAIRS_PER_JOB = 50
DEFAULT_EDGE_IMG_PAIRS_PER_JOB = 24
DEFAULT_EDGE_INDIVIDUAL_DRIVE_URL_THRESHOLD = 18
V3_CLUSTER_RESCUE_SCORE_THRESHOLD = 0.78
V3_VARIANT_SPOT_CHECK_MAX = 2
V3_DENSE_DEFER_MAX_REP_SCORE = 0.85
V3_DENSE_RELATED_TOP1_MIN_SCORE = 0.75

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
        "cross_grade_forward_default",
        "ch16_ch17_reverse_default",
        "asymmetric_multipart_whole_default",
        "task_kind_firewall",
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
    mutual_nn = sorted(
        [(sk, tk) for (sk, tk) in a_pairs if sk < tk and (tk, sk) in a_pairs]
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
            "mutual_nn_pairs": len(mutual_nn),
        },
        "eligible_N": eligible_n,
        "excluded_targets": excluded_targets,
        "plan_A": plan_a,
        "plan_B": plan_b,
        "already_covered": already_covered,
        "stale_or_recheck": stale_or_recheck,
        "mutual_cross_pairs": [list(p) for p in mutual_cross],
        "mutual_nn_pairs": [list(p) for p in mutual_nn],
    }


def prepare_bidirectional_plan(edge_plan: dict[str, Any]) -> dict[str, Any]:
    """Fold mutual NN & mutual NO/ON cross pairs into single-pass bidirectional edges_a items,
    and isolate non-mutual plan_B items that have zero dependency on edges_a for immediate pipelining.
    """
    plan_a = list(edge_plan.get("plan_A") or [])
    plan_b = list(edge_plan.get("plan_B") or [])
    a_pairs = {(x["source_key"], x["target_key"]) for x in plan_a}
    b_pairs = {(x["source_key"], x["target_key"]) for x in plan_b}

    plan_a_items: list[dict[str, Any]] = []
    skipped_nn_reverses = 0
    mutual_cross_count = 0
    mutual_nn_count = 0

    for item in plan_a:
        sk, tk = item["source_key"], item["target_key"]
        if (tk, sk) in a_pairs:
            # Mutual NN pair: judge once bidirectionally in canonical order (sk < tk).
            if sk > tk:
                skipped_nn_reverses += 1
                continue
            plan_a_items.append({**item, "bidirectional": True, "bidirectional_kind": "NN"})
            mutual_nn_count += 1
        elif (tk, sk) in b_pairs:
            # Mutual NO <-> ON pair: judge both N->O and O->N explicitly in 1 edges_a call.
            plan_a_items.append({**item, "bidirectional": True, "bidirectional_kind": "NO_ON"})
            mutual_cross_count += 1
        else:
            plan_a_items.append({**item, "bidirectional": False})

    plan_b_mutual = [item for item in plan_b if (item["target_key"], item["source_key"]) in a_pairs]
    plan_b_non_mutual = [item for item in plan_b if (item["target_key"], item["source_key"]) not in a_pairs]

    return {
        "plan_a_items": plan_a_items,
        "plan_b_mutual": plan_b_mutual,
        "plan_b_non_mutual": plan_b_non_mutual,
        "mutual_nn_count": mutual_nn_count,
        "mutual_cross_count": mutual_cross_count,
        "skipped_nn_reverses": skipped_nn_reverses,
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
        if task_kind_class(tp_a, ts_a) != task_kind_class(sp_b, ss_b):
            return None, "task_kind_firewall"
        if is_8a_only(tp_a) and has_8b_theorem_node(sp_b):
            return None, "cross_grade_8a_to_8b_blocked"
        fwd_cg, _ = is_forward_cross_grade(tp_a, sp_b, ts_a, ss_b)
        if fwd_cg:
            return None, "cross_grade_forward_blocked"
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
    """Try conservative mirroring for plan_B from finalized A edges + existing baseline edges.

    Deduplicates rev_pool by edge_logical_key so freshly judged finalized_a_edges cleanly supersede
    stale existing_edges for re-judged pairs (fixing revised/rerun multi_scope_reverse false blocks),
    and recognizes plan_B directions already directly judged bidirectionally in finalized_a_edges.
    """
    finalized_by_pair: dict[tuple[str, str], dict[tuple[str, str, str, str], dict[str, Any]]] = {}
    for e in finalized_a_edges:
        finalized_by_pair.setdefault((e["source_key"], e["target_key"]), {})[edge_logical_key(e)] = e

    existing_by_pair: dict[tuple[str, str], dict[tuple[str, str, str, str], dict[str, Any]]] = {}
    for e in existing_edges:
        existing_by_pair.setdefault((e["source_key"], e["target_key"]), {})[edge_logical_key(e)] = e

    rev_pool: dict[tuple[str, str], list[dict[str, Any]]] = {}
    for pair in set(existing_by_pair.keys()) | set(finalized_by_pair.keys()):
        if pair in finalized_by_pair:
            # Freshly judged finalized_a_edges supersede stale existing_edges for the same directed pair.
            rev_pool[pair] = list(finalized_by_pair[pair].values())
        else:
            rev_pool[pair] = list(existing_by_pair[pair].values())

    mirrored_edges: list[dict[str, Any]] = []
    remaining_b: list[dict[str, Any]] = []
    audit_log: list[dict[str, Any]] = []
    bidirectional_covered_count = 0

    for item in plan_b:
        sk, tk = item["source_key"], item["target_key"]
        if (sk, tk) in finalized_by_pair:
            bidirectional_covered_count += 1
            audit_log.append(
                {
                    "pair": [sk, tk],
                    "decision": "judged_bidirectional_in_a",
                    "reason": "covered_by_bidirectional_edges_a",
                    "judged_keys": [list(k) for k in finalized_by_pair[(sk, tk)]],
                }
            )
            continue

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
        "bidirectional_covered_count": bidirectional_covered_count,
        "mirrored_count": len(mirrored_edges),
        "remaining_count": len(remaining_b),
    }


def _ensure_asset_pngs(
    *,
    asset_paths: list[Path],
    cache_dir: Path,
    tmp_dir: Path | None = None,
    asset_sha_by_path: dict[str, str] | None = None,
    use_global_cache: bool = True,
) -> dict[str, Path]:
    """Convert approved .svg/.webp/.png assets via the shared immutable <asset_sha256>.png cache."""
    return render_approved_assets_to_png(
        asset_paths=asset_paths,
        cache_dir=cache_dir,
        tmp_dir=tmp_dir,
        asset_sha_by_path=asset_sha_by_path,
        use_global_cache=use_global_cache,
    )


def _pack_pngs_for_job(
    *,
    labeled_pngs: list[tuple[str, Path]],
    out_dir: Path,
    max_attachments: int,
) -> tuple[list[dict[str, str]], dict[str, str]]:
    """Pack labeled (label, png_path) into <= max_attachments crisp PNGs (individual if <= max, else 2x2 grids)."""
    return pack_labeled_pngs_for_job(
        labeled_pngs=labeled_pngs,
        out_dir=out_dir,
        max_attachments=max_attachments,
    )


def _cluster_pairs_by_jaccard_hub(
    items: list[dict[str, Any]],
    *,
    docs_by_key: dict[str, dict[str, Any]] | None = None,
) -> list[dict[str, Any]]:
    """Group pairs by smaller-cardinality hub endpoint and order hubs via greedy Jaccard neighbor overlap."""
    if len(items) <= 1:
        return list(items)
    n_src = len({x["source_key"] for x in items})
    n_tgt = len({x["target_key"] for x in items})
    if n_tgt < n_src:
        hub_field, spoke_field = "target_key", "source_key"
    else:
        hub_field, spoke_field = "source_key", "target_key"

    hub_groups: dict[str, list[dict[str, Any]]] = {}
    for x in items:
        hub_groups.setdefault(x[hub_field], []).append(x)
    for h in hub_groups:
        hub_groups[h].sort(key=lambda x: x[spoke_field])

    neighbor_sets: dict[str, set[str]] = {}
    for h, grp in hub_groups.items():
        nset = {x[spoke_field] for x in grp}
        if docs_by_key is not None:
            for x in grp:
                for k in (x["source_key"], x["target_key"]):
                    for p in (docs_by_key.get(k) or {}).get("approved_images") or []:
                        nset.add(f"img:{Path(p).name}")
        neighbor_sets[h] = nset

    remaining = set(hub_groups.keys())
    cur = min(remaining)
    ordered_hubs = [cur]
    remaining.remove(cur)

    while remaining:
        cur_set = neighbor_sets[cur]
        best_h = None
        best_score = -1.0
        for cand in sorted(remaining):
            cset = neighbor_sets[cand]
            union_sz = len(cur_set | cset)
            jacc = (len(cur_set & cset) / union_sz) if union_sz else 0.0
            if jacc > best_score:
                best_score = jacc
                best_h = cand
        assert best_h is not None
        ordered_hubs.append(best_h)
        remaining.remove(best_h)
        cur = best_h

    return [item for h in ordered_hubs for item in hub_groups[h]]


def _pack_img_edge_items_balanced(
    img_items: list[dict[str, Any]],
    *,
    docs_by_key: dict[str, dict[str, Any]],
    png_map: dict[str, Path],
    max_pairs: int,
    max_figs: int,
) -> list[list[dict[str, Any]]]:
    """Pack image-bearing edge items respecting pair & figure caps while balancing tail batches without adding jobs."""
    if not img_items:
        return []

    item_figs = [
        {
            str(Path(p).resolve())
            for k in (item["source_key"], item["target_key"])
            for p in (docs_by_key[k].get("approved_images") or [])
            if str(Path(p).resolve()) in png_map
        }
        for item in img_items
    ]

    def _greedy(pair_cap: int) -> list[list[dict[str, Any]]]:
        batches: list[list[dict[str, Any]]] = []
        cur: list[dict[str, Any]] = []
        cur_figs: set[str] = set()
        for item, pfigs in zip(img_items, item_figs):
            if cur and (len(cur) >= pair_cap or len(cur_figs | pfigs) > max_figs):
                batches.append(cur)
                cur, cur_figs = [], set()
            cur.append(item)
            cur_figs |= pfigs
        if cur:
            batches.append(cur)
        return batches

    greedy = _greedy(max_pairs)
    k = len(greedy)
    if k <= 1:
        return greedy
    bal_cap = (len(img_items) + k - 1) // k
    if bal_cap < max_pairs:
        balanced = _greedy(bal_cap)
        if len(balanced) <= k:
            return balanced
    return greedy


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
    text_pairs_per_job: int = DEFAULT_EDGE_TEXT_PAIRS_PER_JOB,
    img_pairs_per_job: int = DEFAULT_EDGE_IMG_PAIRS_PER_JOB,
    tmp_dir: Path | None = None,
    edge_individual_drive_urls: bool = False,
    individual_drive_url_threshold: int = DEFAULT_EDGE_INDIVIDUAL_DRIVE_URL_THRESHOLD,
    max_figs_per_img_job: int | None = None,
    symmetric_v3: bool = False,
) -> list[TransportJob]:
    """Pack directed/bidirectional/symmetric-V3 pair judging jobs with global PNG cache, Jaccard hub clustering, and balanced batches."""
    if not planned_items:
        return []
    # Defense-in-depth pair deduplication: never emit duplicate pairs into a judging packet
    # (preserves exact input order and byte-identical items when planned_items is already unique).
    deduped_planned: list[dict[str, Any]] = []
    seen_planned_sigs: dict[tuple[str, str], int] = {}
    for item in planned_items:
        sk, tk = item["source_key"], item["target_key"]
        sig = tuple(sorted((sk, tk))) if symmetric_v3 else (sk, tk)
        if sig in seen_planned_sigs:
            idx_prev = seen_planned_sigs[sig]
            prev = deduped_planned[idx_prev]
            if float(item.get("score") or 0.0) > float(prev.get("score") or 0.0):
                deduped_planned[idx_prev] = item
            continue
        seen_planned_sigs[sig] = len(deduped_planned)
        deduped_planned.append(item)
    planned_items = deduped_planned

    work_dir = Path(work_dir).resolve()
    pub_dir = work_dir / "public" / stage_name
    pub_dir.mkdir(parents=True, exist_ok=True)
    png_cache_dir = work_dir / "public/_img_png_cache"
    effective_text_pairs = (
        V3_EDGE_TEXT_PAIRS_PER_JOB
        if (symmetric_v3 and text_pairs_per_job == DEFAULT_EDGE_TEXT_PAIRS_PER_JOB)
        else text_pairs_per_job
    )

    guide_file = pub_dir / "edge_guide_v2.md"
    guide_text = EDGE_GUIDE_PATH.read_text(encoding="utf-8") if EDGE_GUIDE_PATH.is_file() else "# Edge Guide V2\n"
    guide_file.write_text(guide_text, encoding="utf-8")
    guide_attach = {"path": str(guide_file.resolve()), "sha256": digest(guide_file)}

    # Split pure-text pairs from image-bearing pairs for optimal batch density & visual accuracy.
    text_items: list[dict[str, Any]] = []
    img_items: list[dict[str, Any]] = []
    all_asset_paths: list[Path] = []
    sha_by_path: dict[str, str] = {}
    for item in planned_items:
        p_imgs: list[Path] = []
        for k in (item["source_key"], item["target_key"]):
            doc = docs_by_key[k]
            sha_by_name = {Path(rel).name: sha for rel, sha in (doc.get("asset_hashes") or {}).items()}
            for p_str in doc.get("approved_images") or []:
                p = Path(p_str)
                if p.is_file():
                    rp = p.resolve()
                    p_imgs.append(rp)
                    if rp.name in sha_by_name:
                        sha_by_path[str(rp)] = sha_by_name[rp.name]
        if p_imgs:
            img_items.append(item)
            all_asset_paths.extend(p_imgs)
        else:
            text_items.append(item)

    png_map = _ensure_asset_pngs(
        asset_paths=all_asset_paths,
        cache_dir=png_cache_dir,
        tmp_dir=tmp_dir,
        asset_sha_by_path=sha_by_path,
    )

    text_items = _cluster_pairs_by_jaccard_hub(text_items, docs_by_key=None)
    img_items = _cluster_pairs_by_jaccard_hub(img_items, docs_by_key=docs_by_key)

    max_img_slots = MAX_ATTACHMENTS - 2  # reserve 2 for guide + packet.md => 8 attachments (up to 32 figs in 2x2 sheets)
    effective_max_figs = (
        max(1, int(max_figs_per_img_job))
        if max_figs_per_img_job is not None
        else max_img_slots * 4
    )

    batches: list[tuple[str, list[dict[str, Any]]]] = []
    for chunk in balanced_chunks(text_items, effective_text_pairs):
        batches.append(("text", chunk))
    for chunk in _pack_img_edge_items_balanced(
        img_items,
        docs_by_key=docs_by_key,
        png_map=png_map,
        max_pairs=img_pairs_per_job,
        max_figs=effective_max_figs,
    ):
        batches.append(("img", chunk))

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
            for fig_idx, (flbl, rp_str) in enumerate(ordered_imgs, 1):
                if len(ordered_imgs) == 1:
                    lbl = f"Q{qid}_{sk.split(':')[-1]}"
                else:
                    clean_flbl = sanitize_image_label(flbl, fallback=f"fig{fig_idx}", max_len=24)
                    lbl = f"Q{qid}_{sk.split(':')[-1]}_{clean_flbl}"
                labeled_pngs.append((lbl, png_map[rp_str]))
                key_img_labels.setdefault(sk, []).append(lbl)

        use_individual_drive_urls = (
            bool(edge_individual_drive_urls)
            and 0 < len(labeled_pngs) <= max(1, int(individual_drive_url_threshold))
        )
        effective_img_slots = len(labeled_pngs) if use_individual_drive_urls else max_img_slots
        attach_imgs, loc_by_label = _pack_pngs_for_job(
            labeled_pngs=labeled_pngs,
            out_dir=j_pub_dir,
            max_attachments=effective_img_slots,
        )

        bidirectional_pairs = [(x["source_key"], x["target_key"]) for x in grp if x.get("bidirectional")]
        has_bidirectional = bool(bidirectional_pairs) and not symmetric_v3
        expected_pairs: list[tuple[str, str]] = []
        for x in grp:
            expected_pairs.append((x["source_key"], x["target_key"]))
            if x.get("bidirectional") and not symmetric_v3:
                expected_pairs.append((x["target_key"], x["source_key"]))

        if symmetric_v3:
            lines = [
                f"# Retrieval V3 对称原型精判任务 {jid}（共 {len(grp)} 组题对，类型：{kind}）",
                "默认每组题对按**无向对称关系**仅判一次（`directed: false`）；**仅当**两题存在真实跨学段前置（低年级→高年级受限）、正逆运算（16↔17章）或子步骤单向依赖时设 `directed: true`，并视需要补 `reverse_tier`/`reverse_reason_zh`/`reverse_diff_zh`。",
                '返回单个严格 JSON 代码块：`{"batch_id":"...","entries":[{"source_key":"A","source_scope":"...","target_key":"B","target_scope":"...","directed":false,"tier":"equivalent|variant|related|reject","reason_zh":"...","diff_zh":"本题：...；候选题：..."}]}`',
                "",
                "## 一、涉及题目完整卡片（每题仅列一次；先读题干与完整解析，再参考归属摘要）",
            ]
        elif has_bidirectional:
            lines = [
                f"# 推荐边精判任务 {jid}（共 {len(grp)} 组题对 / {len(expected_pairs)} 个有向方向，含 {len(bidirectional_pairs)} 组双向互判，类型：{kind}）",
                "请严格逐组精判：标记 `[双向互判 A↔B]` 的题对必须同时显式判定 `A→B` 与 `B→A` 两个方向（允许正反方向 `tier`/`reason_zh`/`diff_zh` 不同），标记 `[单向 A→B]` 的题对仅判定 `A→B`。",
                '返回单个严格 JSON 代码块：`{"batch_id":"...","entries":[{"source_key":"A","source_scope":"...","target_key":"B","target_scope":"...","bidirectional":true,"tier":"...","reason_zh":"...","diff_zh":"本题：...；候选题：...","reverse_tier":"...","reverse_reason_zh":"...","reverse_diff_zh":"本题：...；候选题：..."}]}`（单向对省略 `bidirectional`/`reverse_*`；也可直接输出两条独立有向条目 `A→B` 与 `B→A`）。',
                "",
                "## 一、涉及题目完整卡片（每题仅列一次；先读题干与完整解析，再参考归属摘要）",
            ]
        else:
            lines = [
                f"# 有向推荐边精判任务 {jid}（共 {len(grp)} 个有向对，类型：{kind}）",
                "请严格逐对独立判定每个有向对（source -> target），禁止把互逆方向合并或复用对方理由。",
                '返回单个严格 JSON 代码块：`{"batch_id":"...","entries":[{"source_key":"...","source_scope":"...","target_key":"...","target_scope":"...","tier":"equivalent|variant|related|reject","reason_zh":"...","diff_zh":"本题：...；候选题：..."}]}`',
                "",
                "## 一、涉及题目完整卡片（每题仅列一次；先读题干与完整解析，再参考归属摘要）",
            ]
        for sk in involved_keys:
            doc = docs_by_key[sk]
            q = questions_by_key.get(sk) or {}
            prof = profiles_by_key.get(sk) or {}
            draft = drafts_by_key.get(sk) or {}
            draft_html = ((draft.get("draft") or {}).get("html") if isinstance(draft, dict) else "") or ""
            stem_txt = html_to_readable("\n".join(p.get("html") or "" for p in q.get("pages") or [])) or doc.get("stem_text") or ""
            sol_txt = (
                format_solution_for_edge_card(draft_html, is_html=True)
                if draft_html.strip()
                else format_solution_for_edge_card(doc.get("solution_text") or "", is_html=False)
            )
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
                    f"- 题干：\n{stem_txt}",
                    f"- 解析（分问保底，勿漏后问）：\n{sol_txt}",
                    f"- 已有分问归属（仅供参考，核实以题干/解析/实图为准）：{parts_desc}",
                    "",
                ]
            )

        lines.append("## 二、待判题对清单（逐条输出，方向不可颠倒，严禁遗漏）")
        for n_i, item in enumerate(grp, 1):
            sc_hint = ""
            extra_hints = [
                f"{h[0]}↔{h[1]}"
                for h in (item.get("candidate_scope_hints") or [])[1:4]
                if isinstance(h, (list, tuple)) and len(h) >= 2
            ]
            if item.get("source_scope") or item.get("target_scope"):
                extra_txt = f"；其他高分候选分问：{'、'.join(extra_hints)}" if extra_hints else ""
                sc_hint = f" （建议聚焦分问：{item.get('source_scope') or '*'} ↔ {item.get('target_scope') or '*'}{extra_txt}）"
            cg_tag = ""
            sp_i = profiles_by_key.get(item["source_key"])
            tp_i = profiles_by_key.get(item["target_key"])
            if sp_i and tp_i:
                fwd_st, span_st = is_forward_cross_grade(
                    sp_i, tp_i, item.get("source_scope"), item.get("target_scope")
                )
                fwd_ts, span_ts = is_forward_cross_grade(
                    tp_i, sp_i, item.get("target_scope"), item.get("source_scope")
                )
                if fwd_st:
                    cg_tag = f" [CROSS-GRADE 上向跨册 {span_st}：默认最高 related]"
                elif fwd_ts:
                    cg_tag = f" [CROSS-GRADE 下向复习 {span_ts}：若给 equivalent/variant 须设 \"directed\": true]"
            if symmetric_v3:
                proto_tag = f" [原型代表/簇规模={item['cluster_size']}]" if item.get("cluster_size") else ""
                lines.append(f"{n_i}. [对称原型 A↔B]{proto_tag}{cg_tag} `{item['source_key']}` ↔ `{item['target_key']}`{sc_hint}")
            elif item.get("bidirectional"):
                lines.append(f"{n_i}. [双向互判 A↔B]{cg_tag} `{item['source_key']}` ↔ `{item['target_key']}`{sc_hint}")
            else:
                lines.append(f"{n_i}. [单向 A→B]{cg_tag} `{item['source_key']}` → `{item['target_key']}`{sc_hint}")

        pkt = j_pub_dir / f"{jid}_packet.md"
        pkt.write_text("\n".join(lines), encoding="utf-8")
        files = [guide_attach, {"path": str(pkt.resolve()), "sha256": digest(pkt)}, *attach_imgs]
        img_hint = (
            "本批附有高清原始单图 PNG（Drive 链接直读），请务必核图判断几何条件与图形结构。"
            if use_individual_drive_urls
            else (
                "本批附有清晰 PNG 题图（或 2×2 标注拼图 SHEET_*.png），请务必核图判断几何条件与图形结构。"
                if attach_imgs
                else "本批为纯文字题对。"
            )
        )
        if symmetric_v3:
            bidir_rule = (
                f"6. **对称原型精判规范**：每组 `[对称原型 A↔B]` 仅需输出 1 条代表性判定（默认 `\"directed\": false`）；若存在跨学段/16↔17章/局部-综合单向边界导致正反向 `tier` 不同，设 `\"directed\": true` 并写明 `reverse_tier`/`reverse_reason_zh`/`reverse_diff_zh`。\n"
                f"7. 仅输出单个严格 ```json 代码块，顶层为 `{{\"batch_id\":\"{jid}\",\"entries\":[...]}}`，精确覆盖全部 {len(grp)} 组题对。"
            )
        elif has_bidirectional:
            bidir_rule = (
                f"6. **双向互判规范**：凡标记 `[双向互判 A↔B]` 的 {len(bidirectional_pairs)} 组题对，必须显式给出正向（`A→B`：`tier`/`reason_zh`/`diff_zh`）与反向（`B→A`：`reverse_tier`/`reverse_reason_zh`/`reverse_diff_zh`）的独立判定（或输出两条独立有向条目）；跨学段（低年级→高年级受限但高年级→低年级可按同型评估）、16↔17章、局部与综合题须据实给出不同方向的 `tier` 与文案。\n"
                f"7. 仅输出单个严格 ```json 代码块，顶层为 `{{\"batch_id\":\"{jid}\",\"entries\":[...]}}`，精确覆盖全部 {len(grp)} 组题对（共 {len(expected_pairs)} 个有向方向），方向不可颠倒。"
            )
        else:
            bidir_rule = f"6. 仅输出单个严格 ```json 代码块，顶层为 `{{\"batch_id\":\"{jid}\",\"entries\":[...]}}`，精确覆盖全部 {len(grp)} 个有向对，方向不可颠倒。"
        prompt = (
            f"请作为初中数学教研与检索精判专家，完整阅读附件《edge_guide_v2.md》和《{pkt.name}》，逐条独立精判全部 {len(grp)} 组推荐对。\n"
            f"{img_hint}\n"
            f"### 硬性红线（本机脚本自动校验，任一违例即退回）\n"
            f"1. **概念/题型防火墙**：凡任一侧所选分问 `goal` 为 `definition`、`recall_properties`、`recognize` 或 `judge_true_false`，而另一侧为实作计算/求解/证明/作图时，`tier` 最高只能给 `\"related\"`，严禁 `\"equivalent\"` 或 `\"variant\"`！\n"
            f"2. **全六册跨学段与正逆运算红线**：低年级节点（`7a<7b<8a<8b<9a<9b`）指向更高年级新定理/新章节节点时默认最高 `\"related\"`；整式乘法（16章）与因式分解（17章）互为逆运算，默认最高 `\"related\"`。\n"
            f"3. **粒度守恒**：多问综合题与单问题在 `\"equivalent\"`/`\"variant\"` 档下，多问侧必须精确绑定到实际匹配的子问（如 `\"第（1）问\"`），严禁粗绑 `\"整题\"`！所有 `source_scope`/`target_scope` 必须取自卡片“合法分问”列表。\n"
            f"4. **文案规范与反套话红线**：`reason_zh` 严格 20–75 字，客观陈述具体共同方法或具体拒绝机制（**严禁**出现“本题/候选题/源题/目标题/前者/后者/A题/B题”等顺序代词，**严禁**使用“两题考查模型不同/不配练”等空洞套话）；`diff_zh` 必须严格采用 `本题：…；候选题：…` 双侧格式（两侧均具体非空且不含套话）。\n"
            f"5. **以题干与完整解析为准，禁止盲从摘要**：卡片已将题干与完整分问解析置于归属摘要之前；凡涉及图形性质或具体步骤，必须以题干、解析与所附 PNG 实图为准，若“已有分问归属”摘要与实图/解析不符，严禁照抄。\n"
            f"{bidir_rule}"
        )
        job_meta: dict[str, Any] = {
            "batch_id": jid,
            "expected_pairs": expected_pairs,
            "bidirectional_pairs": bidirectional_pairs,
            "symmetric_v3": bool(symmetric_v3),
        }
        if use_individual_drive_urls:
            job_meta["individual_drive_urls"] = True
            job_meta["upload_mode"] = "drive"
        jobs.append(
            TransportJob(
                job_id=jid,
                stage=stage_name,
                input_sha256=_canon_sha({"jid": jid, "model": model, "files": [f["sha256"] for f in files]}),
                model=model,
                prompt=prompt,
                files=files,
                fresh_conversation=True,
                metadata=job_meta,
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
    strict_v3: bool = False,
) -> list[dict[str, Any]]:
    """Strictly hydrate & validate one directed/bidirectional/symmetric-V3 edge judging batch output."""
    if not isinstance(parsed, dict):
        raise ValueError(f"Edge output {job.job_id} must be a JSON object")
    if parsed.get("batch_id") is not None and parsed.get("batch_id") != job.metadata["batch_id"]:
        raise ValueError(f"Edge output batch_id mismatch: {parsed.get('batch_id')!r}")
    raw_entries = parsed.get("entries")
    if not isinstance(raw_entries, list):
        raise ValueError(f"Edge output {job.job_id} missing entries list")

    expected_pairs = {tuple(p) for p in job.metadata["expected_pairs"]}
    bidirectional_pairs = {tuple(p) for p in (job.metadata.get("bidirectional_pairs") or [])}
    is_symmetric_v3 = bool(job.metadata.get("symmetric_v3"))
    seen_pairs: set[tuple[str, str]] = set()
    seen_k: set[tuple[str, str, str, str]] = set()
    hydrated: list[dict[str, Any]] = []
    errors: list[str] = []

    def _emit_directed(
        sk: str,
        ss: str,
        tk: str,
        ts: str,
        tier: str,
        reason: str,
        diff: str,
        *,
        directed_flag: bool | None = None,
        allow_reverse_expected: bool = False,
    ) -> None:
        row_errs: list[str] = []
        if sk == tk:
            row_errs.append(f"Self-loop rejected in {job.job_id}: {sk}")
        pair_expected = (sk, tk) in expected_pairs or (allow_reverse_expected and (tk, sk) in expected_pairs)
        if not pair_expected:
            row_errs.append(f"Unexpected directed pair ({sk} -> {tk}) in {job.job_id}")
        else:
            seen_pairs.add((sk, tk))
        if tier not in VALID_TIERS:
            row_errs.append(f"Invalid tier {tier!r} for ({sk} -> {tk})")
        if not reason or len(reason) > 2000:
            row_errs.append(f"Invalid reason_zh length ({len(reason)}) for ({sk} -> {tk})")
        elif strict_v3 and tier == "reject" and BOILERPLATE_REASON_RE.match(reason):
            row_errs.append(f"Boilerplate reject reason_zh rejected in {job.job_id} for ({sk} -> {tk}): {reason!r}")
        if len(diff) < 12 or len(diff) > 2000 or BOILERPLATE_DIFF_RE.match(diff):
            row_errs.append(f"Weak or boilerplate diff_zh for ({sk} -> {tk}): {diff!r}")

        sp = profiles_by_key.get(sk)
        tp = profiles_by_key.get(tk)
        if not sp or not tp:
            row_errs.append(f"Missing live profile for ({sk} -> {tk})")
        else:
            if ss not in valid_scopes(sp):
                row_errs.append(f"Invalid source_scope {ss!r} for {sk}; allowed={sorted(valid_scopes(sp))}")
            if ts not in valid_scopes(tp):
                row_errs.append(f"Invalid target_scope {ts!r} for {tk}; allowed={sorted(valid_scopes(tp))}")

        k = (sk, ss, tk, ts)
        if k in seen_k:
            row_errs.append(f"Duplicate logical edge key {k} in {job.job_id}")
        else:
            seen_k.add(k)

        if row_errs:
            errors.extend(row_errs)
            return
        if sk not in docs_by_key or tk not in docs_by_key:
            errors.append(f"Missing document binding for ({sk} -> {tk})")
            return

        sdoc = docs_by_key[sk]
        tdoc = docs_by_key[tk]
        row_out: dict[str, Any] = {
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
        if directed_flag is not None:
            row_out["directed"] = bool(directed_flag)
            row_out["origin"] = "llm_judge"
        hydrated.append(row_out)

    for raw in raw_entries:
        if not isinstance(raw, dict):
            errors.append(f"Malformed edge entry in {job.job_id}")
            continue
        sk = str(raw.get("source_key") or "").strip()
        tk = str(raw.get("target_key") or "").strip()
        ss = str(raw.get("source_scope") or "").strip()
        ts = str(raw.get("target_scope") or "").strip()
        tier = str(raw.get("tier") or "").strip()
        reason = str(raw.get("reason_zh") or "").strip()
        diff = str(raw.get("diff_zh") or "").strip()
        directed_val = bool(raw["directed"]) if ("directed" in raw and raw["directed"] is not None) else (False if is_symmetric_v3 else None)
        # In strict V3, deterministically upgrade valid downward cross-grade equivalent/variant
        # edges (max_vol(src) > max_vol(tgt)) from directed=False to directed=True so they never
        # leak upward (matches Rust edges.rs:480-496); upward cross-grade leaks remain strictly rejected.
        if strict_v3 and directed_val is False and tier in ("equivalent", "variant"):
            sp_chk = profiles_by_key.get(sk)
            tp_chk = profiles_by_key.get(tk)
            if sp_chk and tp_chk and ss in valid_scopes(sp_chk) and ts in valid_scopes(tp_chk):
                fwd_st, _ = is_forward_cross_grade(sp_chk, tp_chk, ss, ts)
                fwd_ts, _ = is_forward_cross_grade(tp_chk, sp_chk, ts, ss)
                if not fwd_st and fwd_ts:
                    directed_val = True

        _emit_directed(sk, ss, tk, ts, tier, reason, diff, directed_flag=directed_val)

        is_bidir_row = bool(raw.get("bidirectional")) or ("reverse_tier" in raw)
        if is_bidir_row:
            if not is_symmetric_v3 and (sk, tk) not in bidirectional_pairs:
                errors.append(f"Unexpected bidirectional entry ({sk} <-> {tk}) not planned as bidirectional in {job.job_id}")
                continue
            rev_tier = str(raw.get("reverse_tier") or "").strip()
            if not rev_tier:
                errors.append(f"Bidirectional entry ({sk} <-> {tk}) missing explicit reverse_tier in {job.job_id}")
                continue
            rev_ss = str(raw.get("reverse_source_scope") or ts).strip()
            rev_ts = str(raw.get("reverse_target_scope") or ss).strip()
            rev_reason = str(raw.get("reverse_reason_zh") or "").strip()
            rev_err = False
            if not rev_reason:
                if rev_tier != tier:
                    errors.append(
                        f"Bidirectional entry ({sk} <-> {tk}) has asymmetric reverse_tier ({tier} != {rev_tier}) "
                        f"without explicit reverse_reason_zh"
                    )
                    rev_err = True
                elif DIRECTIONAL_PRONOUN_RE.search(reason) or IMPLICIT_DIRECTION_RE.search(reason):
                    errors.append(
                        f"Bidirectional entry ({sk} <-> {tk}) omitted reverse_reason_zh while reason_zh is directional"
                    )
                    rev_err = True
                else:
                    rev_reason = reason
            rev_diff = str(raw.get("reverse_diff_zh") or "").strip()
            if not rev_diff:
                m = DIFF_SIDES_RE.match(diff)
                if not m:
                    errors.append(
                        f"Bidirectional entry ({sk} <-> {tk}) omitted reverse_diff_zh and diff_zh is not strict two-sided"
                    )
                    rev_err = True
                else:
                    left_s, right_s = m.group(1).strip(), m.group(2).strip()
                    if not left_s or not right_s or SIDE_LABEL_RE.search(left_s) or SIDE_LABEL_RE.search(right_s):
                        errors.append(f"Bidirectional entry ({sk} <-> {tk}) cannot safely swap diff_zh sides")
                        rev_err = True
                    else:
                        rev_diff = f"本题：{right_s}；候选题：{left_s}"
            if rev_err:
                if (tk, sk) in expected_pairs:
                    seen_pairs.add((tk, sk))
                continue
            rev_dir_flag = True if (is_symmetric_v3 and (directed_val or rev_tier != tier)) else (False if is_symmetric_v3 else None)
            _emit_directed(
                tk,
                rev_ss,
                sk,
                rev_ts,
                rev_tier,
                rev_reason,
                rev_diff,
                directed_flag=rev_dir_flag,
                allow_reverse_expected=is_symmetric_v3,
            )

    missing_pairs = expected_pairs - seen_pairs
    if missing_pairs:
        errors.append(f"Edge output {job.job_id} missing planned directed pairs: {sorted(missing_pairs)[:10]}")

    if errors:
        if len(errors) == 1:
            raise ValueError(errors[0])
        shown = errors[:20]
        extra = f"\n... (+{len(errors) - len(shown)} more)" if len(errors) > len(shown) else ""
        raise ValueError(
            f"Edge output {job.job_id} failed with {len(errors)} validation errors:\n"
            + "\n".join(f"- {err}" for err in shown)
            + extra
        )
    return hydrated


def lint_and_firewall_edges(
    *,
    entries: list[dict[str, Any]],
    docs_by_key: dict[str, dict[str, Any]],
    profiles_by_key: dict[str, dict[str, Any]],
    prior_edges: list[dict[str, Any]] | None = None,
    waived_warning_keys: set[tuple[str, str, str, str]] | None = None,
    strict_v3: bool = False,
) -> dict[str, Any]:
    """Run unified binding verification, concept/task-kind firewall, transitivity & lint_edges across full-bank profiles."""
    binding_errors: list[dict[str, Any]] = []
    for e in entries:
        if not _edge_bindings_current(e, docs_by_key):
            binding_errors.append({"code": "binding_mismatch", "edge": list(edge_logical_key(e))})

    rep = lint_entries(entries, profiles_by_key, prior_edges=prior_edges, strict_v3=strict_v3)
    waived = waived_warning_keys or set()
    blocking_warnings = [
        w
        for w in rep["warnings"]
        if w["code"] in HARD_LINT_WARNING_CODES and tuple(w["edge"]) not in waived
    ]
    all_errors = [*binding_errors, *rep["errors"]]
    transitivity = check_graph_transitivity(entries, prior_edges=prior_edges) if strict_v3 else {"contradiction_count": 0, "contradictions": []}
    return {
        **rep,
        "binding_error_count": len(binding_errors),
        "blocking_warning_count": len(blocking_warnings),
        "blocking_warnings": blocking_warnings,
        "transitivity": transitivity,
        "all_errors": all_errors,
        "passed": len(all_errors) == 0 and len(blocking_warnings) == 0,
    }


# ---------------------------------------------------------------------------
# V3 Prototype-First Symmetric Cluster Edge Routing & Guarded Expansion
# ---------------------------------------------------------------------------

def _build_local_equiv_clusters_from_edges(
    existing_edges: list[dict[str, Any]],
    profiles_by_key: dict[str, dict[str, Any]],
) -> tuple[dict[tuple[str, str], str], dict[str, list[tuple[str, str]]], dict[str, tuple[str, str]]]:
    """Build strict anti-chaining part-level (source_key, scope) equivalence clusters from verified edges.

    Guardrails:
      - Only merges symmetric/verified `equivalent` edges between compatible domain & task_kind_class.
      - NEVER chains two different scopes of the same question into one cluster.
      - NEVER merges two clusters that have any `reject` edge between them.
      - Elects the highest-degree (tie-break lexicographic) member as cluster medoid.
    """
    nodes_set: set[tuple[str, str]] = set()
    equiv_pairs: list[tuple[tuple[str, str], tuple[str, str]]] = []
    reject_pairs: set[tuple[tuple[str, str], tuple[str, str]]] = set()
    degree: Counter[tuple[str, str]] = Counter()

    for e in existing_edges:
        a = (e["source_key"], e["source_scope"])
        b = (e["target_key"], e["target_scope"])
        if a == b:
            continue
        tier = str(e.get("tier") or "")
        if tier == "reject":
            reject_pairs.add((a, b))
            reject_pairs.add((b, a))
        elif tier == "equivalent":
            pa = profiles_by_key.get(a[0])
            pb = profiles_by_key.get(b[0])
            if not pa or not pb:
                continue
            if pa.get("status") != "usable" or pb.get("status") != "usable":
                continue
            if pa.get("domain") != pb.get("domain"):
                continue
            if concept_scope(pa, a[1]) != concept_scope(pb, b[1]):
                continue
            if task_kind_class(pa, a[1]) != task_kind_class(pb, b[1]):
                continue
            nodes_set.add(a)
            nodes_set.add(b)
            equiv_pairs.append((a, b))
            degree[a] += 1
            degree[b] += 1

    parent: dict[tuple[str, str], tuple[str, str]] = {n: n for n in nodes_set}
    members: dict[tuple[str, str], set[tuple[str, str]]] = {n: {n} for n in nodes_set}

    def find(x: tuple[str, str]) -> tuple[str, str]:
        while parent[x] != x:
            parent[x] = parent[parent[x]]
            x = parent[x]
        return x

    for a, b in sorted(equiv_pairs):
        ra, rb = find(a), find(b)
        if ra == rb:
            continue
        ma, mb = members[ra], members[rb]
        # Never merge different scopes of the same question.
        if {k for k, _ in ma} & {k for k, _ in mb}:
            continue
        # Never merge across an internal reject contradiction.
        if any((x, y) in reject_pairs for x in ma for y in mb):
            continue
        if len(ma) < len(mb):
            ra, rb = rb, ra
            ma, mb = mb, ma
        parent[rb] = ra
        ma.update(mb)
        del members[rb]

    node_to_cid: dict[tuple[str, str], str] = {}
    cid_to_members: dict[str, list[tuple[str, str]]] = {}
    cid_to_medoid: dict[str, tuple[str, str]] = {}
    for root_node, mems in sorted(members.items()):
        if len(mems) < 2:
            continue
        ordered = sorted(mems, key=lambda x: (-degree[x], x[0], x[1]))
        medoid = ordered[0]
        cid = f"clu_{hashlib.sha256(f'{medoid[0]}|{medoid[1]}'.encode('utf-8')).hexdigest()[:10]}"
        cid_to_members[cid] = ordered
        cid_to_medoid[cid] = medoid
        for m in ordered:
            node_to_cid[m] = cid
    return node_to_cid, cid_to_members, cid_to_medoid


def _build_dense_default_clusters(
    existing_edges: list[dict[str, Any]],
    profiles_by_key: dict[str, dict[str, Any]],
    *,
    selected_set: set[str],
    min_density: float = 0.60,
) -> tuple[dict[str, str], dict[str, dict[str, Any]]]:
    """Build dense mutual-(equivalent+variant) star clusters on old bank strictly for reject pruning (NEVER auto-inherit)."""
    adj: dict[str, set[str]] = defaultdict(set)
    for e in existing_edges:
        if e.get("tier") not in ("equivalent", "variant") or e.get("directed", False):
            continue
        a, b = e["source_key"], e["target_key"]
        if a == b or a in selected_set or b in selected_set:
            continue
        pa, pb = profiles_by_key.get(a), profiles_by_key.get(b)
        if not pa or not pb or pa.get("status") != "usable" or pb.get("status") != "usable":
            continue
        adj[a].add(b)
        adj[b].add(a)

    key_to_dcid: dict[str, str] = {}
    dense_clusters: dict[str, dict[str, Any]] = {}
    for seed in sorted(adj, key=lambda x: (-len(adj[x]), x)):
        if seed in key_to_dcid:
            continue
        cands = [n for n in sorted(adj[seed], key=lambda x: (-len(adj[x]), x)) if n not in key_to_dcid]
        if not cands:
            continue
        members = [seed]
        for n in cands:
            links = sum(1 for m in members if n in adj[m])
            if links / len(members) >= min_density:
                members.append(n)
        if len(members) >= 2:
            dcid = f"dclu_{hashlib.sha256(seed.encode('utf-8')).hexdigest()[:10]}"
            dense_clusters[dcid] = {"medoid": seed, "members": members}
            for m in members:
                key_to_dcid[m] = dcid
    return key_to_dcid, dense_clusters


def build_v3_cluster_edge_plan(
    *,
    candidates_doc: dict[str, Any],
    selected_keys: list[str],
    profiles_by_key: dict[str, dict[str, Any]],
    existing_edges: list[dict[str, Any]],
    changed_evidence_keys: set[str] | None = None,
    rescue_score_threshold: float = V3_CLUSTER_RESCUE_SCORE_THRESHOLD,
    no_top_k: int = 8,
    on_max_rank: int = 5,
    on_min_score: float = 0.50,
    dedup_question_pairs: bool = True,
    use_dense_default_pruning: bool = True,
    dense_reject_rescue_delta: float = 0.12,
    dense_defer_max_rep_score: float = V3_DENSE_DEFER_MAX_REP_SCORE,
) -> dict[str, Any]:
    """Build prototype-first symmetric V3 edge plan with Q-pair dedup, calibrated NO/ON caps & dense-cluster pruning.

    Consumes Rust `candidates --cluster-aware --exclude-judged --per-part` metadata when present:
      1. Applies per-part rank caps (`N->O` / `N<->N` <= `no_top_k`, `O->N` <= `on_max_rank` & score >= `on_min_score`).
      2. Deduplicates multi-part bloat to 1 entry per unordered `(A, B)` question pair (best part-pair + `candidate_scope_hints`).
      3. Routes verified `equivalent` clusters via medoid-first (`auto_inherit_deferred`) for guarded inheritance.
      4. Routes dense mutual-(eq+var) clusters (`density >= 0.60`) via medoid-first (`dense_deferred`) strictly for
         reject pruning (if medoid is `reject` and satellite score < medoid_score + `dense_reject_rescue_delta`, prune!).
    """
    docs_by_id = {int(d["id"]): d for d in candidates_doc.get("documents") or []}
    docs_by_key = {d["source_key"]: d for d in candidates_doc.get("documents") or []}
    selected_set = set(selected_keys)
    changed = set(changed_evidence_keys or set())

    # Index already-judged unordered pairs (symmetrically when !directed, or directed match).
    judged_current_pairs: set[tuple[str, str]] = set()
    for e in existing_edges:
        sk, tk = e["source_key"], e["target_key"]
        if sk in changed or tk in changed:
            continue
        if not _edge_bindings_current(e, docs_by_key):
            continue
        judged_current_pairs.add((sk, tk))
        if not e.get("directed", False):
            judged_current_pairs.add((tk, sk))

    # Read cluster metadata from Rust candidates_doc if present; else build locally from verified edges.
    node_to_cid: dict[tuple[str, str], str] = {}
    cid_to_members: dict[str, list[tuple[str, str]]] = {}
    cid_to_medoid: dict[str, tuple[str, str]] = {}

    rust_clusters = candidates_doc.get("clusters")
    if isinstance(rust_clusters, dict) and rust_clusters:
        # V3_CONTRACT Section 5.2 exact schema: clusters is dict[cluster_id -> {prototype_id, prototype_scope, members: [{id, scope}]}]
        for cid, clu in rust_clusters.items():
            cid_s = str(cid).strip()
            if not cid_s or not isinstance(clu, dict):
                continue
            proto_id = clu.get("prototype_id")
            proto_key = str(
                clu.get("prototype_key")
                or (docs_by_id.get(int(proto_id), {}).get("source_key") if proto_id is not None else "")
                or ""
            )
            proto_sc = str(clu.get("prototype_scope") or "整题")
            mems: list[tuple[str, str]] = []
            for m in clu.get("members") or []:
                mk = str(
                    m.get("source_key")
                    or (docs_by_id.get(int(m["id"]), {}).get("source_key") if m.get("id") is not None else "")
                    or ""
                )
                msc = str(m.get("scope") or "整题")
                if mk:
                    mems.append((mk, msc))
                    node_to_cid[(mk, msc)] = cid_s
            if proto_key:
                cid_to_medoid[cid_s] = (proto_key, proto_sc)
                if (proto_key, proto_sc) not in mems:
                    mems.insert(0, (proto_key, proto_sc))
                    node_to_cid[(proto_key, proto_sc)] = cid_s
            if mems:
                cid_to_members[cid_s] = mems
    elif isinstance(rust_clusters, list) and rust_clusters:
        for clu in rust_clusters:
            cid = str(clu.get("cluster_id") or clu.get("id") or "").strip()
            if not cid:
                continue
            med = clu.get("medoid") or clu.get("prototype") or {}
            med_key = str(med.get("source_key") or docs_by_id.get(int(med.get("id", -1)), {}).get("source_key") or "")
            med_sc = str(med.get("scope") or "整题")
            mems = []
            for m in clu.get("members") or []:
                mk = str(m.get("source_key") or docs_by_id.get(int(m.get("id", -1)), {}).get("source_key") or "")
                msc = str(m.get("scope") or "整题")
                if mk:
                    mems.append((mk, msc))
                    node_to_cid[(mk, msc)] = cid
            if med_key:
                cid_to_medoid[cid] = (med_key, med_sc)
                if (med_key, med_sc) not in mems:
                    mems.insert(0, (med_key, med_sc))
                    node_to_cid[(med_key, med_sc)] = cid
            if mems:
                cid_to_members[cid] = mems
    else:
        node_to_cid, cid_to_members, cid_to_medoid = _build_local_equiv_clusters_from_edges(
            existing_edges, profiles_by_key
        )

    key_to_dense_cid, dense_clusters = (
        _build_dense_default_clusters(existing_edges, profiles_by_key, selected_set=selected_set)
        if use_dense_default_pruning
        else ({}, {})
    )

    auto_skip: list[dict[str, Any]] = []
    auto_inherit_deferred: list[dict[str, Any]] = []
    dense_deferred: list[dict[str, Any]] = []
    needs_llm_judge: list[dict[str, Any]] = []
    seen_sym_keys: set[tuple[str, ...]] = set()
    scheduled_proto_for_cluster: set[tuple[str, str, str]] = set()

    def _iter_source_candidate_rows(src_obj: dict[str, Any]) -> list[tuple[str, int, dict[str, Any]]]:
        """Yield `(source_scope, per_part_rank, cand_dict)` for V3 `part_candidates[]` or legacy `candidates[]`."""
        part_cands = src_obj.get("part_candidates")
        if isinstance(part_cands, list) and part_cands:
            rows: list[tuple[str, int, dict[str, Any]]] = []
            for pc in part_cands:
                sc = str(pc.get("scope") or "整题")
                for part_rank, c in enumerate(pc.get("candidates") or [], 1):
                    rows.append((sc, part_rank, c))
            return rows
        sc_default = str(src_obj.get("scope") or "整题")
        return [(sc_default, part_rank, c) for part_rank, c in enumerate(src_obj.get("candidates") or [], 1)]

    def _orient_for_prompt(k1: str, sc1: str, k2: str, sc2: str) -> tuple[str, str, str, str]:
        """Avoid putting a forbidden upward cross-grade direction first when the reverse is valid downward review."""
        p1, p2 = profiles_by_key.get(k1), profiles_by_key.get(k2)
        if p1 and p2:
            fwd_12, _ = is_forward_cross_grade(p1, p2, sc1, sc2)
            fwd_21, _ = is_forward_cross_grade(p2, p1, sc2, sc1)
            if fwd_12 and not fwd_21:
                return k2, sc2, k1, sc1
        return k1, sc1, k2, sc2

    # Step 1: Filter & optionally deduplicate multi-part bloat to 1 best-scoring candidate per unordered (A, B) Q-pair.
    filtered_rows: list[dict[str, Any]] = []
    for s in candidates_doc.get("sources") or []:
        sid = int(s["id"])
        sdoc = docs_by_id.get(sid)
        if not sdoc:
            continue
        sk = sdoc["source_key"]
        s_in_n = sk in selected_set

        for s_scope, part_rank, c in _iter_source_candidate_rows(s):
            tid = int(c["id"])
            tdoc = docs_by_id.get(tid)
            if not tdoc:
                continue
            tk = tdoc["source_key"]
            t_scope = str(c.get("target_scope") or c.get("scope") or "整题")
            t_in_n = tk in selected_set
            if not s_in_n and not t_in_n:
                continue
            if sk == tk:
                continue

            # Canonicalize new-question side first when exactly one side is in N, else lexicographic for N-N.
            if s_in_n and not t_in_n:
                a_key, a_sc, b_key, b_sc = sk, s_scope, tk, t_scope
            elif t_in_n and not s_in_n:
                a_key, a_sc, b_key, b_sc = tk, t_scope, sk, s_scope
            else:
                if (sk, s_scope) <= (tk, t_scope):
                    a_key, a_sc, b_key, b_sc = sk, s_scope, tk, t_scope
                else:
                    a_key, a_sc, b_key, b_sc = tk, t_scope, sk, s_scope

            score = float(c.get("score") or 0.0)
            route = str(c.get("route") or c.get("routing_bucket") or "").strip().lower()
            # `c` belongs to `tk` (target in candidate row); only read `c`'s cluster metadata when `tk` is the old-bank `b_key`.
            cand_is_b = (tk == b_key and t_scope == b_sc)
            cid = (str(c.get("cluster_id") or "") if cand_is_b else "") or node_to_cid.get((b_key, b_sc), "")
            is_proto_hint = bool(c.get("is_prototype")) if cand_is_b else False

            rec = {
                "source_key": a_key,
                "source_scope": a_sc,
                "target_key": b_key,
                "target_scope": b_sc,
                "rank": part_rank,
                "score": score,
                "subscores": dict(c.get("subscores") or {}),
                "signals": list(c.get("signals") or []),
                "cluster_id": cid or None,
                "cluster_size": int(c.get("cluster_size") or 0) if (cand_is_b and c.get("cluster_size")) else (len(cid_to_members.get(cid, [])) if cid else 0),
                "is_prototype": is_proto_hint,
                "rust_route": route or None,
                "route_reason": c.get("route_reason"),
            }

            # 1a. Explicit Rust auto_skip or already-judged current pair -> 0 LLM calls.
            if route == "auto_skip" or c.get("already_judged_tier") or (a_key, b_key) in judged_current_pairs:
                auto_skip.append({**rec, "skip_reason": c.get("route_reason") or ("rust_auto_skip" if route == "auto_skip" else "already_judged")})
                continue

            # 1b. Calibrated per-part NO / ON tail caps (eliminates noisy unbounded O->N sweep).
            if s_in_n:
                if no_top_k > 0 and part_rank > no_top_k and route != "auto_inherit":
                    auto_skip.append({**rec, "skip_reason": "v3_no_rank_cap"})
                    continue
            else:
                if route != "auto_inherit" and (
                    (on_max_rank > 0 and part_rank > on_max_rank) or score < on_min_score
                ):
                    auto_skip.append({**rec, "skip_reason": "v3_on_rank_score_cap"})
                    continue

            # 1c. Hard cross-domain pre-check (mixed bridges geometry & algebra).
            pa = profiles_by_key.get(a_key)
            pb = profiles_by_key.get(b_key)
            if pa and pb and pa.get("domain") != pb.get("domain") and "mixed" not in (pa.get("domain"), pb.get("domain")):
                auto_skip.append({**rec, "skip_reason": "hard_cross_domain"})
                continue

            filtered_rows.append(rec)

    part_pairs_collapsed = 0
    if dedup_question_pairs:
        grouped_by_qpair: dict[tuple[str, str], list[dict[str, Any]]] = defaultdict(list)
        for rec in filtered_rows:
            qpair = tuple(sorted((rec["source_key"], rec["target_key"])))
            grouped_by_qpair[qpair].append(rec)
        deduped_rows: list[dict[str, Any]] = []
        for qpair, grp_rows in sorted(grouped_by_qpair.items()):
            # Pick highest-scoring part-pair as primary; preserve deterministic ordering on ties.
            grp_rows.sort(
                key=lambda r: (
                    -r["score"],
                    0 if r.get("is_prototype") else 1,
                    r["rank"],
                    r["source_scope"],
                    r["target_scope"],
                )
            )
            best = dict(grp_rows[0])
            part_pairs_collapsed += len(grp_rows) - 1
            seen_hints: set[tuple[str, str]] = set()
            hints: list[list[Any]] = []
            for r in grp_rows:
                # Orient hint scopes to match `best`'s (source_key, target_key) orientation.
                if r["source_key"] == best["source_key"]:
                    h_sc = (r["source_scope"], r["target_scope"])
                else:
                    h_sc = (r["target_scope"], r["source_scope"])
                if h_sc not in seen_hints:
                    seen_hints.add(h_sc)
                    hints.append([h_sc[0], h_sc[1], round(float(r["score"]), 4)])
                    if len(hints) >= 4:
                        break
            best["candidate_scope_hints"] = hints
            deduped_rows.append(best)
    else:
        deduped_rows = filtered_rows

    def _sym_sig(k1: str, sc1: str, k2: str, sc2: str) -> tuple[str, ...]:
        if dedup_question_pairs:
            return tuple(sorted((k1, k2)))
        return (k1, sc1, k2, sc2) if (k1, sc1) <= (k2, sc2) else (k2, sc2, k1, sc1)

    # Step 2: Strict equivalence-cluster prototype routing (medoid judged once in Wave 1; non-medoids deferred ONLY
    # when cluster has >=2 members, medoid is distinct from both endpoints, and (a_key, med_key) is scheduled in Wave 1).
    pre_dense_judge: list[dict[str, Any]] = []
    for rec in deduped_rows:
        a_key, a_sc = rec["source_key"], rec["source_scope"]
        b_key, b_sc = rec["target_key"], rec["target_scope"]
        cid = str(rec.get("cluster_id") or "")
        score = float(rec["score"])
        clu_members = cid_to_members.get(cid, []) if cid else []

        if cid and cid in cid_to_medoid and len(clu_members) >= 2:
            med_key, med_sc = cid_to_medoid[cid]
            if med_key not in (a_key, b_key):
                proto_token = (a_key, "" if dedup_question_pairs else a_sc, cid)
                med_sym_sig = _sym_sig(a_key, a_sc, med_key, med_sc)
                med_in_wave1 = (proto_token in scheduled_proto_for_cluster) or (med_sym_sig in seen_sym_keys)
                if not med_in_wave1 and (a_key, med_key) not in judged_current_pairs:
                    seen_sym_keys.add(med_sym_sig)
                    scheduled_proto_for_cluster.add(proto_token)
                    pk1, psc1, pk2, psc2 = _orient_for_prompt(a_key, a_sc, med_key, med_sc)
                    pre_dense_judge.append(
                        {
                            "source_key": pk1,
                            "source_scope": psc1,
                            "target_key": pk2,
                            "target_scope": psc2,
                            "rank": rec["rank"],
                            "score": score,
                            "subscores": rec["subscores"],
                            "signals": rec["signals"],
                            "cluster_id": cid,
                            "cluster_size": len(clu_members),
                            "is_cluster_medoid": True,
                            "_new_key": a_key,
                            "_old_key": med_key,
                        }
                    )
                    med_in_wave1 = True
                if med_in_wave1:
                    scheduled_proto_for_cluster.add(proto_token)
                    auto_inherit_deferred.append(
                        {
                            **rec,
                            "medoid_key": med_key,
                            "medoid_scope": med_sc,
                            "high_score_rescue_eligible": score >= rescue_score_threshold,
                        }
                    )
                    continue
            elif med_key == b_key:
                proto_token = (a_key, "" if dedup_question_pairs else a_sc, cid)
                scheduled_proto_for_cluster.add(proto_token)

        sym_sig = _sym_sig(a_key, a_sc, b_key, b_sc)
        if sym_sig in seen_sym_keys:
            continue
        seen_sym_keys.add(sym_sig)
        pk1, psc1, pk2, psc2 = _orient_for_prompt(a_key, a_sc, b_key, b_sc)
        # Swap candidate_scope_hints orientation if _orient_for_prompt reversed (a_key, b_key).
        oriented_hints = rec.get("candidate_scope_hints")
        if oriented_hints and pk1 != a_key:
            oriented_hints = [[h[1], h[0], h[2]] for h in oriented_hints]
        pre_dense_judge.append(
            {
                **rec,
                "source_key": pk1,
                "source_scope": psc1,
                "target_key": pk2,
                "target_scope": psc2,
                **({"candidate_scope_hints": oriented_hints} if oriented_hints else {}),
                "is_cluster_medoid": bool(cid and len(clu_members) >= 2 and cid_to_medoid.get(cid, ("", ""))[0] == b_key),
                "_new_key": a_key if a_key in selected_set else None,
                "_old_key": b_key if b_key not in selected_set else None,
            }
        )

    # Step 3: Score-gated dense mutual-(eq+var) medoid-first pruning.
    # High-score groups (rep_score >= dense_defer_max_rep_score) stay directly in Wave 1 (0% reject rate -> zero Wave-2 delay);
    # lower-score groups defer satellites so Wave-1 `reject` / `related` medoids prune dead satellites before Wave 2.
    pinned_equiv_proto_pairs: set[tuple[str, str]] = {
        tuple(sorted((it["source_key"], it["medoid_key"])))
        for it in auto_inherit_deferred
        if it.get("medoid_key")
    }
    if use_dense_default_pruning and key_to_dense_cid:
        by_new_dclu: dict[tuple[str, str], list[int]] = defaultdict(list)
        for idx, item in enumerate(pre_dense_judge):
            nk = item.get("_new_key")
            ok = item.get("_old_key")
            if nk and ok and ok in key_to_dense_cid:
                by_new_dclu[(nk, key_to_dense_cid[ok])].append(idx)
        deferred_indices: set[int] = set()
        for (nk, dcid), idxs in sorted(by_new_dclu.items()):
            if len(idxs) <= 1:
                continue
            d_med = dense_clusters[dcid]["medoid"]
            rep_idx = next(
                (i for i in idxs if pre_dense_judge[i].get("_old_key") == d_med),
                max(idxs, key=lambda i: float(pre_dense_judge[i].get("score") or 0.0)),
            )
            rep_item = pre_dense_judge[rep_idx]
            rep_old = str(rep_item.get("_old_key") or d_med)
            rep_score = float(rep_item.get("score") or 0.0)
            rep_item["dense_cluster_id"] = dcid
            rep_item["dense_cluster_size"] = len(dense_clusters[dcid]["members"])
            if rep_score >= dense_defer_max_rep_score:
                continue
            sat_idxs = [
                i
                for i in idxs
                if i != rep_idx
                and tuple(sorted((pre_dense_judge[i]["source_key"], pre_dense_judge[i]["target_key"])))
                not in pinned_equiv_proto_pairs
            ]
            sat_idxs.sort(
                key=lambda i: (
                    -float(pre_dense_judge[i].get("score") or 0.0),
                    str(pre_dense_judge[i].get("_old_key") or ""),
                )
            )
            for sat_rank, i in enumerate(sat_idxs, 1):
                deferred_indices.add(i)
                sat = {k: v for k, v in pre_dense_judge[i].items() if not k.startswith("_")}
                sat["dense_cluster_id"] = dcid
                sat["dense_rep_key"] = rep_old
                sat["dense_rep_score"] = rep_score
                sat["dense_new_key"] = nk
                sat["dense_sat_rank"] = sat_rank
                sat["dense_reject_rescue_delta"] = dense_reject_rescue_delta
                dense_deferred.append(sat)
        needs_llm_judge = [
            {k: v for k, v in item.items() if not k.startswith("_")}
            for idx, item in enumerate(pre_dense_judge)
            if idx not in deferred_indices
        ]
    else:
        needs_llm_judge = [
            {k: v for k, v in item.items() if not k.startswith("_")}
            for item in pre_dense_judge
        ]

    return {
        "schema_version": 3,
        "rules_version": EDGE_RULES_VERSION,
        "counts": {
            "auto_skip": len(auto_skip),
            "part_pairs_collapsed_by_qpair_dedup": part_pairs_collapsed,
            "auto_inherit_deferred": len(auto_inherit_deferred),
            "dense_deferred": len(dense_deferred),
            "needs_llm_judge": len(needs_llm_judge),
            "clusters_loaded": len(cid_to_members),
            "dense_clusters_loaded": len(dense_clusters),
        },
        "auto_skip": auto_skip,
        "auto_inherit_deferred": auto_inherit_deferred,
        "dense_deferred": dense_deferred,
        "needs_llm_judge": needs_llm_judge,
        "clusters": {
            cid: {"medoid": list(cid_to_medoid[cid]), "members": [list(m) for m in mems]}
            for cid, mems in cid_to_members.items()
        },
        "dense_clusters": dense_clusters,
    }


def expand_v3_cluster_decisions(
    *,
    v3_plan: dict[str, Any],
    judged_prototype_edges: list[dict[str, Any]],
    docs_by_key: dict[str, dict[str, Any]],
    profiles_by_key: dict[str, dict[str, Any]],
    existing_edges: list[dict[str, Any]],
    judged_at: str,
    provenance: str,
    rescue_score_threshold: float = V3_CLUSTER_RESCUE_SCORE_THRESHOLD,
    max_variant_spot_checks: int = V3_VARIANT_SPOT_CHECK_MAX,
    dense_related_top1_min_score: float = V3_DENSE_RELATED_TOP1_MIN_SCORE,
) -> dict[str, Any]:
    """Expand prototype LLM decisions across verified equivalence clusters with strict safety guards.

    Rules:
      - `equivalent` to cluster medoid: inherit `equivalent` to verified cluster members (respecting firewalls),
        plus 0-LLM guarded closure.
      - `reject` to cluster medoid: prune cluster members EXCEPT those with score >= rescue_score_threshold
        (emitted into `rescue_judge_items`).
      - `variant` to cluster medoid: inherit `variant` to compatible cluster members AND emit up to
        `max_variant_spot_checks` divergent members (different goal/curriculum_nodes) into `spot_check_items`.
    """
    clusters = v3_plan.get("clusters") or {}
    # Index judged prototype results by (source_key, target_key) symmetrically when !directed.
    proto_by_pair: dict[tuple[str, str], dict[str, Any]] = {}
    for e in judged_prototype_edges:
        proto_by_pair[(e["source_key"], e["target_key"])] = e
        if not e.get("directed", False):
            proto_by_pair.setdefault((e["target_key"], e["source_key"]), e)

    # Index existing reject pairs to prevent ever inheriting across an existing reject!
    existing_rejects: set[tuple[str, str]] = set()
    for e in existing_edges:
        if e.get("tier") == "reject":
            existing_rejects.add((e["source_key"], e["target_key"]))
            existing_rejects.add((e["target_key"], e["source_key"]))

    inherited_edges: list[dict[str, Any]] = []
    pruned_items: list[dict[str, Any]] = []
    rescue_judge_items: list[dict[str, Any]] = []
    spot_check_items: list[dict[str, Any]] = []
    seen_inherited_k: set[tuple[str, str, str, str]] = {edge_logical_key(e) for e in judged_prototype_edges}

    def _safe_inherit_edge(
        *,
        src_k: str,
        src_sc: str,
        tgt_k: str,
        tgt_sc: str,
        med_key: str,
        proto_edge: dict[str, Any],
        inferred_tag: str,
    ) -> dict[str, Any] | None:
        if src_k == tgt_k or (src_k, tgt_k) in existing_rejects:
            return None
        sdoc = docs_by_key.get(src_k)
        tdoc = docs_by_key.get(tgt_k)
        sp = profiles_by_key.get(src_k)
        tp = profiles_by_key.get(tgt_k)
        if not (sdoc and tdoc and sp and tp):
            return None
        if sp.get("status") != "usable" or tp.get("status") != "usable":
            return None
        if src_sc not in valid_scopes(sp) or tgt_sc not in valid_scopes(tp):
            return None
        if sp.get("domain") != tp.get("domain") and "mixed" not in (sp.get("domain"), tp.get("domain")):
            return None
        if concept_scope(sp, src_sc) != concept_scope(tp, tgt_sc):
            return None
        if task_kind_class(sp, src_sc) != task_kind_class(tp, tgt_sc):
            return None
        tier = str(proto_edge["tier"])
        if tier in ("equivalent", "variant"):
            fwd1, _ = is_forward_cross_grade(sp, tp, src_sc, tgt_sc)
            fwd2, _ = is_forward_cross_grade(tp, sp, tgt_sc, src_sc)
            if fwd1 or fwd2:
                return None
            sb, tb = ch_bucket(sp), ch_bucket(tp)
            if ("16" in sb and "17" not in sb and "17" in tb and "16" not in tb) or (
                "17" in sb and "16" not in sb and "16" in tb and "17" not in tb
            ):
                return None
            if (len(sp.get("parts") or []) > 1 and src_sc == "整题" and len(tp.get("parts") or []) == 1) or (
                len(tp.get("parts") or []) > 1 and tgt_sc == "整题" and len(sp.get("parts") or []) == 1
            ):
                return None

        k = (src_k, src_sc, tgt_k, tgt_sc)
        if k in seen_inherited_k:
            return None
        seen_inherited_k.add(k)
        return {
            "source_key": src_k,
            "source_scope": src_sc,
            "target_key": tgt_k,
            "target_scope": tgt_sc,
            "tier": tier,
            "directed": False,
            "origin": "cluster_inherit",
            "inferred_from": f"{inferred_tag}:{med_key}",
            "reason_zh": proto_edge["reason_zh"],
            "diff_zh": f"本题：经同型等价簇原型({med_key})继承判定；候选题：与原型属已核验等价同型题。",
            "source_digest": sdoc["content_digest"],
            "source_asset_hashes": dict(sdoc["asset_hashes"]),
            "target_digest": tdoc["content_digest"],
            "target_asset_hashes": dict(tdoc["asset_hashes"]),
            "judged_at": judged_at,
            "provenance": f"{provenance} [{inferred_tag}:{med_key}]",
        }

    # Group deferred items by (source_key, cluster_id) for clean per-cluster spot-check budgeting.
    # Track canonical unordered pairs across ALL rescue & spot-check outputs so duplicates can never be emitted
    # (order-independent: if the same unordered pair arrives from multiple buckets, retain the higher-scoring item).
    proto_seen_pairs: set[tuple[str, str]] = {
        tuple(sorted((e["source_key"], e["target_key"]))) for e in judged_prototype_edges
    }
    followup_loc_by_pair: dict[tuple[str, str], tuple[list[dict[str, Any]], int]] = {}

    def _append_unique_followup(bucket: list[dict[str, Any]], item: dict[str, Any]) -> None:
        pair_k = tuple(sorted((item["source_key"], item["target_key"])))
        if pair_k in proto_seen_pairs:
            return
        if pair_k in followup_loc_by_pair:
            prev_bucket, prev_idx = followup_loc_by_pair[pair_k]
            if float(item.get("score") or 0.0) > float(prev_bucket[prev_idx].get("score") or 0.0):
                prev_bucket[prev_idx] = item
            return
        followup_loc_by_pair[pair_k] = (bucket, len(bucket))
        bucket.append(item)

    deferred_by_src_cluster: dict[tuple[str, str], list[dict[str, Any]]] = {}
    for item in v3_plan.get("auto_inherit_deferred") or []:
        cid = str(item.get("cluster_id") or "")
        if cid:
            deferred_by_src_cluster.setdefault((item["source_key"], cid), []).append(item)

    for (src_k, cid), items in sorted(deferred_by_src_cluster.items()):
        # Collapse duplicate unordered pairs within the same (src_k, cid) bucket, keeping highest score.
        best_by_pair: dict[tuple[str, str], dict[str, Any]] = {}
        for it in items:
            pk = tuple(sorted((it["source_key"], it["target_key"])))
            prev_it = best_by_pair.get(pk)
            if prev_it is None or float(it.get("score") or 0.0) > float(prev_it.get("score") or 0.0):
                best_by_pair[pk] = it
        items = list(best_by_pair.values())

        clu_info = clusters.get(cid)
        if not clu_info:
            for it in items:
                _append_unique_followup(rescue_judge_items, it)
            continue
        med_key, med_sc = clu_info["medoid"][0], clu_info["medoid"][1]
        proto_edge = proto_by_pair.get((src_k, med_key)) or proto_by_pair.get((med_key, src_k))
        if proto_edge is None:
            # Medoid wasn't judged (e.g. skipped/missing) -> rescue ALL deferred members so zero pairs are silently dropped.
            for it in sorted(items, key=lambda x: -float(x.get("score") or 0.0)):
                _append_unique_followup(rescue_judge_items, {**it, "rescue_reason": "missing_prototype_edge"})
            continue

        tier = str(proto_edge["tier"])
        src_sc = proto_edge["source_scope"] if proto_edge["source_key"] == src_k else proto_edge["target_scope"]

        if tier == "reject":
            for it in items:
                if float(it.get("score") or 0.0) >= rescue_score_threshold:
                    _append_unique_followup(rescue_judge_items, {**it, "rescue_reason": "high_score_override_reject_cluster"})
                else:
                    pruned_items.append({**it, "pruned_by_medoid": med_key})
            continue

        if tier == "equivalent":
            for it in items:
                inh = _safe_inherit_edge(
                    src_k=src_k,
                    src_sc=src_sc,
                    tgt_k=it["target_key"],
                    tgt_sc=it["target_scope"],
                    med_key=med_key,
                    proto_edge=proto_edge,
                    inferred_tag="cluster_equivalent_join",
                )
                if inh is not None:
                    inherited_edges.append(inh)
            continue

        if tier == "variant":
            # Spot-check at most max_variant_spot_checks divergent members (lowest score or different curriculum_nodes);
            # inherit tightly aligned members.
            med_nodes = set((profiles_by_key.get(med_key) or {}).get("curriculum_nodes") or [])
            scored_div = sorted(
                items,
                key=lambda x: (
                    0 if set((profiles_by_key.get(x["target_key"]) or {}).get("curriculum_nodes") or []) != med_nodes else 1,
                    float(x.get("score") or 0.0),
                ),
            )
            spot_budget = max_variant_spot_checks
            for it in scored_div:
                it_nodes = set((profiles_by_key.get(it["target_key"]) or {}).get("curriculum_nodes") or [])
                divergent = (it_nodes != med_nodes) or (float(it.get("score") or 0.0) < 0.65)
                if divergent and spot_budget > 0:
                    _append_unique_followup(spot_check_items, {**it, "spot_check_reason": "divergent_variant_cluster_member"})
                    spot_budget -= 1
                else:
                    inh = _safe_inherit_edge(
                        src_k=src_k,
                        src_sc=src_sc,
                        tgt_k=it["target_key"],
                        tgt_sc=it["target_scope"],
                        med_key=med_key,
                        proto_edge=proto_edge,
                        inferred_tag="cluster_variant_inherit",
                    )
                    if inh is not None:
                        inherited_edges.append(inh)
            continue

        # tier == "related": never auto-promote; prune low-score members, leave high-score for rescue.
        for it in items:
            if float(it.get("score") or 0.0) >= rescue_score_threshold:
                _append_unique_followup(rescue_judge_items, {**it, "rescue_reason": "high_score_override_related_cluster"})
            else:
                pruned_items.append({**it, "pruned_by_medoid": med_key})

    # Expand dense mutual-(eq+var) cluster deferred satellites:
    # - Keep ALL `equivalent` and `variant` medoid satellites (never auto-inherit across plain eq+var dense clusters).
    # - Prune `reject` medoid satellites unless `sat_score >= rep_score + delta`.
    # - Prune `related` medoid satellites unless `sat_score >= rep_score + delta` OR
    #   (`sat_rank_in_cluster == 1` and `sat_score >= dense_related_top1_min_score`).
    raw_dense_deferred = list(v3_plan.get("dense_deferred") or [])
    computed_sat_ranks: dict[tuple[str, str, str], int] = {}
    dense_by_group: dict[tuple[str, str], list[dict[str, Any]]] = defaultdict(list)
    for it in raw_dense_deferred:
        nk_g = str(it.get("dense_new_key") or it["source_key"])
        dcid_g = str(it.get("dense_cluster_id") or it.get("dense_rep_key") or "")
        dense_by_group[(nk_g, dcid_g)].append(it)
    for (nk_g, dcid_g), grp_its in dense_by_group.items():
        grp_sorted = sorted(
            grp_its,
            key=lambda x: (-float(x.get("score") or 0.0), str(x.get("target_key") or "")),
        )
        for r_idx, x in enumerate(grp_sorted, 1):
            computed_sat_ranks[(nk_g, dcid_g, str(x.get("target_key") or ""))] = r_idx

    dense_pruned_count = 0
    dense_related_pruned_count = 0
    for it in raw_dense_deferred:
        pair_k = tuple(sorted((it["source_key"], it["target_key"])))
        if pair_k in proto_seen_pairs or pair_k in followup_loc_by_pair:
            continue
        nk = str(it.get("dense_new_key") or it["source_key"])
        dcid = str(it.get("dense_cluster_id") or it.get("dense_rep_key") or "")
        rep_key = str(it.get("dense_rep_key") or "")
        rep_score = float(it.get("dense_rep_score") or 0.0)
        sat_score = float(it.get("score") or 0.0)
        delta = float(it.get("dense_reject_rescue_delta") or 0.12)
        sat_rank = int(it.get("dense_sat_rank") or 0) or computed_sat_ranks.get((nk, dcid, str(it.get("target_key") or "")), 999)
        rep_edge = (proto_by_pair.get((nk, rep_key)) or proto_by_pair.get((rep_key, nk))) if rep_key else None
        rep_tier = str(rep_edge.get("tier") or "") if rep_edge is not None else ""
        if rep_tier == "reject":
            if sat_score >= rep_score + delta:
                _append_unique_followup(rescue_judge_items, {**it, "rescue_reason": "dense_cluster_high_score_override"})
            else:
                dense_pruned_count += 1
                pruned_items.append({**it, "pruned_by_dense_medoid": rep_key, "prune_reason": "dense_medoid_reject"})
        elif rep_tier == "related":
            if sat_score >= rep_score + delta or (sat_rank == 1 and sat_score >= dense_related_top1_min_score):
                _append_unique_followup(rescue_judge_items, {**it, "rescue_reason": "dense_cluster_related_override"})
            else:
                dense_pruned_count += 1
                dense_related_pruned_count += 1
                pruned_items.append({**it, "pruned_by_dense_medoid": rep_key, "prune_reason": "dense_medoid_related"})
        else:
            _append_unique_followup(
                spot_check_items,
                {
                    **it,
                    "spot_check_reason": (
                        f"dense_cluster_non_reject_satellite:{rep_tier}"
                        if rep_edge is not None
                        else "dense_cluster_missing_rep"
                    ),
                },
            )

    return {
        "inherited_edges": inherited_edges,
        "pruned_items": pruned_items,
        "rescue_judge_items": rescue_judge_items,
        "spot_check_items": spot_check_items,
        "counts": {
            "inherited": len(inherited_edges),
            "pruned": len(pruned_items),
            "dense_pruned": dense_pruned_count,
            "dense_related_pruned": dense_related_pruned_count,
            "rescue": len(rescue_judge_items),
            "spot_check": len(spot_check_items),
        },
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

    edge_ver = (
        2
        if any(("directed" in e or "origin" in e or "inferred_from" in e) for e in sorted_entries)
        else 1
    )
    write(full_path, payload(sorted_entries, edges=True, version=edge_ver))
    write(internal_path, payload(internal_entries, edges=True, version=edge_ver))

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
