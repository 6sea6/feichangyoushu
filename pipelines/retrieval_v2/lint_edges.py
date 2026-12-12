"""Deterministic edge quality & firewall linter for shards, waves, or merged edge files."""
from __future__ import annotations

import re
from collections import Counter
from common import *

BOILERPLATE_DIFF_RE = re.compile(
    r"^(?:两题)?(?:解题结构复杂度与方法不同|目标与核心方法均不同|模型与方法不同|知识点不同|题型与解法不同)[。.]?$"
)


def concept_scope(profile: dict, scope: str) -> bool:
    parts = profile["parts"]
    selected = [p for p in parts if p["scope"] == scope]
    if not selected:
        selected = [p for p in parts if scope == "整题" or p["scope"].startswith(scope + "·")]
    if not selected:
        raise ValueError(f"Cannot resolve {profile['source_key']} scope={scope!r}")
    return all(p["goal"] in ("definition", "recall_properties") for p in selected)


def valid_scopes(profile: dict) -> set[str]:
    scopes = {"整题"}
    for p in profile["parts"]:
        scopes.add(p["scope"])
        if "·" in p["scope"]:
            scopes.add(p["scope"].split("·")[0])
    return scopes


def is_8a_only(profile: dict) -> bool:
    nodes = profile.get("curriculum_nodes") or []
    return bool(nodes) and all(n.startswith(("pep:8a:", "pep:7a:", "pep:7b:")) for n in nodes) and any(
        n.startswith("pep:8a:") for n in nodes
    )


def has_8b_theorem_node(profile: dict) -> bool:
    nodes = profile.get("curriculum_nodes") or []
    return any(n.startswith(("pep:8b:19", "pep:8b:20", "pep:8b:21", "pep:8b:ch19", "pep:8b:ch20", "pep:8b:ch21")) for n in nodes)


def ch_bucket(profile: dict) -> set[str]:
    out = set()
    for n in profile.get("curriculum_nodes") or []:
        m = re.search(r":(?:ch)?(1[3-9]|2[0-4])\b", n)
        if m:
            out.add(m.group(1))
    return out


def lint_entries(entries: list[dict], profiles: dict[str, dict], prior_edges: list[dict] | None = None) -> dict:
    errors: list[dict] = []
    warnings: list[dict] = []
    seen: set[tuple[str, str, str, str]] = set()
    by_pair: dict[tuple[str, str], list[dict]] = {}

    for idx, e in enumerate(entries):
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
            if sp["status"] != "usable" or tp["status"] != "usable":
                errors.append({"code": "default_edge_needs_review", "edge": k, "statuses": [sp["status"], tp["status"]]})
            if sp["domain"] != tp["domain"]:
                errors.append({"code": "cross_domain_default", "edge": k, "domains": [sp["domain"], tp["domain"]]})
            if concept_scope(sp, ss) != concept_scope(tp, ts):
                errors.append({"code": "concept_firewall", "edge": k})
            if is_8a_only(sp) and has_8b_theorem_node(tp):
                warnings.append({"code": "cross_grade_8a_to_8b_default", "edge": k, "tier": tier, "target_nodes": tp["curriculum_nodes"]})
            sb, tb = ch_bucket(sp), ch_bucket(tp)
            if ("16" in sb and "17" not in sb and "17" in tb and "16" not in tb) or (
                "17" in sb and "16" not in sb and "16" in tb and "17" not in tb
            ):
                warnings.append({"code": "ch16_ch17_reverse_default", "edge": k, "tier": tier})
            s_multi = len(sp["parts"]) > 1
            t_multi = len(tp["parts"]) > 1
            if (s_multi and ss == "整题" and not t_multi) or (t_multi and ts == "整题" and not s_multi):
                warnings.append({"code": "asymmetric_multipart_whole_default", "edge": k, "tier": tier})

        rz = (e.get("reason_zh") or "").strip()
        dz = (e.get("diff_zh") or "").strip()
        if not (15 <= len(rz) <= 80):
            warnings.append({"code": "reason_len", "edge": k, "len": len(rz), "reason_zh": rz})
        if len(dz) < 12 or BOILERPLATE_DIFF_RE.match(dz):
            warnings.append({"code": "weak_diff_zh", "edge": k, "diff_zh": dz})

    # Mutual consistency within batch
    mutual_checked = 0
    for (sk, tk), fwd_list in by_pair.items():
        if sk < tk and (tk, sk) in by_pair:
            rev_list = by_pair[(tk, sk)]
            mutual_checked += 1
            if len(fwd_list) == 1 and len(rev_list) == 1:
                f, r = fwd_list[0], rev_list[0]
                if f["tier"] != r["tier"] or (f["source_scope"], f["target_scope"]) != (r["target_scope"], r["source_scope"]):
                    warnings.append({
                        "code": "mutual_mismatch",
                        "pair": [sk, tk],
                        "fwd": [f["tier"], f["source_scope"], f["target_scope"]],
                        "rev": [r["tier"], r["source_scope"], r["target_scope"]],
                    })

    # Mutual consistency against prior finalized edges
    if prior_edges:
        prior_map: dict[tuple[str, str], list[dict]] = {}
        for pe in prior_edges:
            prior_map.setdefault((pe["source_key"], pe["target_key"]), []).append(pe)
        for (sk, tk), fwd_list in by_pair.items():
            if (tk, sk) in prior_map and len(fwd_list) == 1 and len(prior_map[(tk, sk)]) == 1:
                f, r = fwd_list[0], prior_map[(tk, sk)][0]
                if f["tier"] != r["tier"]:
                    warnings.append({
                        "code": "prior_reverse_tier_diff",
                        "pair": [sk, tk],
                        "new_tier": f["tier"],
                        "prior_reverse_tier": r["tier"],
                    })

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
    }


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--wave", choices=WAVES)
    ap.add_argument("--sidecar", type=Path)
    ap.add_argument("--profiles", type=Path)
    ap.add_argument("--out", type=Path)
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

    rep = lint_entries(entries, profiles, prior)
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
