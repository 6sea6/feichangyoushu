"""Deterministic edge quality, 6-volume curriculum policy, and graph-integrity linter."""
from __future__ import annotations

from collections import Counter, defaultdict
import re
from common import *

BOILERPLATE_DIFF_RE = re.compile(
    r"^(?:两题)?(?:解题结构复杂度与方法不同|目标与核心方法均不同|模型与方法不同|知识点不同|题型与解法不同)[。.]?$"
)
BOILERPLATE_REASON_RE = re.compile(
    r"^(?:"
    r"已核对题面、批准图与解析，当前题对没有足够一致的核心构造或任务，暂不配练"
    r"|当前题对没有足够一致的核心构造或任务，暂不配练"
    r"|两题(?:核心方法|解题结构|考查目标|知识点)(?:与|和)?(?:任务|方法|构造)?不同，暂不配练"
    r"|题目类型或知识点不同，暂不配练"
    r"|两题无直接配练关系"
    r")[。.]?$"
)

VOLUME_ORDER: dict[str, int] = {"7a": 1, "7b": 2, "8a": 3, "8b": 4, "9a": 5, "9b": 6}
_NODE_VOL_RE = re.compile(r"^pep:(7a|7b|8a|8b|9a|9b):")
_NODE_CH_RE = re.compile(r":(?:ch)?([1-9]|[12][0-9]|3[0-4])(?:\b|\.)")

STRICT_CONCEPT_GOALS = frozenset({"definition", "recall_properties"})
RECOGNIZE_GOALS = frozenset({"recognize", "judge_true_false"})
CONCEPT_OR_RECOGNIZE_GOALS = STRICT_CONCEPT_GOALS | RECOGNIZE_GOALS
HEAVY_OPERATIONAL_GOALS = frozenset({"prove", "construct", "model"})
GOAL_ALIASES: dict[str, str] = {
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


def normalize_goal_v3(goal: str | None) -> str:
    g = str(goal or "").strip()
    return GOAL_ALIASES.get(g, g)


def scope_parts(profile: dict, scope: str) -> list[dict]:
    parts = profile.get("parts") or []
    selected = [p for p in parts if p["scope"] == scope]
    if not selected:
        selected = [p for p in parts if scope == "整题" or p["scope"].startswith(scope + "·")]
    if not selected:
        raise ValueError(f"Cannot resolve {profile.get('source_key')} scope={scope!r}")
    return selected


def concept_scope(profile: dict, scope: str) -> bool:
    """Return True when the bound scope is strictly a concept/property-recall task."""
    selected = scope_parts(profile, scope)
    return all(
        (normalize_goal_v3(p.get("goal")) in STRICT_CONCEPT_GOALS)
        or (p.get("task_kind") == "concept" and normalize_goal_v3(p.get("goal")) in STRICT_CONCEPT_GOALS)
        for p in selected
    )


def task_kind_class(profile: dict, scope: str) -> str:
    """Classify bound scope task family: concept | recognize | mixed_concept_operational | operational."""
    selected = scope_parts(profile, scope)
    norm_goals = [normalize_goal_v3(p.get("goal")) for p in selected]
    is_concept = [g in STRICT_CONCEPT_GOALS for g in norm_goals]
    if all(is_concept):
        return "concept"
    if any(is_concept):
        return "mixed_concept_operational"
    is_recognize = [g in RECOGNIZE_GOALS for g in norm_goals]
    if all(is_recognize):
        return "recognize"
    if any(is_recognize):
        return "mixed_recognize_operational"
    return "operational"


def valid_scopes(profile: dict) -> set[str]:
    scopes = {"整题"}
    for p in profile.get("parts") or []:
        scopes.add(p["scope"])
        if "·" in p["scope"]:
            scopes.add(p["scope"].split("·")[0])
    return scopes


def profile_volumes(profile: dict, scope: str | None = None) -> set[str]:
    nodes: list[str] = []
    if scope is not None:
        try:
            for p in scope_parts(profile, scope):
                pnodes = p.get("part_curriculum_nodes") or []
                if pnodes:
                    nodes.extend(str(n) for n in pnodes)
        except ValueError:
            pass
    if not nodes:
        nodes = [str(n) for n in (profile.get("curriculum_nodes") or [])]
    out: set[str] = set()
    for n in nodes:
        m = _NODE_VOL_RE.match(n)
        if m:
            out.add(m.group(1))
    return out


def is_8a_only(profile: dict) -> bool:
    nodes = profile.get("curriculum_nodes") or []
    return bool(nodes) and all(str(n).startswith(("pep:8a:", "pep:7a:", "pep:7b:")) for n in nodes) and any(
        str(n).startswith("pep:8a:") for n in nodes
    )


def has_8b_theorem_node(profile: dict) -> bool:
    nodes = profile.get("curriculum_nodes") or []
    return any(
        str(n).startswith(("pep:8b:19", "pep:8b:20", "pep:8b:21", "pep:8b:ch19", "pep:8b:ch20", "pep:8b:ch21"))
        for n in nodes
    )


def is_forward_cross_grade(
    src_profile: dict,
    tgt_profile: dict,
    src_scope: str | None = None,
    tgt_scope: str | None = None,
) -> tuple[bool, str]:
    """Detect forward cross-volume dependency across all 6 PEP volumes (7a < 7b < 8a < 8b < 9a < 9b)."""
    sv = profile_volumes(src_profile, src_scope)
    tv = profile_volumes(tgt_profile, tgt_scope)
    if not sv or not tv:
        return False, ""
    s_max = max(sv, key=lambda v: VOLUME_ORDER[v])
    t_max = max(tv, key=lambda v: VOLUME_ORDER[v])
    if VOLUME_ORDER[s_max] < VOLUME_ORDER[t_max]:
        return True, f"{s_max}->{t_max}"
    return False, ""


def ch_bucket(profile: dict) -> set[str]:
    """Extract all PEP chapter numbers (1..34 across all 6 volumes) from curriculum_nodes."""
    out: set[str] = set()
    for n in profile.get("curriculum_nodes") or []:
        m = _NODE_CH_RE.search(str(n))
        if m:
            out.add(m.group(1))
    return out


def _part_node(key: str, scope: str) -> tuple[str, str]:
    return (key, scope)


def check_graph_transitivity(
    entries: list[dict],
    prior_edges: list[dict] | None = None,
) -> list[dict]:
    """Detect direct part-level transitivity contradictions:
    - A == B (equivalent) and B == C (equivalent), yet A -> C is reject/related.
    - A == B (equivalent) and B -> C (variant), yet A -> C is reject.
    """
    all_edges = [*(prior_edges or []), *entries]
    eq_adj: dict[tuple[str, str], set[tuple[str, str]]] = defaultdict(set)
    pos_adj: dict[tuple[str, str], dict[tuple[str, str], str]] = defaultdict(dict)
    edge_tier: dict[tuple[tuple[str, str], tuple[str, str]], str] = {}
    new_pairs = {
        (_part_node(e["source_key"], e["source_scope"]), _part_node(e["target_key"], e["target_scope"]))
        for e in entries
    }

    for e in all_edges:
        u = _part_node(e["source_key"], e["source_scope"])
        v = _part_node(e["target_key"], e["target_scope"])
        tier = e["tier"]
        edge_tier[(u, v)] = tier
        if tier == "equivalent":
            eq_adj[u].add(v)
            eq_adj[v].add(u)
            pos_adj[u][v] = "equivalent"
            pos_adj[v][u] = "equivalent"
        elif tier == "variant":
            pos_adj[u][v] = "variant"

    contradictions: list[dict] = []
    seen_triples: set[tuple] = set()
    for u, eq_nbrs in eq_adj.items():
        for b in eq_nbrs:
            for c, bc_tier in pos_adj.get(b, {}).items():
                if c == u or c[0] == u[0]:
                    continue
                ac_tier = edge_tier.get((u, c))
                if ac_tier is None:
                    continue
                # Report only when at least one leg involves the newly checked entries.
                if (u, c) not in new_pairs and (u, b) not in new_pairs and (b, c) not in new_pairs:
                    continue
                is_bad = (ac_tier == "reject") or (bc_tier == "equivalent" and ac_tier == "related")
                if not is_bad:
                    continue
                sig = (u, b, c, bc_tier, ac_tier)
                if sig in seen_triples:
                    continue
                seen_triples.add(sig)
                contradictions.append(
                    {
                        "code": "transitivity_contradiction",
                        "edge": [u[0], u[1], c[0], c[1]],
                        "bridge": [b[0], b[1]],
                        "bridge_tier": bc_tier,
                        "actual_tier": ac_tier,
                    }
                )
    return contradictions


def lint_entries(
    entries: list[dict],
    profiles: dict[str, dict],
    prior_edges: list[dict] | None = None,
    *,
    strict_v3: bool = False,
) -> dict:
    errors: list[dict] = []
    warnings: list[dict] = []
    repair_triggers: list[dict] = []
    seen: set[tuple[str, str, str, str]] = set()
    by_pair: dict[tuple[str, str], list[dict]] = {}

    for _idx, e in enumerate(entries):
        sk, ss, tk, ts = e["source_key"], e["source_scope"], e["target_key"], e["target_scope"]
        tier = e["tier"]
        k = (sk, ss, tk, ts)
        if sk == tk:
            errors.append({"code": "self_loop", "edge": k})
        if k in seen:
            errors.append({"code": "duplicate_key", "edge": k})
        seen.add(k)
        by_pair.setdefault((sk, tk), []).append(e)

        sp = profiles.get(sk)
        tp = profiles.get(tk)
        if not sp or not tp:
            errors.append({"code": "missing_profile", "edge": k})
            continue

        if ss not in valid_scopes(sp):
            errors.append({"code": "invalid_source_scope", "edge": k, "allowed": sorted(valid_scopes(sp))})
        if ts not in valid_scopes(tp):
            errors.append({"code": "invalid_target_scope", "edge": k, "allowed": sorted(valid_scopes(tp))})

        if tier in ("equivalent", "variant"):
            if sp.get("status", "usable") != "usable" or tp.get("status", "usable") != "usable":
                errors.append({"code": "default_edge_needs_review", "edge": k, "statuses": [sp.get("status"), tp.get("status")]})
            s_dom, t_dom = sp.get("domain"), tp.get("domain")
            if s_dom != t_dom and "mixed" not in (s_dom, t_dom):
                errors.append({"code": "cross_domain_default", "edge": k, "domains": [s_dom, t_dom]})
            elif not strict_v3 and s_dom != t_dom:
                errors.append({"code": "cross_domain_default", "edge": k, "domains": [s_dom, t_dom]})

            s_cls = task_kind_class(sp, ss)
            t_cls = task_kind_class(tp, ts)
            if concept_scope(sp, ss) != concept_scope(tp, ts) or (
                "mixed_concept_operational" in (s_cls, t_cls) and s_cls != t_cls
            ):
                errors.append({"code": "concept_firewall", "edge": k, "classes": [s_cls, t_cls]})
            elif (s_cls == "recognize" and t_cls == "operational") or (t_cls == "recognize" and s_cls == "operational"):
                item = {"code": "task_kind_firewall", "edge": k, "classes": [s_cls, t_cls], "tier": tier}
                if strict_v3:
                    errors.append(item)
                    repair_triggers.append(item)
                else:
                    warnings.append(item)

            # 6-volume forward cross-grade firewall (preserves exact 8a->8b code for compat).
            if is_8a_only(sp) and has_8b_theorem_node(tp):
                item = {"code": "cross_grade_8a_to_8b_default", "edge": k, "tier": tier, "target_nodes": tp.get("curriculum_nodes") or []}
                if strict_v3:
                    errors.append(item)
                    repair_triggers.append(item)
                else:
                    warnings.append(item)
            else:
                fwd_cg, cg_span = is_forward_cross_grade(sp, tp, ss, ts)
                if fwd_cg:
                    item = {"code": "cross_grade_forward_default", "edge": k, "tier": tier, "span": cg_span}
                    if strict_v3:
                        errors.append(item)
                        repair_triggers.append(item)
                    else:
                        warnings.append(item)
                elif (strict_v3 or e.get("directed") is False) and not e.get("directed", False):
                    # V3_CONTRACT Section 2.2.3: downward cross-grade (e.g. 8b -> 8a) MUST set directed=True,
                    # otherwise symmetric read-time lookup would leak 8a -> 8b!
                    rev_cg, rev_span = is_forward_cross_grade(tp, sp, ts, ss)
                    if rev_cg:
                        item = {"code": "undirected_cross_grade_leak", "edge": k, "tier": tier, "reverse_span": rev_span}
                        if strict_v3:
                            errors.append(item)
                            repair_triggers.append(item)
                        else:
                            warnings.append(item)

            sb, tb = ch_bucket(sp), ch_bucket(tp)
            if ("16" in sb and "17" not in sb and "17" in tb and "16" not in tb) or (
                "17" in sb and "16" not in sb and "16" in tb and "17" not in tb
            ):
                item = {"code": "ch16_ch17_reverse_default", "edge": k, "tier": tier}
                if strict_v3:
                    errors.append(item)
                    repair_triggers.append(item)
                else:
                    warnings.append(item)

            s_multi = len(sp.get("parts") or []) > 1
            t_multi = len(tp.get("parts") or []) > 1
            if (s_multi and ss == "整题" and not t_multi) or (t_multi and ts == "整题" and not s_multi):
                item = {"code": "asymmetric_multipart_whole_default", "edge": k, "tier": tier}
                if strict_v3:
                    errors.append(item)
                    repair_triggers.append(item)
                else:
                    warnings.append(item)

        rz = (e.get("reason_zh") or "").strip()
        dz = (e.get("diff_zh") or "").strip()
        if not (15 <= len(rz) <= 80):
            warnings.append({"code": "reason_len", "edge": k, "len": len(rz), "reason_zh": rz})
        if BOILERPLATE_REASON_RE.match(rz):
            item = {"code": "boilerplate_reject_reason", "edge": k, "tier": tier, "reason_zh": rz}
            if strict_v3:
                errors.append(item)
                repair_triggers.append(item)
            else:
                warnings.append(item)
        if len(dz) < 12 or BOILERPLATE_DIFF_RE.match(dz):
            warnings.append({"code": "weak_diff_zh", "edge": k, "diff_zh": dz})

    # Mutual consistency within batch (honoring explicit directed=True flag).
    mutual_checked = 0
    for (sk, tk), fwd_list in by_pair.items():
        if sk < tk and (tk, sk) in by_pair:
            rev_list = by_pair[(tk, sk)]
            mutual_checked += 1
            if len(fwd_list) == 1 and len(rev_list) == 1:
                f, r = fwd_list[0], rev_list[0]
                if f.get("directed") or r.get("directed"):
                    continue
                if f["tier"] != r["tier"] or (f["source_scope"], f["target_scope"]) != (r["target_scope"], r["source_scope"]):
                    item = {
                        "code": "mutual_mismatch",
                        "pair": [sk, tk],
                        "fwd": [f["tier"], f["source_scope"], f["target_scope"]],
                        "rev": [r["tier"], r["source_scope"], r["target_scope"]],
                    }
                    if strict_v3:
                        errors.append(item)
                        repair_triggers.append(item)
                    else:
                        warnings.append(item)

    # Mutual consistency against prior finalized edges
    if prior_edges:
        prior_map: dict[tuple[str, str], list[dict]] = {}
        for pe in prior_edges:
            prior_map.setdefault((pe["source_key"], pe["target_key"]), []).append(pe)
        for (sk, tk), fwd_list in by_pair.items():
            if (tk, sk) in prior_map and len(fwd_list) == 1 and len(prior_map[(tk, sk)]) == 1:
                f, r = fwd_list[0], prior_map[(tk, sk)][0]
                if f.get("directed") or r.get("directed"):
                    continue
                if f["tier"] != r["tier"]:
                    item = {
                        "code": "prior_reverse_tier_diff",
                        "pair": [sk, tk],
                        "new_tier": f["tier"],
                        "prior_reverse_tier": r["tier"],
                    }
                    if strict_v3:
                        repair_triggers.append(item)
                    warnings.append(item)

    # Part-level transitivity check
    trans_issues = check_graph_transitivity(entries, prior_edges=prior_edges)
    for ti in trans_issues:
        if strict_v3:
            errors.append(ti)
            repair_triggers.append(ti)
        else:
            warnings.append(ti)

    return {
        "entries": len(entries),
        "tiers": dict(Counter(e["tier"] for e in entries)),
        "mutual_pairs": mutual_checked,
        "error_count": len(errors),
        "warning_count": len(warnings),
        "error_types": dict(Counter(x["code"] for x in errors)),
        "warning_types": dict(Counter(x["code"] for x in warnings)),
        "errors": errors,
        "warnings": warnings,
        "repair_triggers": repair_triggers,
    }


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--wave", choices=WAVES)
    ap.add_argument("--sidecar", type=Path)
    ap.add_argument("--profiles", type=Path)
    ap.add_argument("--out", type=Path)
    ap.add_argument("--strict-v3", action="store_true")
    args = ap.parse_args()

    if args.wave:
        w = wave(args.wave)
        sc_path = args.profiles or (w / "pending_sidecar.json" if (w / "pending_sidecar.json").exists() else MERGED / "v2_merged_sidecar.json")
        profiles = {e["source_key"]: e for e in read(sc_path)["entries"]}
        if args.sidecar:
            entries = read(args.sidecar)["entries"]
        elif (w / "edges.json").exists():
            entries = read(w / "edges.json")["entries"]
        else:
            entries = [e for f in read(w / "edges/shards_index.json") for e in read(w / "edges/outputs" / f)["entries"]]
        prior = read(MERGED / "v2_merged_edges.json")["entries"]
        wave_keys = {e["source_key"] for e in entries}
        prior = [e for e in prior if e["source_key"] not in wave_keys]
    else:
        assert args.sidecar, "Pass --wave or --sidecar"
        sc_path = args.profiles or (MERGED / "v2_merged_sidecar.json")
        profiles = {e["source_key"]: e for e in read(sc_path)["entries"]}
        entries = read(args.sidecar)["entries"]
        prior = None

    rep = lint_entries(entries, profiles, prior, strict_v3=args.strict_v3)
    if args.out:
        write(args.out, rep)
    print(
        json.dumps(
            {k: rep[k] for k in ("entries", "tiers", "mutual_pairs", "error_count", "warning_count", "error_types", "warning_types")},
            ensure_ascii=False,
        )
    )
    if rep["error_count"]:
        raise SystemExit(2)


if __name__ == "__main__":
    main()
