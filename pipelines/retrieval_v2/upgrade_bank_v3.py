"""Resumable, checkpointed Retrieval V3 surgical bank upgrade, audit, and held-out benchmark CLI.

Always operates strictly on isolated F:-drive workspace clones under --work-dir; NEVER mutates
--base-data-dir and NEVER writes temporary artifacts to C: drive.

Honors single-account Gemini web lock (D:\\Lab\\1\\.build\\.gemini_web.lock), TransportBlockedError
circuit breaker (exit 10 until --ack-blocked <event_id>), GEMINI_MCP_DRIVE_MODE=always, and
supports both --provider replay (offline deterministic testing) and --provider web (Phase 3 live).

Stages:
  stage-a  Deterministic local upgrade & surgical triage (0 Gemini web calls):
           - Clone base_data_dir -> workspaces/B0 (immutable) + workspaces/W (marked writable)
           - Apply legacy_model_migration.json (120 V3 atomic models, 20 canonical goals,
             34 default_taxonomy_intents, strip edition/volume & unify curriculum_nodes)
           - Re-triage the 88 historical needs_review items (restoring unchanged defective digests
             immediately; queuing changed digests & 0-edge clean items)
           - Purge stale-binding edges & enforce 6-volume + concept/task_kind firewalls
           - Run Rust `preclassify` & `audit-graph` when supported by EXE
           - Emit exact surgical Stage B queues (attribution audit, edge rejudge, stratified blind sample)
  stage-b  Surgical Gemini web judging + verification (replay | web):
           - Execute compact batched classify_audit & symmetric V3 edge jobs via Drive URLs + format_fix
           - Apply verified V3 profiles & V2/V1 edges to W via Rust validate / edges-validate / import
           - Run post-upgrade `audit-graph` and compute blind-audit precision/recall report
  stage-c  Held-out incremental course benchmark:
           - Clone upgraded W -> ws_minus_holdout (removing target course cleanly via SQLite)
           - Run upgraded `run_package_v2.py --v3-mode` importing the held-out course ZIP
           - Report exact AI call reduction & quality vs Dec 18 g8-term1-week16 baseline (37 calls / 40 attempts)
"""
from __future__ import annotations

import argparse
from collections import Counter, defaultdict
from contextlib import closing
import hashlib
import json
import os
from pathlib import Path
import random
import shutil
import sqlite3
import sys
import tempfile
import time
from typing import Any

from common import (
    BINDINGS,
    GEMINI_LOCK,
    digest,
    init_runtime,
    lock,
    native,
    payload,
    read,
    write,
)
from lint_edges import (
    BOILERPLATE_REASON_RE,
    HEAVY_OPERATIONAL_GOALS,
    RECOGNIZE_GOALS,
    ch_bucket,
    check_graph_transitivity,
    concept_scope,
    has_8b_theorem_node,
    is_8a_only,
    is_forward_cross_grade,
    normalize_goal_v3,
    scope_parts,
    task_kind_class,
    valid_scopes,
)
from math_text import html_to_readable
from package_content import (
    RULES_VERSION,
    build_classify_jobs,
    canonical_json_sha256,
    hydrate_and_validate_classification,
    load_models_catalogue,
    load_valid_taxonomy_intents,
    normalize_goal,
    run_preflight_audit,
)
from package_edges import (
    EDGE_RULES_VERSION,
    _edge_bindings_current,
    build_edge_jobs,
    edge_logical_key,
    hydrate_and_validate_edge_output,
    lint_and_firewall_edges,
)
from package_store import (
    CLONE_MARKER_NAME,
    DEFAULT_BASE_DATA_DIR,
    StoreError,
    assert_marked_writable_ws,
    clone_workspace_to_b0_and_w,
    detect_v3_cli_capabilities,
    ensure_clone_projection_current,
    export_edges_map,
    export_questions_chunked,
    import_edges_twice_and_verify,
    import_profiles_twice,
    inspect_db_counts,
    probe_exe_capabilities,
    read_all_questions_and_enrichment,
    read_curriculum_nodes_from_ws,
    resolve_exe,
    run_audit_graph,
    run_preclassify,
    strict_validate_sidecar,
    verify_source_unchanged,
)
import run_package_v2 as rpv
from web_runner import (
    DEFAULT_MODEL,
    MAX_ATTACHMENTS,
    MAX_DRIVE_URL_ATTACHMENTS,
    TransportBlockedError,
    TransportJob,
    TransportUnavailableError,
)

UPGRADE_SCHEMA_VERSION = 1
DEFAULT_MIGRATION_MAP_PATH = Path(r"F:\LAB\AGENT\antigravity\scratch\v3_upgrade\legacy_model_migration.json")
DEFAULT_HISTORICAL_DB_PATH = Path(r"F:\LAB\AGENT\antigravity\backups\pre_import_w15_20261213.sqlite3")
DEFAULT_HOLDOUT_COURSE_ID = "g8-term1-week16"
DEFAULT_HOLDOUT_ZIP_PATH = Path(r"F:\LAB\AGENT\antigravity\scratch\g8_week16\g8-term1-week16.zip")
DEFAULT_TRIAGE_DIR = Path(r"F:\LAB\AGENT\antigravity\scratch\v3_upgrade\triage")
DEC18_WEEK16_BASELINE = {
    "course_id": "g8-term1-week16",
    "questions": 24,
    "calls_total": 37,
    "attempts_total": 40,
    "wall_seconds": 7190,
    "breakdown": {
        "solve": 3,
        "verify_ref": 0,
        "classify": 3,
        "edges_a": 12,
        "edges_b": 19,
        "edges_b_retries": 3,
    },
}


class UpgradeHalt(RuntimeError):
    """Structured halt with explicit CLI exit code."""

    def __init__(self, message: str, *, exit_code: int, state: str | None = None, details: dict[str, Any] | None = None):
        super().__init__(message)
        self.exit_code = exit_code
        self.state = state
        self.details = details or {}


def _manifest_path(work_dir: Path) -> Path:
    return Path(work_dir).resolve() / "upgrade_manifest.json"


def _lock_path(work_dir: Path) -> Path:
    return Path(work_dir).resolve() / ".upgrade_bank_v3.lock"


def _save_manifest(work_dir: Path, manifest: dict[str, Any]) -> None:
    manifest["updated_at"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    write(_manifest_path(work_dir), manifest)


def _new_run_id() -> str:
    ts = time.strftime("%Y%m%dT%H%M%SZ", time.gmtime())
    ent = hashlib.sha256(f"v3|{ts}|{os.getpid()}|{time.monotonic_ns()}".encode("utf-8")).hexdigest()[:8]
    return f"upgrade_v3_{ts}_{ent}"


def _assert_not_c_drive(path: Path, label: str) -> None:
    resolved = Path(path).resolve()
    if resolved.drive.rstrip(":").upper() == "C":
        raise UpgradeHalt(f"{label} must not reside on C: drive: {resolved}", exit_code=2)


# ---------------------------------------------------------------------------
# Deterministic V2 -> V3 Profile Migration Rules
# ---------------------------------------------------------------------------

def _matches_migration_rule(
    rule: dict[str, Any],
    *,
    goal: str,
    summary: str,
    stem_text: str,
    nodes: set[str],
) -> bool:
    if rule.get("match_goals") and goal not in set(rule["match_goals"]):
        return False
    if rule.get("match_any_nodes") and not (nodes & set(rule["match_any_nodes"])):
        return False
    if rule.get("exclude_nodes") and (nodes & set(rule["exclude_nodes"])):
        return False
    if rule.get("exclude_summary") and any(kw in summary for kw in rule["exclude_summary"]):
        return False
    any_sum = rule.get("match_any_summary") or []
    any_stem = rule.get("match_any_stem") or []
    if any_sum and any_stem:
        if not (any(kw in summary for kw in any_sum) or any(kw in stem_text for kw in any_stem)):
            return False
    elif any_sum:
        if not any(kw in summary for kw in any_sum):
            return False
    elif any_stem:
        if not any(kw in stem_text for kw in any_stem):
            return False
    return True


def migrate_part_v2_to_v3(
    part: dict[str, Any],
    *,
    profile_nodes: list[str],
    stem_text: str,
    migration_map: dict[str, Any],
    models: dict[str, dict[str, Any]],
    valid_intents: set[str],
) -> tuple[dict[str, Any], list[str]]:
    """Deterministically migrate one V2 part to canonical V3 model/goal/default_taxonomy_intents."""
    notes: list[str] = []
    old_mid = str(part.get("model_id") or "").strip()
    old_goal = str(part.get("goal") or "").strip()
    goal_map = migration_map.get("goal_normalization") or {}
    new_goal = goal_map.get(old_goal, normalize_goal(old_goal))
    if new_goal != old_goal:
        notes.append(f"goal_norm:{old_goal}->{new_goal}")

    summary = str(part.get("solution_summary") or "").strip()
    nodes_set = set(profile_nodes) | set(part.get("part_curriculum_nodes") or [])

    new_mid = old_mid
    # 1. Direct rename (if any)
    direct_rename = migration_map.get("direct_rename") or {}
    if new_mid in direct_rename:
        new_mid = direct_rename[new_mid]
        notes.append(f"direct_rename:{old_mid}->{new_mid}")

    # 2. Mega-bucket deterministic splits
    splits = migration_map.get("splits") or {}
    if new_mid in splits:
        spec = splits[new_mid]
        matched_target = None
        for rule in spec.get("rules") or []:
            if _matches_migration_rule(rule, goal=new_goal, summary=summary, stem_text=stem_text, nodes=nodes_set):
                matched_target = rule["target"]
                break
        new_mid = matched_target or spec["default_target"]
        notes.append(f"split:{old_mid}->{new_mid}" + (":default" if matched_target is None else ":rule"))

    # 3. Surgical rescue rules
    for r in migration_map.get("surgical_rescue_rules") or []:
        if new_mid in set(r.get("from_models") or []):
            if _matches_migration_rule(r, goal=new_goal, summary=summary, stem_text=stem_text, nodes=nodes_set):
                prev = new_mid
                new_mid = r["target"]
                notes.append(f"rescue:{prev}->{new_mid}")
                break

    # Migrate secondary_models through splits/renames as well, deduping and excluding primary/composite_unassigned.
    new_sec: list[str] = []
    for sm in part.get("secondary_models") or []:
        s_mid = str(sm).strip()
        if s_mid in direct_rename:
            s_mid = direct_rename[s_mid]
        if s_mid in splits:
            spec = splits[s_mid]
            m_tgt = None
            for rule in spec.get("rules") or []:
                if _matches_migration_rule(rule, goal=new_goal, summary=summary, stem_text=stem_text, nodes=nodes_set):
                    m_tgt = rule["target"]
                    break
            s_mid = m_tgt or spec["default_target"]
        if s_mid in models and s_mid != new_mid and s_mid != "composite_unassigned" and s_mid not in new_sec:
            new_sec.append(s_mid)
            if len(new_sec) >= 2:
                break

    m_info = models.get(new_mid)
    if m_info is not None:
        allowed_g = list(m_info.get("allowed_goals") or [])
        if allowed_g and new_goal not in allowed_g and new_goal != "unknown":
            # Keep deterministic flag so Stage B audits disallowed goal mismatches rather than silent guessing.
            notes.append(f"goal_outside_allowed:{new_goal}_not_in_{new_mid}")

    # Auto-enforce default_taxonomy_intents from V3 model seed (fixes 5/63 coverage gap).
    intents = [str(x).strip() for x in (part.get("taxonomy_intents") or []) if str(x).strip() in valid_intents]
    if m_info is not None:
        for dti in m_info.get("default_taxonomy_intents") or []:
            if dti in valid_intents and dti not in intents:
                intents.append(dti)

    out_part: dict[str, Any] = {
        "scope": str(part.get("scope") or "整题"),
        "goal": new_goal,
        "model_id": new_mid,
        "secondary_models": new_sec,
        "solution_summary": summary,
        "anchors": list(part.get("anchors") or []),
        "taxonomy_intents": intents,
        "attribution_source": str(part.get("attribution_source") or "local_rule"),
    }
    if part.get("technique_tags"):
        out_part["technique_tags"] = list(part["technique_tags"])
    if part.get("part_curriculum_nodes"):
        out_part["part_curriculum_nodes"] = list(part["part_curriculum_nodes"])
    return out_part, notes


def read_historical_needs_review(historical_db: Path | None) -> dict[str, dict[str, Any]]:
    """Read historical needs_review records (source_key -> {content_digest, reasons, status}) from backup SQLite."""
    if historical_db is None or not Path(historical_db).is_file():
        return {}
    out: dict[str, dict[str, Any]] = {}
    uri = Path(historical_db).resolve().as_uri() + "?mode=ro&immutable=1"
    with closing(sqlite3.connect(uri, uri=True)) as db:
        db.execute("PRAGMA query_only=ON")
        tables = {r[0] for r in db.execute("SELECT name FROM sqlite_master WHERE type='table'").fetchall()}
        if "retrieval_profiles" not in tables:
            return {}
        for sk, raw in db.execute("SELECT id, payload FROM retrieval_profiles").fetchall():
            obj = json.loads(raw)
            prof = obj.get("profile") or {}
            st = str(obj.get("state") or prof.get("status") or "")
            if st == "needs_review" or prof.get("status") == "needs_review":
                out[sk] = {
                    "source_key": sk,
                    "state": st,
                    "content_digest": str(prof.get("content_digest") or ""),
                    "reasons": list(prof.get("reasons") or []),
                }
    return out


def read_question_curriculum_table(db_path: Path) -> dict[str, list[str]]:
    """Read question_curriculum mappings keyed by source_key for profile-vs-table unification audit."""
    out: dict[str, list[str]] = defaultdict(list)
    uri = Path(db_path).resolve().as_uri() + "?mode=ro"
    with closing(sqlite3.connect(uri, uri=True)) as db:
        db.execute("PRAGMA query_only=ON")
        tables = {r[0] for r in db.execute("SELECT name FROM sqlite_master WHERE type='table'").fetchall()}
        if "question_curriculum" not in tables or "questions" not in tables:
            return {}
        cols = [r[1] for r in db.execute("PRAGMA table_info(question_curriculum)").fetchall()]
        if "question_id" in cols and "node_id" in cols:
            q_map = {int(r[0]): r[1] for r in db.execute("SELECT id, source_key FROM questions").fetchall()}
            for qid, nid in db.execute("SELECT question_id, node_id FROM question_curriculum").fetchall():
                sk = q_map.get(int(qid))
                if sk:
                    out[sk].append(str(nid))
    return {k: sorted(set(v)) for k, v in out.items()}


def _build_stratified_blind_sample(
    *,
    clean_edges: list[dict[str, Any]],
    usable_keys: list[str],
    sample_size: int = 60,
    seed: int = 20261221,
) -> dict[str, Any]:
    """Build deterministic stratified blind-audit sample across edge tiers & usable attributions."""
    rng = random.Random(seed)
    by_tier: dict[str, list[dict[str, Any]]] = defaultdict(list)
    for e in clean_edges:
        by_tier[str(e.get("tier") or "")].append(e)
    for t in by_tier:
        by_tier[t].sort(key=edge_logical_key)

    quotas = {
        "equivalent": min(len(by_tier["equivalent"]), max(1, sample_size // 6)),
        "variant": min(len(by_tier["variant"]), max(1, sample_size // 3)),
        "related": min(len(by_tier["related"]), max(1, sample_size // 4)),
        "reject": min(len(by_tier["reject"]), max(1, sample_size - (sample_size // 6) - (sample_size // 3) - (sample_size // 4))),
    }
    sampled_edges: list[dict[str, Any]] = []
    seen_pairs: set[tuple[str, str]] = set()
    for tier in ("equivalent", "variant", "related", "reject"):
        pool = list(by_tier[tier])
        rng.shuffle(pool)
        picked = 0
        for e in pool:
            if picked >= quotas[tier]:
                break
            pair = tuple(sorted((e["source_key"], e["target_key"])))
            if pair in seen_pairs:
                continue
            seen_pairs.add(pair)
            sampled_edges.append(
                {
                    "source_key": e["source_key"],
                    "source_scope": e["source_scope"],
                    "target_key": e["target_key"],
                    "target_scope": e["target_scope"],
                    "expected_tier": tier,
                    "blind_sample": True,
                }
            )
            picked += 1

    attr_pool = sorted(usable_keys)
    rng.shuffle(attr_pool)
    attr_sample = attr_pool[: min(len(attr_pool), max(10, sample_size // 2))]
    return {
        "seed": seed,
        "edge_sample_count": len(sampled_edges),
        "edge_tier_counts": dict(Counter(x["expected_tier"] for x in sampled_edges)),
        "edge_items": sampled_edges,
        "attribution_sample_keys": attr_sample,
    }


# ---------------------------------------------------------------------------
# Stage A: Deterministic Local Upgrade & Surgical Triage (0 Gemini web calls)
# ---------------------------------------------------------------------------

def cmd_stage_a(
    *,
    work_dir: Path,
    base_data_dir: Path = DEFAULT_BASE_DATA_DIR,
    exe_path: Path | None = None,
    allow_stale_exe: bool = False,
    migration_map_path: Path = DEFAULT_MIGRATION_MAP_PATH,
    historical_db_path: Path | None = DEFAULT_HISTORICAL_DB_PATH,
    triage_dir: Path | None = None,
    triage_priority: str = "p0+p1",
    blind_sample_size: int = 60,
    max_boilerplate_fn_suspects: int = 120,
    apply_local_to_w: bool = True,
) -> dict[str, Any]:
    """Clone DB into B0/W, execute all deterministic V3 upgrades, and emit exact Stage B surgical queues."""
    work_dir = Path(work_dir).resolve()
    _assert_not_c_drive(work_dir, "--work-dir")
    if _manifest_path(work_dir).exists():
        raise UpgradeHalt(f"Upgrade work_dir already initialized: {work_dir}", exit_code=2)

    tmp_dir = init_runtime(work_dir / "tmp")
    stage_a_dir = work_dir / "stage_a"
    stage_a_dir.mkdir(parents=True, exist_ok=True)

    run_id = _new_run_id()
    exe_info = resolve_exe(exe_path, allow_stale_exe=allow_stale_exe)
    exe = Path(exe_info["resolved_path"])
    v3_caps = detect_v3_cli_capabilities(exe)

    migration_map = read(migration_map_path) if Path(migration_map_path).is_file() else {
        "goal_normalization": {},
        "direct_rename": {},
        "splits": {},
        "surgical_rescue_rules": [],
    }
    models = load_models_catalogue()
    valid_intents = load_valid_taxonomy_intents(models)

    with lock(_lock_path(work_dir), legacy_init=False, metadata={"run_id": run_id, "stage": "stage_a"}):
        clone_info = clone_workspace_to_b0_and_w(
            base_data_dir=base_data_dir,
            batch_dir=work_dir,
            tmp_dir=tmp_dir,
            run_id=run_id,
            copy_originals=False,
        )
        source_snap = clone_info["source_snapshot"]
        b0 = Path(clone_info["b0"])
        w = Path(clone_info["w"])

        try:
            ensure_clone_projection_current(ws=w, exe=exe, tmp_dir=tmp_dir, expected_run_id=run_id)
            probe_exe_capabilities(exe=exe, probe_ws=w, mode="edges-only", tmp_dir=tmp_dir)

            # 1. Baseline audit-graph (when EXE supports it) & baseline edges export on pre-mutation W.
            baseline_audit: dict[str, Any] | None = None
            if v3_caps.get("audit_graph"):
                baseline_audit = run_audit_graph(
                    ws=w,
                    dest=stage_a_dir / "baseline_audit_graph.json",
                    exe=exe,
                    tmp_dir=tmp_dir,
                )

            pre_edges_list, pre_edges_by_k = export_edges_map(
                ws=w,
                dest=stage_a_dir / "baseline_edges_e0.json",
                exe=exe,
                tmp_dir=tmp_dir,
            )
            ws_state = read_all_questions_and_enrichment(w)
            curr_info = read_curriculum_nodes_from_ws(w)
            teachable_nodes = set(curr_info.get("teachable_ids") or curr_info["valid_ids"])
            kind_by_id = curr_info.get("kind_by_id") or {}
            qc_table = read_question_curriculum_table(w / "bank.sqlite3")

            # Export all questions via Rust retrieval export to get exact live content_digest/asset_hashes/answer_digest.
            all_qids = sorted(ws_state["questions_by_id"].keys())
            all_exp_doc = export_questions_chunked(
                ws=w,
                ids=all_qids,
                dest=stage_a_dir / "all_exported_questions.json",
                exe=exe,
                tmp_dir=tmp_dir,
            )
            exp_by_key = {e["source_key"]: e for e in all_exp_doc["entries"]}
            exp_by_id = {int(e["id"]): e for e in all_exp_doc["entries"]}

            # 2. Re-triage historical 88 needs_review items (preferring forensic triage_88_needs_review.json if provided).
            hist_nr = read_historical_needs_review(historical_db_path)
            ext_triage_88: dict[str, Any] | None = None
            ext_triage_attr: dict[str, Any] | None = None
            ext_triage_edge: dict[str, Any] | None = None
            if triage_dir is not None:
                tdir = Path(triage_dir)
                if (tdir / "triage_88_needs_review.json").is_file():
                    ext_triage_88 = read(tdir / "triage_88_needs_review.json")
                if (tdir / "triage_attribution_suspects.json").is_file():
                    ext_triage_attr = read(tdir / "triage_attribution_suspects.json")
                if (tdir / "triage_edge_suspects.json").is_file():
                    ext_triage_edge = read(tdir / "triage_edge_suspects.json")

            restored_nr_keys: dict[str, list[str]] = {}
            verify_fix_keys: set[str] = set()
            verify_fix_reasons: dict[str, list[str]] = {}
            usable_zero_edge_keys: set[str] = set()
            incident_edge_counts: Counter[str] = Counter()
            for e in pre_edges_list:
                incident_edge_counts[e["source_key"]] += 1
                incident_edge_counts[e["target_key"]] += 1

            if ext_triage_88 is not None:
                for rec in ext_triage_88.get("restore_needs_review") or []:
                    sk = str(rec.get("source_key") or "")
                    if sk in exp_by_key:
                        restored_nr_keys[sk] = list(rec.get("old_reasons") or ["historical_needs_review_hard_defect"])
                for rec in ext_triage_88.get("verify_fix_via_web") or []:
                    sk = str(rec.get("source_key") or "")
                    if sk in exp_by_key:
                        verify_fix_keys.add(sk)
                        old_rs = [str(r).strip() for r in (rec.get("old_reasons") or []) if str(r).strip()]
                        if old_rs:
                            verify_fix_reasons[sk] = old_rs
                for bucket_k in ("usable_missing_edges", "other_zero_edge_usable"):
                    for rec in ext_triage_88.get(bucket_k) or []:
                        sk = str(rec.get("source_key") or "")
                        if sk in exp_by_key:
                            usable_zero_edge_keys.add(sk)
            else:
                for sk, hrec in sorted(hist_nr.items()):
                    cur_exp = exp_by_key.get(sk)
                    if cur_exp is None:
                        continue
                    if hrec["content_digest"] and cur_exp["content_digest"] == hrec["content_digest"]:
                        restored_nr_keys[sk] = hrec["reasons"] or ["historical_needs_review_unchanged_content"]
                    else:
                        verify_fix_keys.add(sk)
                        old_rs = [str(r).strip() for r in (hrec.get("reasons") or []) if str(r).strip()]
                        if old_rs:
                            verify_fix_reasons[sk] = old_rs
                        if incident_edge_counts[sk] == 0:
                            usable_zero_edge_keys.add(sk)

            # 3. Deterministic V2 -> V3 Profile Migration + curriculum_nodes unification + preflight audit.
            migrated_entries: list[dict[str, Any]] = []
            migrated_profiles_by_key: dict[str, dict[str, Any]] = {}
            attribution_suspects: dict[str, list[str]] = defaultdict(list)
            migration_stats: Counter[str] = Counter()
            qc_diffs: list[dict[str, Any]] = []

            all_preflight_items = [
                {
                    "qid": int(q["id"]),
                    "source_key": sk,
                    "question_type": q.get("question_type") or "",
                    "chapter": q.get("chapter") or "",
                    "lesson": q.get("lesson") or "",
                }
                for sk, q in sorted(ws_state["questions_by_key"].items())
            ]
            preflight_doc = run_preflight_audit(all_preflight_items, exp_by_id)
            write(stage_a_dir / "preflight_audit_full.json", preflight_doc)
            preflight_by_key = {x["source_key"]: x for x in preflight_doc["items"]}

            for sk, q in sorted(ws_state["questions_by_key"].items()):
                exp = exp_by_key[sk]
                stored = ws_state["profiles_by_key"].get(sk)
                draft = ws_state["drafts_by_key"].get(sk)
                if stored is None:
                    attribution_suspects[sk].append("missing_profile")
                    continue
                prof = stored["profile"]
                stem_txt = html_to_readable("\n".join(p.get("html") or "" for p in q.get("pages") or []))
                orig_status = str(stored.get("state") or prof.get("status") or "usable")
                new_status = orig_status
                reasons = list(prof.get("reasons") or [])

                if sk in restored_nr_keys:
                    new_status = "needs_review"
                    for r in restored_nr_keys[sk]:
                        if r not in reasons:
                            reasons.append(r)
                    migration_stats["restored_historical_needs_review"] += 1
                elif sk in verify_fix_keys:
                    attribution_suspects[sk].append("historical_needs_review_verify_fix")
                    if verify_fix_reasons.get(sk):
                        attribution_suspects[sk].append(
                            f"historical_defect_to_verify:{'；'.join(verify_fix_reasons[sk])[:500]}"
                        )

                # Unify curriculum_nodes: strip edition/volume & deduplicate; track diff vs question_curriculum.
                raw_nodes = [str(n).strip() for n in (prof.get("curriculum_nodes") or [])]
                clean_nodes: list[str] = []
                for nid in raw_nodes:
                    if nid in teachable_nodes and nid not in clean_nodes:
                        clean_nodes.append(nid)
                    elif kind_by_id.get(nid) in ("edition", "volume"):
                        migration_stats["stripped_edition_volume_nodes"] += 1
                tbl_nodes = [n for n in qc_table.get(sk, []) if n in teachable_nodes]
                if sorted(clean_nodes) != sorted(tbl_nodes):
                    qc_diffs.append({"source_key": sk, "profile_nodes": clean_nodes, "table_nodes": tbl_nodes})
                    if not clean_nodes and tbl_nodes:
                        clean_nodes = list(tbl_nodes)
                        migration_stats["filled_empty_nodes_from_table"] += 1
                if new_status == "usable" and not clean_nodes:
                    attribution_suspects[sk].append("empty_curriculum_nodes")

                # Migrate parts via legacy_model_migration.json
                new_parts: list[dict[str, Any]] = []
                for p in prof.get("parts") or []:
                    mp, mnotes = migrate_part_v2_to_v3(
                        p,
                        profile_nodes=clean_nodes,
                        stem_text=stem_txt,
                        migration_map=migration_map,
                        models=models,
                        valid_intents=valid_intents,
                    )
                    new_parts.append(mp)
                    for mn in mnotes:
                        migration_stats[mn.split(":")[0]] += 1
                        if mn.endswith(":default"):
                            attribution_suspects[sk].append(f"ambiguous_split_default:{mn}")
                        if mn.startswith("goal_outside_allowed:"):
                            attribution_suspects[sk].append(mn)
                    if mp["model_id"] == "composite_unassigned" and new_status == "usable":
                        attribution_suspects[sk].append("composite_unassigned")

                # Check domain compatibility with migrated parts.
                domain = str(prof.get("domain") or "mixed")
                part_domains = {models[p["model_id"]]["domain"] for p in new_parts if p["model_id"] in models} - {"mixed"}
                if len(part_domains) == 1 and domain != next(iter(part_domains)) and domain != "mixed":
                    if new_status == "usable":
                        domain = next(iter(part_domains))
                        migration_stats["domain_aligned_to_v3_model"] += 1
                elif len(part_domains) > 1 and domain != "mixed":
                    domain = "mixed"
                    migration_stats["domain_promoted_to_mixed"] += 1

                pf_item = preflight_by_key.get(sk) or {}
                if pf_item.get("hard_flags") and new_status == "usable":
                    attribution_suspects[sk].append(f"preflight_hard_flags:{','.join(pf_item['hard_flags'][:3])}")

                draft_obj = (draft.get("draft") if isinstance(draft, dict) else None) or prof.get("solution_draft")
                entry: dict[str, Any] = {
                    "source_key": sk,
                    **{k: exp[k] for k in BINDINGS},
                    "binding_mode": str(prof.get("binding_mode") or "content"),
                    "profile_revision": int(exp["profile_revision"]),
                    "semantic_version": 3,
                    "quality_version": 2,
                    "status": new_status,
                    "domain": domain,
                    "reasons": reasons,
                    "curriculum_nodes": clean_nodes,
                    "parts": new_parts,
                    "provenance": f"{prof.get('provenance') or 'v2'} [stage_a_v3_migration:{RULES_VERSION}]",
                }
                if isinstance(draft_obj, dict) and draft_obj.get("html"):
                    entry["solution_draft"] = {
                        "html": draft_obj["html"],
                        "origin": draft_obj.get("origin") or "no_reference_solve",
                        "verification": draft_obj.get("verification") or "self_checked",
                    }
                migrated_entries.append(entry)
                migrated_profiles_by_key[sk] = entry

            migrated_sidecar_path = stage_a_dir / "migrated_profiles_v3.json"
            write(migrated_sidecar_path, payload(migrated_entries, version=3))
            write(stage_a_dir / "curriculum_table_diffs.json", qc_diffs)

            # Import deterministically migrated V3 profiles into W if EXE supports V3 profiles.
            local_profile_import: dict[str, Any] = {"applied": False, "reason": "skipped_by_flag_or_v2_exe"}
            if apply_local_to_w and v3_caps.get("preclassify"):
                val_rep = strict_validate_sidecar(
                    ws=w,
                    sidecar_path=migrated_sidecar_path,
                    exe=exe,
                    tmp_dir=tmp_dir,
                    expected_count=len(migrated_entries),
                    allow_style_warnings=True,
                )
                imp_rep = import_profiles_twice(
                    ws=w,
                    sidecar_path=migrated_sidecar_path,
                    exe=exe,
                    tmp_dir=tmp_dir,
                    expected_run_id=run_id,
                )
                local_profile_import = {"applied": True, "validate": val_rep, "imports": imp_rep}

            # 4. Run Rust preclassify on W (when supported) to flag high-confidence attribution disagreements.
            preclassify_by_key: dict[str, dict[str, Any]] = {}
            if v3_caps.get("preclassify"):
                pc_doc = run_preclassify(
                    ws=w,
                    dest=stage_a_dir / "preclassify_full.json",
                    exe=exe,
                    tmp_dir=tmp_dir,
                )
                for item in pc_doc.get("items") or []:
                    sk = str(item.get("source_key") or "")
                    if not sk:
                        continue
                    preclassify_by_key[sk] = item
                    if str(item.get("confidence_band") or "").lower() == "high":
                        cur_p = migrated_profiles_by_key.get(sk)
                        if cur_p and cur_p.get("status") == "usable":
                            cur_mids = {p["model_id"] for p in cur_p.get("parts") or []}
                            pc_mids = {
                                str(pp.get("suggested_model_id") or "")
                                for pp in item.get("parts") or []
                                if pp.get("suggested_model_id")
                            }
                            if pc_mids and cur_mids and not (cur_mids & pc_mids):
                                attribution_suspects[sk].append(
                                    f"preclassify_high_disagree:{sorted(pc_mids)}!={sorted(cur_mids)}"
                                )

            # 5. Deterministic Edge Cleanup & Surgical Edge Suspect Queueing.
            docs_by_key = {
                sk: {
                    "id": int(exp["id"]),
                    "source_key": sk,
                    "content_digest": exp["content_digest"],
                    "asset_hashes": exp["asset_hashes"],
                }
                for sk, exp in exp_by_key.items()
            }
            clean_edges: list[dict[str, Any]] = []
            purged_edges: list[dict[str, Any]] = []
            repaired_edges_log: list[dict[str, Any]] = []
            edge_rejudge_pairs: dict[tuple[str, str], dict[str, Any]] = {}
            boilerplate_fn_candidates: list[dict[str, Any]] = []

            def _queue_edge_rejudge(sk: str, ss: str, tk: str, ts: str, reason_code: str, score_hint: float = 0.0) -> None:
                canon = tuple(sorted((sk, tk)))
                rec = edge_rejudge_pairs.get(canon)
                if rec is None:
                    edge_rejudge_pairs[canon] = {
                        "source_key": sk,
                        "source_scope": ss,
                        "target_key": tk,
                        "target_scope": ts,
                        "reason_codes": [reason_code],
                        "score": score_hint,
                    }
                elif reason_code not in rec["reason_codes"]:
                    rec["reason_codes"].append(reason_code)

            for e in pre_edges_list:
                sk, ss, tk, ts = e["source_key"], e["source_scope"], e["target_key"], e["target_scope"]
                tier = str(e["tier"])
                if not _edge_bindings_current(e, docs_by_key):
                    purged_edges.append({"edge": list(edge_logical_key(e)), "reason": "stale_binding"})
                    continue
                sp = migrated_profiles_by_key.get(sk)
                tp = migrated_profiles_by_key.get(tk)
                if not sp or not tp:
                    purged_edges.append({"edge": list(edge_logical_key(e)), "reason": "missing_profile"})
                    continue

                # Non-usable default edge -> purge/demote
                if tier in ("equivalent", "variant") and (sp["status"] != "usable" or tp["status"] != "usable"):
                    purged_edges.append({"edge": list(edge_logical_key(e)), "reason": "non_usable_endpoint_default"})
                    continue

                # Invalid scope -> purge & queue rejudge if default tier
                if ss not in valid_scopes(sp) or ts not in valid_scopes(tp):
                    purged_edges.append({"edge": list(edge_logical_key(e)), "reason": "invalid_scope"})
                    if tier in ("equivalent", "variant"):
                        _queue_edge_rejudge(sk, "整题", tk, "整题", "invalid_scope_default_edge")
                    continue

                ne = dict(e)
                # Asymmetric multi-part whole default -> queue rejudge
                s_multi = len(sp.get("parts") or []) > 1
                t_multi = len(tp.get("parts") or []) > 1
                if tier in ("equivalent", "variant") and ((s_multi and ss == "整题" and not t_multi) or (t_multi and ts == "整题" and not s_multi)):
                    _queue_edge_rejudge(sk, ss, tk, ts, "asymmetric_multipart_whole")

                # Concept & task_kind firewall enforcement (V3_CONTRACT Section 2.2)
                if tier in ("equivalent", "variant"):
                    s_cls = task_kind_class(sp, ss)
                    t_cls = task_kind_class(tp, ts)
                    s_goals = {normalize_goal_v3(p.get("goal")) for p in scope_parts(sp, ss)}
                    t_goals = {normalize_goal_v3(p.get("goal")) for p in scope_parts(tp, ts)}
                    if concept_scope(sp, ss) != concept_scope(tp, ts) or (
                        "mixed_concept_operational" in (s_cls, t_cls) and s_cls != t_cls
                    ):
                        ne["tier"] = "related"
                        ne["provenance"] = f"{ne.get('provenance', '')} [stage_a_concept_firewall_cap]"
                        repaired_edges_log.append({"edge": list(edge_logical_key(ne)), "action": "cap_related_concept_firewall"})
                    elif (
                        (s_cls == "recognize" and bool(t_goals & HEAVY_OPERATIONAL_GOALS))
                        or (t_cls == "recognize" and bool(s_goals & HEAVY_OPERATIONAL_GOALS))
                    ):
                        ne["tier"] = "related"
                        ne["provenance"] = f"{ne.get('provenance', '')} [stage_a_recognize_heavy_op_cap]"
                        repaired_edges_log.append({"edge": list(edge_logical_key(ne)), "action": "cap_related_recognize_vs_heavy_op"})
                    elif tier == "equivalent" and ((s_cls == "recognize" and t_cls == "operational") or (t_cls == "recognize" and s_cls == "operational")):
                        ne["tier"] = "related"
                        ne["provenance"] = f"{ne.get('provenance', '')} [stage_a_recognize_eq_cap]"
                        repaired_edges_log.append({"edge": list(edge_logical_key(ne)), "action": "cap_related_recognize_vs_op_eq"})

                # 6-volume forward-grade firewall enforcement
                if ne["tier"] in ("equivalent", "variant"):
                    fwd_cg, cg_span = is_forward_cross_grade(sp, tp, ss, ts)
                    if (is_8a_only(sp) and has_8b_theorem_node(tp)) or fwd_cg:
                        ne["tier"] = "related"
                        ne["directed"] = True
                        ne["provenance"] = f"{ne.get('provenance', '')} [stage_a_cross_grade_cap:{cg_span or '8a->8b'}]"
                        repaired_edges_log.append({"edge": list(edge_logical_key(ne)), "action": "cap_related_forward_cross_grade"})
                    else:
                        rev_cg, rev_span = is_forward_cross_grade(tp, sp, ts, ss)
                        if rev_cg:
                            ne["directed"] = True
                            repaired_edges_log.append({"edge": list(edge_logical_key(ne)), "action": f"mark_directed_downward:{rev_span}"})
                        else:
                            ne.setdefault("directed", False)

                # Flag disjoint-model equivalent edges (for both attribution audit AND edge rejudge!).
                if ne["tier"] == "equivalent":
                    s_mids = {p["model_id"] for p in sp.get("parts") or [] if p["scope"] == ss or ss == "整题"}
                    t_mids = {p["model_id"] for p in tp.get("parts") or [] if p["scope"] == ts or ts == "整题"}
                    if s_mids and t_mids and not (s_mids & t_mids):
                        _queue_edge_rejudge(sk, ss, tk, ts, "disjoint_model_equivalent")
                        attribution_suspects[sk].append(f"disjoint_model_equiv_with:{tk}")
                        attribution_suspects[tk].append(f"disjoint_model_equiv_with:{sk}")

                # Collect high-suspect boilerplate-reject FN candidates (same V3 atomic model + same canonical goal!).
                if ne["tier"] == "reject" and BOILERPLATE_REASON_RE.match(str(ne.get("reason_zh") or "").strip()):
                    s_sigs = {
                        (p["model_id"], normalize_goal_v3(p["goal"]))
                        for p in sp.get("parts") or []
                        if p["scope"] == ss or ss == "整题"
                    }
                    t_sigs = {
                        (p["model_id"], normalize_goal_v3(p["goal"]))
                        for p in tp.get("parts") or []
                        if p["scope"] == ts or ts == "整题"
                    }
                    shared_sigs = s_sigs & t_sigs
                    if shared_sigs and all(m != "composite_unassigned" for m, _ in shared_sigs):
                        shared_nodes = len(set(sp.get("curriculum_nodes") or []) & set(tp.get("curriculum_nodes") or []))
                        boilerplate_fn_candidates.append(
                            {
                                "source_key": sk,
                                "source_scope": ss,
                                "target_key": tk,
                                "target_scope": ts,
                                "shared_nodes": shared_nodes,
                                "shared_sigs": [list(x) for x in sorted(shared_sigs)],
                            }
                        )

                clean_edges.append(ne)

            # Detect mutual tier mismatches and transitivity contradictions on clean_edges.
            by_dir_pair: dict[tuple[str, str], list[dict[str, Any]]] = defaultdict(list)
            for e in clean_edges:
                by_dir_pair[(e["source_key"], e["target_key"])].append(e)
            for (sk, tk), fwd_l in sorted(by_dir_pair.items()):
                if sk < tk and (tk, sk) in by_dir_pair and len(fwd_l) == 1 and len(by_dir_pair[(tk, sk)]) == 1:
                    f, r = fwd_l[0], by_dir_pair[(tk, sk)][0]
                    if not (f.get("directed") or r.get("directed")) and f["tier"] != r["tier"]:
                        _queue_edge_rejudge(sk, f["source_scope"], tk, f["target_scope"], f"mutual_tier_mismatch:{f['tier']}vs{r['tier']}")

            trans_issues = check_graph_transitivity(clean_edges)
            for ti in trans_issues:
                u_k, u_sc, c_k, c_sc = ti["edge"]
                _queue_edge_rejudge(u_k, u_sc, c_k, c_sc, f"transitivity_contradiction:{ti['bridge_tier']}->{ti['actual_tier']}")

            # Add top boilerplate-reject FN suspects (capped to keep surgical budget lean).
            boilerplate_fn_candidates.sort(key=lambda x: (-x["shared_nodes"], x["source_key"], x["target_key"]))
            for cand in boilerplate_fn_candidates[:max_boilerplate_fn_suspects]:
                _queue_edge_rejudge(
                    cand["source_key"],
                    cand["source_scope"],
                    cand["target_key"],
                    cand["target_scope"],
                    "boilerplate_reject_same_atomic_model_goal",
                    score_hint=float(cand["shared_nodes"]),
                )

            # Build stratified blind audit sample.
            usable_keys = sorted(sk for sk, p in migrated_profiles_by_key.items() if p["status"] == "usable")
            blind_sample = _build_stratified_blind_sample(
                clean_edges=clean_edges,
                usable_keys=usable_keys,
                sample_size=blind_sample_size,
            )

            # Merge external forensic triage queues if --triage-dir was supplied (respecting --priority p0|p0+p1|all).
            allowed_prios = (
                {"P0_critical"}
                if triage_priority == "p0"
                else ({"P0_critical", "P1_high"} if triage_priority == "p0+p1" else {"P0_critical", "P1_high", "P2_optional"})
            )
            if ext_triage_attr is not None:
                # Replace heuristic attribution suspects with forensic triage_attribution_suspects + verify_fix_via_web.
                forensic_attr: dict[str, list[str]] = defaultdict(list)
                for sk in verify_fix_keys:
                    forensic_attr[sk].append("historical_needs_review_verify_fix")
                    if verify_fix_reasons.get(sk):
                        forensic_attr[sk].append(
                            f"historical_defect_to_verify:{'；'.join(verify_fix_reasons[sk])[:500]}"
                        )
                for sq in ext_triage_attr.get("suspect_questions") or []:
                    sk = str(sq.get("source_key") or "")
                    if sk in exp_by_key and str(sq.get("priority") or "P0_critical") in allowed_prios:
                        for rc in sq.get("reason_codes") or []:
                            if rc not in forensic_attr[sk]:
                                forensic_attr[sk].append(str(rc))
                attribution_suspects = forensic_attr

            if ext_triage_edge is not None:
                forensic_edges: dict[tuple[str, str], dict[str, Any]] = {}

                def _add_ext_edge_list(items: list[dict[str, Any]]) -> None:
                    for it in items:
                        a_exp = exp_by_id.get(int(it["a_qid"]))
                        b_exp = exp_by_id.get(int(it["b_qid"]))
                        if not a_exp or not b_exp:
                            continue
                        ak, bk = a_exp["source_key"], b_exp["source_key"]
                        canon = tuple(sorted((ak, bk)))
                        rec = forensic_edges.get(canon)
                        if rec is None:
                            forensic_edges[canon] = {
                                "source_key": ak,
                                "source_scope": str(it.get("a_scope") or "整题"),
                                "target_key": bk,
                                "target_scope": str(it.get("b_scope") or "整题"),
                                "reason_codes": list(it.get("reason_codes") or []),
                                "score": 0.0,
                            }
                        else:
                            for rc in it.get("reason_codes") or []:
                                if rc not in rec["reason_codes"]:
                                    rec["reason_codes"].append(rc)

                _add_ext_edge_list(ext_triage_edge.get("web_queue_p0_critical") or [])
                if triage_priority in ("p0+p1", "all"):
                    _add_ext_edge_list(ext_triage_edge.get("web_queue_p1_high_roi") or [])
                edge_rejudge_pairs = forensic_edges

                ext_blind = ext_triage_edge.get("stratified_blind_audit_sample") or []
                if ext_blind:
                    blind_edge_items = []
                    for bi in ext_blind:
                        a_exp = exp_by_id.get(int(bi["a_qid"]))
                        b_exp = exp_by_id.get(int(bi["b_qid"]))
                        if not a_exp or not b_exp:
                            continue
                        blind_edge_items.append(
                            {
                                "source_key": a_exp["source_key"],
                                "source_scope": str(bi.get("a_scope") or "整题"),
                                "target_key": b_exp["source_key"],
                                "target_scope": str(bi.get("b_scope") or "整题"),
                                "expected_tier": str(bi.get("current_tier") or ""),
                                "blind_sample": True,
                            }
                        )
                    blind_sample = {
                        "seed": 20261221,
                        "source": "external_triage_edge_suspects",
                        "edge_sample_count": len(blind_edge_items),
                        "edge_tier_counts": dict(Counter(x["expected_tier"] for x in blind_edge_items)),
                        "edge_items": blind_edge_items,
                        "attribution_sample_keys": blind_sample["attribution_sample_keys"],
                    }

            # Save Stage A deterministic artifacts & surgical Stage B queues.
            stage_a_edges_path = stage_a_dir / "clean_edges_stage_a.json"
            edge_ver = 2 if v3_caps.get("cluster_aware_candidates") else 1
            edges_to_write = (
                clean_edges
                if edge_ver == 2
                else [{k: v for k, v in e.items() if k not in ("directed", "origin", "inferred_from")} for e in clean_edges]
            )
            write(stage_a_edges_path, payload(edges_to_write, edges=True, version=edge_ver))

            attr_queue = [
                {"source_key": sk, "qid": int(exp_by_key[sk]["id"]), "reason_codes": sorted(set(rc))}
                for sk, rc in sorted(attribution_suspects.items())
                if sk in exp_by_key
            ]
            edge_queue = sorted(edge_rejudge_pairs.values(), key=lambda x: (x["source_key"], x["target_key"]))
            queues_doc = {
                "schema_version": UPGRADE_SCHEMA_VERSION,
                "attribution_audit_queue": attr_queue,
                "edge_rejudge_queue": edge_queue,
                "usable_zero_edge_keys": sorted(usable_zero_edge_keys),
                "blind_audit_sample": blind_sample,
                "external_triage_88_loaded": ext_triage_88 is not None,
                "counts": {
                    "attribution_audit": len(attr_queue),
                    "edge_rejudge": len(edge_queue),
                    "blind_audit_edges": blind_sample["edge_sample_count"],
                    "purged_edges": len(purged_edges),
                    "repaired_edges": len(repaired_edges_log),
                    "transitivity_contradictions": len(trans_issues),
                    "boilerplate_fn_total_found": len(boilerplate_fn_candidates),
                    "restored_historical_needs_review": len(restored_nr_keys),
                },
                "estimated_web_jobs": {
                    "classify_audit_jobs_est": (len(attr_queue) + 15) // 16 if attr_queue else 0,
                    "edge_rejudge_jobs_est": (len(edge_queue) + 29) // 30 if edge_queue else 0,
                    "blind_audit_jobs_est": (blind_sample["edge_sample_count"] + 29) // 30 if blind_sample["edge_sample_count"] else 0,
                },
            }
            write(stage_a_dir / "surgical_queues.json", queues_doc)
            write(stage_a_dir / "purged_and_repaired_edges.json", {"purged": purged_edges, "repaired": repaired_edges_log})

            # Apply Stage A deterministic stale-binding & non-usable edge purge + repaired edges to isolated clone W.
            stale_purge_res: dict[str, int] = {"stale_bindings_deleted": 0, "stale_edges_deleted": 0}
            local_edge_repair_import: dict[str, Any] = {"applied": False, "count": 0}
            if apply_local_to_w:
                non_usable_keys = {sk for sk, p in migrated_profiles_by_key.items() if p.get("status") != "usable"}
                stale_purge_res = purge_stale_edge_bindings_on_clone(
                    ws=w,
                    exp_by_key=exp_by_key,
                    expected_run_id=run_id,
                    non_usable_keys=non_usable_keys,
                )
                repaired_keys_set = {tuple(x["edge"]) for x in repaired_edges_log}
                if repaired_keys_set and v3_caps.get("cluster_aware_candidates"):
                    def _v2_edge_importable(e: dict[str, Any]) -> bool:
                        if e["source_key"] in non_usable_keys or e["target_key"] in non_usable_keys:
                            return False
                        if e["tier"] not in ("equivalent", "variant"):
                            return True
                        sp = migrated_profiles_by_key.get(e["source_key"]) or {}
                        tp = migrated_profiles_by_key.get(e["target_key"]) or {}
                        s_parts = sp.get("parts") or []
                        t_parts = tp.get("parts") or []
                        s_has = any(p["scope"] == e["source_scope"] for p in s_parts)
                        t_has = any(p["scope"] == e["target_scope"] for p in t_parts)
                        both_whole_multi = (
                            e["source_scope"] == "整题"
                            and e["target_scope"] == "整题"
                            and len(s_parts) > 1
                            and len(t_parts) > 1
                        )
                        return (s_has and t_has) or both_whole_multi

                    repaired_patch_rows = [
                        e
                        for e in edges_to_write
                        if edge_logical_key(e) in repaired_keys_set and _v2_edge_importable(e)
                    ]
                    if repaired_patch_rows:
                        repaired_patch_path = stage_a_dir / "repaired_edges_stage_a_patch.json"
                        write(repaired_patch_path, payload(repaired_patch_rows, edges=True, version=edge_ver))
                        _, pre_rep_by_k = export_edges_map(
                            ws=w,
                            dest=stage_a_dir / "pre_stage_a_edge_repair.json",
                            exe=exe,
                            tmp_dir=tmp_dir,
                        )
                        imp_rep_e = import_edges_twice_and_verify(
                            ws=w,
                            sidecar_path=repaired_patch_path,
                            exe=exe,
                            tmp_dir=tmp_dir,
                            pre_edges_by_k=pre_rep_by_k,
                            allow_overwrite_existing=True,
                            expected_run_id=run_id,
                        )
                        local_edge_repair_import = {"applied": True, "count": len(repaired_patch_rows), "report": imp_rep_e}

            post_a_audit: dict[str, Any] | None = None
            if v3_caps.get("audit_graph"):
                post_a_audit = run_audit_graph(
                    ws=w,
                    dest=stage_a_dir / "post_stage_a_audit_graph.json",
                    exe=exe,
                    tmp_dir=tmp_dir,
                )

            manifest: dict[str, Any] = {
                "schema_version": UPGRADE_SCHEMA_VERSION,
                "run_id": run_id,
                "created_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
                "work_dir": str(work_dir),
                "tmp_dir": str(tmp_dir),
                "base_data_dir": clone_info["base_data_dir"],
                "b0": str(b0),
                "w": str(w),
                "b0_bank_sha256": clone_info["b0_bank_sha256"],
                "source_snapshot": source_snap,
                "exe": exe_info,
                "v3_capabilities": v3_caps,
                "blocked_event": None,
                "state": "STAGE_A_DONE",
                "stage_a": {
                    "triage_dir": str(Path(triage_dir).resolve()) if triage_dir is not None else None,
                    "migration_stats": dict(migration_stats),
                    "curriculum_table_diff_count": len(qc_diffs),
                    "local_profile_import": local_profile_import,
                    "stale_purge": stale_purge_res,
                    "local_edge_repair_import": local_edge_repair_import,
                    "queue_counts": queues_doc["counts"],
                    "estimated_web_jobs": queues_doc["estimated_web_jobs"],
                    "baseline_audit_exit": baseline_audit.get("exit_status") if baseline_audit else None,
                    "post_a_audit_exit": post_a_audit.get("exit_status") if post_a_audit else None,
                },
                "stage_b": {},
                "stage_c": {},
            }
            _save_manifest(work_dir, manifest)
            return manifest
        finally:
            verify_source_unchanged(source_snap)


# ---------------------------------------------------------------------------
# Stage B: Surgical Gemini Web Judging + Verification (replay | web)
# ---------------------------------------------------------------------------

def compute_v3_firewall_edge_repairs(
    *,
    edges: list[dict[str, Any]],
    profiles_by_key: dict[str, dict[str, Any]],
    tag_prefix: str = "stage_b",
) -> tuple[list[dict[str, Any]], list[dict[str, Any]]]:
    """Deterministically enforce V3 concept/task_kind & 6-volume cross-grade firewalls on live edges.

    Returns (repaired_rows, repair_log). Safe to run after Stage B1 profile/curriculum/goal updates
    reveal newly exposed firewall violations on older untouched V2 edges.
    """
    repaired_rows: list[dict[str, Any]] = []
    repair_log: list[dict[str, Any]] = []
    for e in edges:
        tier = str(e.get("tier") or "")
        if tier not in ("equivalent", "variant"):
            continue
        sk, ss, tk, ts = e["source_key"], e["source_scope"], e["target_key"], e["target_scope"]
        sp = profiles_by_key.get(sk)
        tp = profiles_by_key.get(tk)
        if not sp or not tp:
            continue
        if sp.get("status") != "usable" or tp.get("status") != "usable":
            continue
        if ss not in valid_scopes(sp) or ts not in valid_scopes(tp):
            continue

        ne = dict(e)
        changed = False
        actions: list[str] = []

        # 1. Concept & task_kind firewall (V3_CONTRACT §2.2)
        s_cls = task_kind_class(sp, ss)
        t_cls = task_kind_class(tp, ts)
        s_goals = {normalize_goal_v3(p.get("goal")) for p in scope_parts(sp, ss)}
        t_goals = {normalize_goal_v3(p.get("goal")) for p in scope_parts(tp, ts)}
        if concept_scope(sp, ss) != concept_scope(tp, ts) or (
            "mixed_concept_operational" in (s_cls, t_cls) and s_cls != t_cls
        ):
            ne["tier"] = "related"
            ne["provenance"] = f"{ne.get('provenance', '')} [{tag_prefix}_concept_firewall_cap]"
            changed = True
            actions.append("cap_related_concept_firewall")
        elif (
            (s_cls == "recognize" and bool(t_goals & HEAVY_OPERATIONAL_GOALS))
            or (t_cls == "recognize" and bool(s_goals & HEAVY_OPERATIONAL_GOALS))
        ):
            ne["tier"] = "related"
            ne["provenance"] = f"{ne.get('provenance', '')} [{tag_prefix}_recognize_heavy_op_cap]"
            changed = True
            actions.append("cap_related_recognize_vs_heavy_op")
        elif tier == "equivalent" and (
            (s_cls == "recognize" and t_cls == "operational")
            or (t_cls == "recognize" and s_cls == "operational")
        ):
            ne["tier"] = "related"
            ne["provenance"] = f"{ne.get('provenance', '')} [{tag_prefix}_recognize_eq_cap]"
            changed = True
            actions.append("cap_related_recognize_vs_op_eq")

        # 2. 6-volume cross-grade firewall (upward cap + downward directed=True)
        if ne["tier"] in ("equivalent", "variant"):
            fwd_cg, cg_span = is_forward_cross_grade(sp, tp, ss, ts)
            if (is_8a_only(sp) and has_8b_theorem_node(tp)) or fwd_cg:
                ne["tier"] = "related"
                ne["directed"] = True
                ne["provenance"] = f"{ne.get('provenance', '')} [{tag_prefix}_cross_grade_cap:{cg_span or '8a->8b'}]"
                changed = True
                actions.append("cap_related_forward_cross_grade")
            else:
                rev_cg, rev_span = is_forward_cross_grade(tp, sp, ts, ss)
                if rev_cg and not bool(ne.get("directed", False)):
                    # Verify V2 default-tier scope contract before keeping equivalent/variant with directed=True.
                    s_parts = sp.get("parts") or []
                    t_parts = tp.get("parts") or []
                    s_has = any(p["scope"] == ss for p in s_parts)
                    t_has = any(p["scope"] == ts for p in t_parts)
                    both_whole_multi = ss == "整题" and ts == "整题" and len(s_parts) > 1 and len(t_parts) > 1
                    ne["directed"] = True
                    if not ((s_has and t_has) or both_whole_multi):
                        ne["tier"] = "related"
                        ne["provenance"] = f"{ne.get('provenance', '')} [{tag_prefix}_downward_asymmetric_cap:{rev_span}]"
                        actions.append("cap_related_downward_asymmetric_scope")
                    else:
                        actions.append(f"mark_directed_downward:{rev_span}")
                    changed = True

        if changed:
            repaired_rows.append(ne)
            repair_log.append({"edge": list(edge_logical_key(ne)), "actions": actions})
    return repaired_rows, repair_log


def _load_verify_fix_old_reasons(triage_dir: Path | None) -> dict[str, list[str]]:
    """Load old_reasons per source_key from triage_88_needs_review.json (verify_fix_via_web bucket)."""
    if triage_dir is None:
        return {}
    p = Path(triage_dir) / "triage_88_needs_review.json"
    if not p.is_file():
        return {}
    try:
        doc = read(p)
    except Exception:
        return {}
    out: dict[str, list[str]] = {}
    for rec in doc.get("verify_fix_via_web") or []:
        sk = str(rec.get("source_key") or "").strip()
        old_rs = [str(r).strip() for r in (rec.get("old_reasons") or []) if str(r).strip()]
        if sk and old_rs:
            out[sk] = old_rs
    return out


def cmd_stage_b(
    *,
    work_dir: Path,
    provider: str = "replay",
    replay_dir: Path | None = None,
    model: str = DEFAULT_MODEL,
    web_scopes: list[str] | None = None,
    workers: int | None = None,
    ack_blocked: str | None = None,
    judged_at: str | None = None,
    tool_caller=None,
    gemini_lock_path: Path = GEMINI_LOCK,
    skip_blind_audit: bool = False,
    triage_dir: Path | None = None,
) -> dict[str, Any]:
    """Execute Stage B surgical attribution & edge re-judging jobs via replay or Gemini web, then verify W."""
    work_dir = Path(work_dir).resolve()
    manifest = read(_manifest_path(work_dir))
    tmp_dir = init_runtime(Path(manifest["tmp_dir"]))
    source_snap = manifest["source_snapshot"]
    w = Path(manifest["w"])
    run_id = manifest["run_id"]
    today_str = judged_at or time.strftime("%Y-%m-%d", time.gmtime())

    # Circuit breaker guard (exit 10 until --ack-blocked <event_id>)
    blocked_ev = manifest.get("blocked_event")
    if blocked_ev is not None:
        if ack_blocked != blocked_ev.get("event_id"):
            raise UpgradeHalt(
                f"Upgrade halted by blocked=true circuit breaker ({blocked_ev.get('event_id')}); "
                f"pass --ack-blocked {blocked_ev.get('event_id')} after restoring access",
                exit_code=10,
                state="BLOCKED",
                details={"blocked_event": blocked_ev},
            )
        manifest["blocked_event"] = None
        manifest.setdefault("blocked_ack_history", []).append(
            {"event_id": ack_blocked, "acked_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())}
        )
        _save_manifest(work_dir, manifest)

    effective_workers = max(1, min(rpv.MAX_WEB_WORKERS, int(rpv.default_web_workers() if workers is None else workers)))
    effective_drive_urls = rpv.default_edge_individual_drive_urls() if provider == "web" else False
    if provider == "web":
        scopes_set = {s.strip() for s in (web_scopes or []) if s.strip()}
        if not scopes_set:
            raise UpgradeHalt("--provider web requires explicit --web-scope (e.g. old,audit)", exit_code=2)

    exe = Path(manifest["exe"]["resolved_path"])
    if not exe.is_file() or digest(exe) != manifest["exe"]["sha256"]:
        raise UpgradeHalt("Pinned EXE missing or mutated since stage-a", exit_code=3)
    assert_marked_writable_ws(w, expected_run_id=run_id, base_data_dir=Path(manifest["base_data_dir"]))

    stage_a_dir = work_dir / "stage_a"
    stage_b_dir = work_dir / "stage_b"
    stage_b_dir.mkdir(parents=True, exist_ok=True)
    queues = read(stage_a_dir / "surgical_queues.json")
    all_exp = read(stage_a_dir / "all_exported_questions.json")
    exp_by_id = {int(e["id"]): e for e in all_exp["entries"]}
    exp_by_key = {e["source_key"]: e for e in all_exp["entries"]}
    migrated_doc = read(stage_a_dir / "migrated_profiles_v3.json")
    migrated_by_key = {e["source_key"]: e for e in migrated_doc["entries"]}
    preflight_doc = read(stage_a_dir / "preflight_audit_full.json")
    preflight_by_key = {x["source_key"]: x for x in preflight_doc["items"]}
    curr_info = read_curriculum_nodes_from_ws(w)
    valid_nodes = set(curr_info.get("teachable_ids") or curr_info["valid_ids"])
    kind_by_id = curr_info.get("kind_by_id") or {}
    ws_state = read_all_questions_and_enrichment(w)
    v3_caps = manifest.get("v3_capabilities") or {}

    preclassify_by_key: dict[str, dict[str, Any]] = {}
    if (stage_a_dir / "preclassify_full.json").is_file():
        pc_doc = read(stage_a_dir / "preclassify_full.json")
        preclassify_by_key = {x["source_key"]: x for x in (pc_doc.get("items") or []) if x.get("source_key")}

    exit_exc: BaseException | None = None
    with lock(_lock_path(work_dir), legacy_init=False, metadata={"run_id": run_id, "stage": "stage_b"}):
        try:
            with rpv._SharedWebRunner(
                lock_path=gemini_lock_path,
                workers=effective_workers,
                tool_caller=tool_caller,
                max_files=MAX_DRIVE_URL_ATTACHMENTS if effective_drive_urls else MAX_ATTACHMENTS,
            ) as shared_web:
                # --- B1: Surgical Attribution Audit ---
                attr_queue = list(queues.get("attribution_audit_queue") or [])

                # Refresh live profile_revision & bindings from W (post-Stage-A) before Stage B1 hydration/import
                # so retrieval import never hits `old.profile.profile_revision >= p.profile_revision` conflicts.
                if attr_queue and v3_caps.get("preclassify"):
                    live_exp_doc = export_questions_chunked(
                        ws=w,
                        ids=[int(it["qid"]) for it in attr_queue],
                        dest=stage_b_dir / "live_audit_exported_questions.json",
                        exe=exe,
                        tmp_dir=tmp_dir,
                    )
                    for le in live_exp_doc.get("entries") or []:
                        exp_by_id[int(le["id"])] = le
                        exp_by_key[le["source_key"]] = le

                # Load original defect reasons for verify_fix_via_web items (works even if Stage A ran before this patch).
                resolved_triage_dir: Path | None = triage_dir
                if resolved_triage_dir is None:
                    stage_a_tdir = (manifest.get("stage_a") or {}).get("triage_dir")
                    if stage_a_tdir and Path(stage_a_tdir).is_dir():
                        resolved_triage_dir = Path(stage_a_tdir)
                    elif DEFAULT_TRIAGE_DIR.is_dir():
                        resolved_triage_dir = DEFAULT_TRIAGE_DIR
                verify_fix_old_reasons = _load_verify_fix_old_reasons(resolved_triage_dir)

                ready_audit_answers: list[dict[str, Any]] = []
                verdicts_audit: dict[str, dict[str, Any]] = {}
                audit_reasons: dict[str, list[str]] = {}
                for item in attr_queue:
                    sk = item["source_key"]
                    qid = int(item["qid"])
                    q = ws_state["questions_by_key"][sk]
                    prof = migrated_by_key[sk]
                    live_draft = (ws_state["drafts_by_key"].get(sk) or {}).get("draft")
                    draft_obj = live_draft if isinstance(live_draft, dict) and live_draft.get("html") else prof.get("solution_draft")
                    draft_html = (draft_obj.get("html") if isinstance(draft_obj, dict) else None) or q.get("answer_html") or ""
                    ready_audit_answers.append(
                        {
                            "qid": qid,
                            "source_key": sk,
                            "question_type": q.get("question_type") or "",
                            "chapter": q.get("chapter") or "",
                            "lesson": q.get("lesson") or "",
                            "course_id": q.get("course_id") or "",
                            "answer_html": draft_html,
                            "approved_images": [
                                str((w / "assets" / Path(rel).name).resolve())
                                for rel in (exp_by_id[qid].get("asset_hashes") or {})
                                if (w / "assets" / Path(rel).name).is_file()
                            ],
                        }
                    )
                    verdicts_audit[sk] = {
                        "origin": (draft_obj.get("origin") if isinstance(draft_obj, dict) else None) or "no_reference_solve",
                        "verification": (draft_obj.get("verification") if isinstance(draft_obj, dict) else None) or "self_checked",
                        "max_status": "usable",
                        "reasons": [],
                        "provenance_summary": "V3存量外科精审",
                    }
                    rc_list = list(item.get("reason_codes") or [])
                    if (
                        "historical_needs_review_verify_fix" in rc_list
                        and not any(r.startswith("historical_defect_to_verify:") for r in rc_list)
                        and verify_fix_old_reasons.get(sk)
                    ):
                        rc_list.append(
                            f"historical_defect_to_verify:{'；'.join(verify_fix_old_reasons[sk])[:500]}"
                        )
                    audit_reasons[sk] = rc_list

                # Preserve byte-identical catalog SHA-256 when resuming an in-flight Stage B1 with
                # pre-existing legacy checkpoints (without `| goals=[`); include allowed_goals on all fresh runs.
                cls_jobs_dir = work_dir / "private/jobs/classify"
                existing_cat = work_dir / "public/classify/classify_catalog_scoped.md"
                has_legacy_cached_cls = (
                    cls_jobs_dir.is_dir()
                    and any(cls_jobs_dir.glob("cls_*/completed.json"))
                    and existing_cat.is_file()
                    and "| goals=[" not in existing_cat.read_text(encoding="utf-8")
                )
                cls_jobs = build_classify_jobs(
                    work_dir=work_dir,
                    ready_answers=ready_audit_answers,
                    exp_by_id=exp_by_id,
                    curriculum_info=curr_info,
                    tikz_pngs_by_key={},
                    model=model,
                    preflight_by_key=preflight_by_key,
                    scoped_catalog=True,
                    audit_mode=True,
                    preclassify_by_key=preclassify_by_key,
                    audit_reasons_by_key=audit_reasons,
                    include_allowed_goals=not has_legacy_cached_cls,
                )
                ready_audit_by_key = {a["source_key"]: a for a in ready_audit_answers}
                sem_ver = 3 if v3_caps.get("preclassify") else 2

                def _val_cls_b(job: TransportJob, parsed: dict[str, Any]) -> None:
                    entries = parsed.get("entries")
                    if not isinstance(entries, list):
                        raise ValueError(f"Stage B classify job {job.job_id} missing entries")
                    sub_keys = {exp_by_id[q]["source_key"] for q in job.metadata["qids"]}
                    hydrate_and_validate_classification(
                        raw_entries=entries,
                        ready_by_key={k: ready_audit_by_key[k] for k in sub_keys},
                        exp_by_id=exp_by_id,
                        verdicts_by_key=verdicts_audit,
                        valid_curriculum_ids=valid_nodes,
                        model_name=model,
                        semantic_version=sem_ver,
                        curriculum_kind_by_id=kind_by_id,
                    )

                cls_outputs = rpv._execute_jobs(
                    jobs=cls_jobs,
                    batch_dir=work_dir,
                    provider=provider,
                    replay_dir=replay_dir,
                    allowed_roots=[work_dir / "public", w / "assets"],
                    forbidden_substrings=["private", "reference_answers_sealed"],
                    validate_parsed=_val_cls_b,
                    tool_caller=tool_caller,
                    gemini_lock_path=gemini_lock_path,
                    web_workers=effective_workers,
                    shared_web=shared_web if provider == "web" else None,
                )
                b1_newly_non_usable: list[str] = []
                b1_non_usable_purge: dict[str, int] = {"stale_bindings_deleted": 0, "stale_edges_deleted": 0}
                if cls_jobs:
                    raw_audited = [
                        {**ent, "attribution_source": "llm_audit"}
                        for job in cls_jobs
                        for ent in cls_outputs[job.job_id]["entries"]
                    ]
                    audited_sidecar = hydrate_and_validate_classification(
                        raw_entries=raw_audited,
                        ready_by_key=ready_audit_by_key,
                        exp_by_id=exp_by_id,
                        verdicts_by_key=verdicts_audit,
                        valid_curriculum_ids=valid_nodes,
                        model_name=model,
                        semantic_version=sem_ver,
                        curriculum_kind_by_id=kind_by_id,
                    )
                    audited_path = stage_b_dir / "audited_profiles_patch.json"
                    write(audited_path, audited_sidecar)
                    for ent in audited_sidecar["entries"]:
                        migrated_by_key[ent["source_key"]] = ent
                        if ent.get("status") != "usable":
                            b1_newly_non_usable.append(ent["source_key"])
                    if v3_caps.get("preclassify"):
                        strict_validate_sidecar(
                            ws=w,
                            sidecar_path=audited_path,
                            exe=exe,
                            tmp_dir=tmp_dir,
                            expected_count=len(audited_sidecar["entries"]),
                            allow_style_warnings=True,
                        )
                        import_profiles_twice(
                            ws=w,
                            sidecar_path=audited_path,
                            exe=exe,
                            tmp_dir=tmp_dir,
                            expected_run_id=run_id,
                        )

                # Stage B1 -> B2 non-usable demotion handoff: purge any existing edges touching demoted
                # questions on W and exclude non-usable endpoints from B2 edge_queue & B3 blind_items.
                all_non_usable_keys = {
                    sk for sk, p in migrated_by_key.items() if p.get("status") != "usable"
                }
                if b1_newly_non_usable:
                    b1_non_usable_purge = purge_stale_edge_bindings_on_clone(
                        ws=w,
                        exp_by_key=exp_by_key,
                        expected_run_id=run_id,
                        non_usable_keys=all_non_usable_keys,
                    )
                    ws_state = read_all_questions_and_enrichment(w)

                # --- B2: Surgical Edge Re-judging ---
                docs_by_key = {
                    sk: {
                        "id": int(exp["id"]),
                        "source_key": sk,
                        "domain": migrated_by_key.get(sk, {}).get("domain", "mixed"),
                        "curriculum_nodes": migrated_by_key.get(sk, {}).get("curriculum_nodes", []),
                        "content_digest": exp["content_digest"],
                        "asset_hashes": exp["asset_hashes"],
                        "approved_images": [
                            str((w / "assets" / Path(rel).name).resolve())
                            for rel in (exp.get("asset_hashes") or {})
                            if (w / "assets" / Path(rel).name).is_file()
                        ],
                    }
                    for sk, exp in exp_by_key.items()
                }
                raw_edge_queue = list(queues.get("edge_rejudge_queue") or [])
                edge_queue = [
                    it
                    for it in raw_edge_queue
                    if it["source_key"] not in all_non_usable_keys
                    and it["target_key"] not in all_non_usable_keys
                ]
                dropped_non_usable_edge_pairs = len(raw_edge_queue) - len(edge_queue)
                provenance_b = f"upgrade_v3_stage_b:{model}:{EDGE_RULES_VERSION}"

                def _val_edge_b(job: TransportJob, parsed: dict[str, Any]) -> None:
                    entries = hydrate_and_validate_edge_output(
                        job=job,
                        parsed=parsed,
                        docs_by_key=docs_by_key,
                        profiles_by_key=migrated_by_key,
                        judged_at=today_str,
                        provenance=provenance_b,
                        strict_v3=True,
                    )
                    lrep = lint_and_firewall_edges(
                        entries=entries,
                        docs_by_key=docs_by_key,
                        profiles_by_key=migrated_by_key,
                        strict_v3=True,
                    )
                    if not lrep["passed"]:
                        raise ValueError(
                            f"Stage B edge lint failed in {job.job_id}: "
                            f"errors={lrep['all_errors'][:20]} warnings={lrep['blocking_warnings'][:20]}"
                        )

                edge_jobs = build_edge_jobs(
                    work_dir=work_dir,
                    stage_name="upgrade_edges_b",
                    planned_items=edge_queue,
                    docs_by_key=docs_by_key,
                    questions_by_key=ws_state["questions_by_key"],
                    drafts_by_key=ws_state["drafts_by_key"],
                    profiles_by_key=migrated_by_key,
                    model=model,
                    tmp_dir=tmp_dir,
                    edge_individual_drive_urls=effective_drive_urls,
                    symmetric_v3=True,
                )
                edge_outputs = rpv._execute_jobs(
                    jobs=edge_jobs,
                    batch_dir=work_dir,
                    provider=provider,
                    replay_dir=replay_dir,
                    allowed_roots=[work_dir / "public", w / "assets"],
                    forbidden_substrings=["private", "reference_answers_sealed"],
                    validate_parsed=_val_edge_b,
                    tool_caller=tool_caller,
                    gemini_lock_path=gemini_lock_path,
                    web_workers=effective_workers,
                    shared_web=shared_web if provider == "web" else None,
                )
                rejudged_edges: list[dict[str, Any]] = []
                for job in edge_jobs:
                    rejudged_edges.extend(
                        hydrate_and_validate_edge_output(
                            job=job,
                            parsed=edge_outputs[job.job_id],
                            docs_by_key=docs_by_key,
                            profiles_by_key=migrated_by_key,
                            judged_at=today_str,
                            provenance=provenance_b,
                            strict_v3=True,
                        )
                    )

                # Merge Stage A clean edges + Stage B rejudged edges (Stage B supersedes Stage A for same pair;
                # also drop any Stage A edges touching questions demoted to non-usable in Stage B1).
                stage_a_edges = read(stage_a_dir / "clean_edges_stage_a.json").get("entries") or []
                rejudged_pairs = {tuple(sorted((e["source_key"], e["target_key"]))) for e in rejudged_edges}
                merged_edges_map: dict[tuple[str, str, str, str], dict[str, Any]] = {}
                for e in stage_a_edges:
                    if e["source_key"] in all_non_usable_keys or e["target_key"] in all_non_usable_keys:
                        continue
                    if tuple(sorted((e["source_key"], e["target_key"]))) not in rejudged_pairs:
                        merged_edges_map[edge_logical_key(e)] = e
                use_v2_edge_schema = bool(v3_caps.get("cluster_aware_candidates"))
                for e in rejudged_edges:
                    row = e if use_v2_edge_schema else {k: v for k, v in e.items() if k not in ("directed", "origin", "inferred_from")}
                    merged_edges_map[edge_logical_key(row)] = row
                final_edges = sorted(merged_edges_map.values(), key=edge_logical_key)
                final_edges_path = stage_b_dir / "upgraded_edges_full.json"
                write(final_edges_path, payload(final_edges, edges=True, version=(2 if use_v2_edge_schema else 1)))

                # --- B3: Optional Stratified Blind-Audit Evaluation ---
                dropped_non_usable_blind_pairs = 0
                blind_report: dict[str, Any] = {"skipped": bool(skip_blind_audit)}
                if not skip_blind_audit:
                    raw_blind_items = list((queues.get("blind_audit_sample") or {}).get("edge_items") or [])
                    blind_items = [
                        it
                        for it in raw_blind_items
                        if it["source_key"] not in all_non_usable_keys
                        and it["target_key"] not in all_non_usable_keys
                    ]
                    dropped_non_usable_blind_pairs = len(raw_blind_items) - len(blind_items)
                    blind_jobs = build_edge_jobs(
                        work_dir=work_dir,
                        stage_name="upgrade_blind_audit",
                        planned_items=blind_items,
                        docs_by_key=docs_by_key,
                        questions_by_key=ws_state["questions_by_key"],
                        drafts_by_key=ws_state["drafts_by_key"],
                        profiles_by_key=migrated_by_key,
                        model=model,
                        tmp_dir=tmp_dir,
                        edge_individual_drive_urls=effective_drive_urls,
                        symmetric_v3=True,
                    )
                    if blind_jobs:
                        blind_outputs = rpv._execute_jobs(
                            jobs=blind_jobs,
                            batch_dir=work_dir,
                            provider=provider,
                            replay_dir=replay_dir,
                            allowed_roots=[work_dir / "public", w / "assets"],
                            forbidden_substrings=["private", "reference_answers_sealed"],
                            validate_parsed=_val_edge_b,
                            tool_caller=tool_caller,
                            gemini_lock_path=gemini_lock_path,
                            web_workers=effective_workers,
                            shared_web=shared_web if provider == "web" else None,
                        )
                        blind_judged: dict[tuple[str, str], str] = {}
                        for job in blind_jobs:
                            for e in hydrate_and_validate_edge_output(
                                job=job,
                                parsed=blind_outputs[job.job_id],
                                docs_by_key=docs_by_key,
                                profiles_by_key=migrated_by_key,
                                judged_at=today_str,
                                provenance=f"blind_audit:{model}",
                                strict_v3=True,
                            ):
                                blind_judged[tuple(sorted((e["source_key"], e["target_key"])))] = e["tier"]
                        post_b_tier_by_pair: dict[tuple[str, str], str] = {}
                        for fe in final_edges:
                            pair_k = tuple(sorted((fe["source_key"], fe["target_key"])))
                            # Prefer default tier if multiple scope rows exist for the pair.
                            prev_t = post_b_tier_by_pair.get(pair_k)
                            cur_t = str(fe.get("tier") or "")
                            if prev_t is None or (cur_t in ("equivalent", "variant") and prev_t not in ("equivalent", "variant")):
                                post_b_tier_by_pair[pair_k] = cur_t

                        def _score_against(ref_tiers: list[str], judged_tiers: list[str]) -> dict[str, Any]:
                            ex = tp = fp = fn = 0
                            for exp_t, got_t in zip(ref_tiers, judged_tiers):
                                if exp_t == got_t:
                                    ex += 1
                                exp_def = exp_t in ("equivalent", "variant")
                                got_def = got_t in ("equivalent", "variant")
                                if exp_def and got_def:
                                    tp += 1
                                elif exp_def and not got_def:
                                    fp += 1
                                elif not exp_def and got_def:
                                    fn += 1
                            p_val = tp / (tp + fp) if (tp + fp) else 1.0
                            r_val = tp / (tp + fn) if (tp + fn) else 1.0
                            return {
                                "exact_tier_agreement": round(ex / max(1, len(ref_tiers)), 4),
                                "default_tier_precision": round(p_val, 4),
                                "default_tier_recall": round(r_val, 4),
                                "default_tp": tp,
                                "default_fp": fp,
                                "default_fn": fn,
                            }

                        pre_b_tiers = [str(bi["expected_tier"]) for bi in blind_items]
                        post_b_tiers = [
                            post_b_tier_by_pair.get(tuple(sorted((bi["source_key"], bi["target_key"]))), str(bi["expected_tier"]))
                            for bi in blind_items
                        ]
                        got_tiers = [
                            blind_judged.get(tuple(sorted((bi["source_key"], bi["target_key"]))), "missing")
                            for bi in blind_items
                        ]
                        pre_metrics = _score_against(pre_b_tiers, got_tiers)
                        post_metrics = _score_against(post_b_tiers, got_tiers)
                        blind_report = {
                            "skipped": False,
                            "sample_count": len(blind_items),
                            **pre_metrics,
                            "vs_pre_stage_b": pre_metrics,
                            "vs_post_stage_b": post_metrics,
                            "pairs_changed_in_stage_b": sum(1 for a, b in zip(pre_b_tiers, post_b_tiers) if a != b),
                        }
                        write(stage_b_dir / "blind_audit_report.json", blind_report)

                # Validate & apply rejudged edges delta to W after deleting all prior conflicting
                # reverse & old-scope edges for every rejudged unordered pair (A, B).
                deleted_conflicting_prior_edges = 0
                if rejudged_edges:
                    deleted_conflicting_prior_edges = delete_pair_edges_on_clone(
                        ws=w,
                        unordered_pairs=rejudged_pairs,
                        expected_run_id=run_id,
                    )
                    rejudged_patch = stage_b_dir / "rejudged_edges_patch.json"
                    patch_rows = (
                        rejudged_edges
                        if use_v2_edge_schema
                        else [{k: v for k, v in e.items() if k not in ("directed", "origin", "inferred_from")} for e in rejudged_edges]
                    )
                    write(rejudged_patch, payload(patch_rows, edges=True, version=(2 if use_v2_edge_schema else 1)))
                    _, pre_b_edges_by_k = export_edges_map(ws=w, dest=stage_b_dir / "pre_b_edges.json", exe=exe, tmp_dir=tmp_dir)
                    imp_edges_rep = import_edges_twice_and_verify(
                        ws=w,
                        sidecar_path=rejudged_patch,
                        exe=exe,
                        tmp_dir=tmp_dir,
                        pre_edges_by_k=pre_b_edges_by_k,
                        allow_overwrite_existing=True,
                        expected_run_id=run_id,
                    )
                else:
                    imp_edges_rep = {"delta_count": 0, "roundtrip_verified": True}

                # Deterministic post-B2 V3 firewall sweep on W's live edges (catches older V2 edges
                # newly exposed by Stage B1's filled curriculum_nodes / corrected goals — 0 web calls).
                post_b_firewall_sweep: dict[str, Any] = {"repaired_count": 0, "actions": {}}
                if use_v2_edge_schema:
                    live_edges_after_b, live_edges_by_k = export_edges_map(
                        ws=w,
                        dest=stage_b_dir / "pre_firewall_sweep_edges.json",
                        exe=exe,
                        tmp_dir=tmp_dir,
                    )
                    sweep_rows, sweep_log = compute_v3_firewall_edge_repairs(
                        edges=live_edges_after_b,
                        profiles_by_key=migrated_by_key,
                        tag_prefix="stage_b",
                    )
                    if sweep_rows:
                        sweep_patch_path = stage_b_dir / "post_b_firewall_sweep_patch.json"
                        write(sweep_patch_path, payload(sweep_rows, edges=True, version=2))
                        write(stage_b_dir / "post_b_firewall_sweep_log.json", sweep_log)
                        sweep_imp_rep = import_edges_twice_and_verify(
                            ws=w,
                            sidecar_path=sweep_patch_path,
                            exe=exe,
                            tmp_dir=tmp_dir,
                            pre_edges_by_k=live_edges_by_k,
                            allow_overwrite_existing=True,
                            expected_run_id=run_id,
                        )
                        for sr in sweep_rows:
                            merged_edges_map[edge_logical_key(sr)] = sr
                        final_edges = sorted(merged_edges_map.values(), key=edge_logical_key)
                        write(final_edges_path, payload(final_edges, edges=True, version=2))
                        post_b_firewall_sweep = {
                            "repaired_count": len(sweep_rows),
                            "actions": dict(Counter(a for item in sweep_log for a in item["actions"])),
                            "import_roundtrip": sweep_imp_rep,
                        }

                post_b_audit: dict[str, Any] | None = None
                if v3_caps.get("audit_graph"):
                    post_b_audit = run_audit_graph(
                        ws=w,
                        dest=stage_b_dir / "post_stage_b_audit_graph.json",
                        exe=exe,
                        tmp_dir=tmp_dir,
                    )

                stage_b_summary = {
                    "status": "done",
                    "classify_audit_jobs": len(cls_jobs),
                    "attribution_audited_count": len(ready_audit_answers),
                    "b1_newly_non_usable_count": len(b1_newly_non_usable),
                    "b1_newly_non_usable_keys": sorted(b1_newly_non_usable),
                    "b1_non_usable_purge": b1_non_usable_purge,
                    "dropped_non_usable_edge_pairs": dropped_non_usable_edge_pairs,
                    "dropped_non_usable_blind_pairs": dropped_non_usable_blind_pairs,
                    "deleted_conflicting_prior_edges": deleted_conflicting_prior_edges,
                    "edge_rejudge_jobs": len(edge_jobs),
                    "rejudged_edge_count": len(rejudged_edges),
                    "total_final_edges": len(final_edges),
                    "edge_import_roundtrip": imp_edges_rep,
                    "post_b_firewall_sweep": post_b_firewall_sweep,
                    "blind_audit": blind_report,
                    "post_b_audit_exit": post_b_audit.get("exit_status") if post_b_audit else None,
                    "completed_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
                }
                write(stage_b_dir / "upgrade_report.json", stage_b_summary)
                manifest["stage_b"] = stage_b_summary
                manifest["state"] = "STAGE_B_DONE"
                _save_manifest(work_dir, manifest)
                return manifest
        except TransportBlockedError as exc:
            exit_exc = exc
            manifest["state"] = "BLOCKED"
            manifest["blocked_event"] = exc.event
            _save_manifest(work_dir, manifest)
            raise UpgradeHalt(str(exc), exit_code=10, state="BLOCKED", details={"blocked_event": exc.event}) from exc
        except TransportUnavailableError as exc:
            exit_exc = exc
            raise UpgradeHalt(str(exc), exit_code=3) from exc
        except StoreError as exc:
            exit_exc = exc
            raise UpgradeHalt(str(exc), exit_code=exc.exit_code, details=exc.details) from exc
        finally:
            try:
                verify_source_unchanged(source_snap)
            except Exception:
                if not isinstance(exit_exc, TransportBlockedError):
                    raise


# ---------------------------------------------------------------------------
# Stage C: Held-Out Incremental Course Benchmark
# ---------------------------------------------------------------------------

def _prune_edge_dictionaries_sql(db: sqlite3.Connection, tables: set[str]) -> None:
    """Prune orphaned recommendation_edge_bindings & recommendation_edge_provenances (mirrors Rust edges::prune_dictionaries)."""
    if "recommendation_edges" not in tables:
        return
    edge_cols = {r[1] for r in db.execute("PRAGMA table_info(recommendation_edges)").fetchall()}
    if (
        "recommendation_edge_bindings" in tables
        and "source_binding_id" in edge_cols
        and "target_binding_id" in edge_cols
    ):
        db.execute(
            "DELETE FROM recommendation_edge_bindings "
            "WHERE id NOT IN ("
            "  SELECT source_binding_id FROM recommendation_edges "
            "  UNION SELECT target_binding_id FROM recommendation_edges"
            ")"
        )
    if "recommendation_edge_provenances" in tables and "provenance_id" in edge_cols:
        db.execute(
            "DELETE FROM recommendation_edge_provenances "
            "WHERE id NOT IN (SELECT provenance_id FROM recommendation_edges)"
        )


def purge_stale_edge_bindings_on_clone(
    *,
    ws: Path,
    exp_by_key: dict[str, dict[str, Any]],
    expected_run_id: str,
    non_usable_keys: set[str] | None = None,
) -> dict[str, int]:
    """Delete edges & binding rows in marked clone W whose bindings are stale or touch non-usable profiles."""
    assert_marked_writable_ws(ws, expected_run_id=expected_run_id)
    db_path = Path(ws).resolve() / "bank.sqlite3"
    non_usable = non_usable_keys or set()
    with closing(sqlite3.connect(db_path)) as db:
        tables = {r[0] for r in db.execute("SELECT name FROM sqlite_master WHERE type='table'").fetchall()}
        if "recommendation_edge_bindings" not in tables or "recommendation_edges" not in tables:
            return {"stale_bindings_deleted": 0, "stale_edges_deleted": 0}
        stale_ids: list[int] = []
        for bid, sk, c_dig, a_raw in db.execute(
            "SELECT id, source_key, content_digest, asset_hashes FROM recommendation_edge_bindings"
        ).fetchall():
            sk_s = str(sk)
            exp = exp_by_key.get(sk_s)
            if exp is None or sk_s in non_usable:
                stale_ids.append(int(bid))
                continue
            try:
                ah = json.loads(a_raw) if isinstance(a_raw, str) else {}
            except Exception:
                ah = {}
            if str(c_dig) != str(exp.get("content_digest") or "") or ah != (exp.get("asset_hashes") or {}):
                stale_ids.append(int(bid))
        if not stale_ids:
            return {"stale_bindings_deleted": 0, "stale_edges_deleted": 0}
        deleted_edges = 0
        deleted_bindings = 0
        for i in range(0, len(stale_ids), 400):
            chunk = stale_ids[i : i + 400]
            ph = ",".join("?" for _ in chunk)
            cur_e = db.execute(
                f"DELETE FROM recommendation_edges WHERE source_binding_id IN ({ph}) OR target_binding_id IN ({ph})",
                (*chunk, *chunk),
            )
            deleted_edges += int(cur_e.rowcount or 0)
            cur_b = db.execute(f"DELETE FROM recommendation_edge_bindings WHERE id IN ({ph})", chunk)
            deleted_bindings += int(cur_b.rowcount or 0)
        _prune_edge_dictionaries_sql(db, tables)
        db.commit()
        db.execute("PRAGMA wal_checkpoint(TRUNCATE)")
        db.execute("PRAGMA journal_mode=DELETE")
        qc = db.execute("PRAGMA quick_check").fetchall()
        fk = db.execute("PRAGMA foreign_key_check").fetchall()
        if qc != [("ok",)] or fk:
            raise UpgradeHalt(f"Post-stale-purge DB check failed: quick_check={qc}, fk_errors={len(fk)}", exit_code=1)
        return {"stale_bindings_deleted": deleted_bindings, "stale_edges_deleted": deleted_edges}


def delete_pair_edges_on_clone(
    *,
    ws: Path,
    unordered_pairs: set[tuple[str, str]],
    expected_run_id: str,
) -> int:
    """Delete ALL prior edges (both directions & all scopes) in marked clone W for every unordered pair (A, B)."""
    assert_marked_writable_ws(ws, expected_run_id=expected_run_id)
    if not unordered_pairs:
        return 0
    pair_set = {tuple(sorted((str(a), str(b)))) for a, b in unordered_pairs}
    db_path = Path(ws).resolve() / "bank.sqlite3"
    with closing(sqlite3.connect(db_path)) as db:
        tables = {r[0] for r in db.execute("SELECT name FROM sqlite_master WHERE type='table'").fetchall()}
        if "recommendation_edges" not in tables:
            return 0
        cols = {r[1] for r in db.execute("PRAGMA table_info(recommendation_edges)").fetchall()}
        del_rowids: list[int] = []
        compact_schema = (
            "recommendation_edge_bindings" in tables
            and "source_binding_id" in cols
            and "target_binding_id" in cols
        )
        if compact_schema:
            sk_by_bid = {
                int(r[0]): str(r[1])
                for r in db.execute("SELECT id, source_key FROM recommendation_edge_bindings").fetchall()
            }
            for rowid, s_bid, t_bid in db.execute(
                "SELECT rowid, source_binding_id, target_binding_id FROM recommendation_edges"
            ).fetchall():
                sk = sk_by_bid.get(int(s_bid), "")
                tk = sk_by_bid.get(int(t_bid), "")
                if tuple(sorted((sk, tk))) in pair_set:
                    del_rowids.append(int(rowid))
        elif "source_key" in cols and "target_key" in cols:
            for rowid, sk, tk in db.execute(
                "SELECT rowid, source_key, target_key FROM recommendation_edges"
            ).fetchall():
                if tuple(sorted((str(sk), str(tk)))) in pair_set:
                    del_rowids.append(int(rowid))
        else:
            return 0

        if not del_rowids:
            return 0
        deleted = 0
        for i in range(0, len(del_rowids), 400):
            chunk = del_rowids[i : i + 400]
            ph = ",".join("?" for _ in chunk)
            cur = db.execute(f"DELETE FROM recommendation_edges WHERE rowid IN ({ph})", chunk)
            deleted += int(cur.rowcount or 0)
        if compact_schema:
            _prune_edge_dictionaries_sql(db, tables)
        db.commit()
        db.execute("PRAGMA wal_checkpoint(TRUNCATE)")
        db.execute("PRAGMA journal_mode=DELETE")
        qc = db.execute("PRAGMA quick_check").fetchall()
        fk = db.execute("PRAGMA foreign_key_check").fetchall()
        if qc != [("ok",)] or fk:
            raise UpgradeHalt(f"Post-pair-edge-delete DB check failed: quick_check={qc}, fk_errors={len(fk)}", exit_code=1)
        return deleted


def build_ws_minus_course(
    *,
    source_ws: Path,
    dest_ws: Path,
    holdout_course_id: str,
    originals_source_dir: Path | None = None,
) -> dict[str, Any]:
    """Safely clone source_ws -> dest_ws and surgically remove holdout_course_id questions/profiles/drafts/edges."""
    source_ws = Path(source_ws).resolve()
    dest_ws = Path(dest_ws).resolve()
    _assert_not_c_drive(dest_ws, "ws_minus_holdout")
    if dest_ws.exists():
        shutil.rmtree(dest_ws)
    dest_ws.mkdir(parents=True, exist_ok=True)

    # Copy SQLite via online backup API into DELETE mode + copy assets (+ originals for course import recovery backup).
    src_uri = (source_ws / "bank.sqlite3").as_uri() + "?mode=ro"
    with closing(sqlite3.connect(src_uri, uri=True)) as src_conn:
        with closing(sqlite3.connect(dest_ws / "bank.sqlite3")) as dst_conn:
            src_conn.backup(dst_conn)
    if (source_ws / "assets").is_dir():
        shutil.copytree(source_ws / "assets", dest_ws / "assets")
    orig_src = (
        (source_ws / "originals")
        if (source_ws / "originals").is_dir()
        else (Path(originals_source_dir) if originals_source_dir and Path(originals_source_dir).is_dir() else None)
    )
    if orig_src is not None:
        shutil.copytree(orig_src, dest_ws / "originals")

    with closing(sqlite3.connect(dest_ws / "bank.sqlite3")) as db:
        db.execute("PRAGMA foreign_keys=ON")
        rows = db.execute(
            "SELECT id, source_key FROM questions WHERE json_extract(payload, '$.course_id') = ?",
            (holdout_course_id,),
        ).fetchall()
        if not rows:
            raise UpgradeHalt(f"Holdout course_id {holdout_course_id!r} not found in {source_ws}", exit_code=2)
        qids = [int(r[0]) for r in rows]
        skeys = [str(r[1]) for r in rows]
        tables = {r[0] for r in db.execute("SELECT name FROM sqlite_master WHERE type='table'").fetchall()}

        q_ph = ",".join("?" for _ in qids)
        k_ph = ",".join("?" for _ in skeys)
        if "recommendation_edges" in tables:
            cols = {r[1] for r in db.execute("PRAGMA table_info(recommendation_edges)").fetchall()}
            if "recommendation_edge_bindings" in tables and "source_binding_id" in cols and "target_binding_id" in cols:
                bids = [
                    int(r[0])
                    for r in db.execute(
                        f"SELECT id FROM recommendation_edge_bindings WHERE source_key IN ({k_ph})",
                        skeys,
                    ).fetchall()
                ]
                if bids:
                    for i in range(0, len(bids), 400):
                        b_chunk = bids[i : i + 400]
                        b_ph = ",".join("?" for _ in b_chunk)
                        db.execute(
                            f"DELETE FROM recommendation_edges WHERE source_binding_id IN ({b_ph}) OR target_binding_id IN ({b_ph})",
                            (*b_chunk, *b_chunk),
                        )
                        db.execute(f"DELETE FROM recommendation_edge_bindings WHERE id IN ({b_ph})", b_chunk)
                _prune_edge_dictionaries_sql(db, tables)
            elif "source_key" in cols and "target_key" in cols:
                db.execute(
                    f"DELETE FROM recommendation_edges WHERE source_key IN ({k_ph}) OR target_key IN ({k_ph})",
                    (*skeys, *skeys),
                )
        for tbl in ("retrieval_profiles", "solution_drafts", "recommendation_feedback"):
            if tbl in tables:
                db.execute(f"DELETE FROM {tbl} WHERE id IN ({k_ph})", skeys)
        if "datasets" in tables:
            db.execute("DELETE FROM datasets WHERE id = ?", (holdout_course_id,))
        for tbl in ("mistakes", "question_documents", "question_postings", "question_formulas", "question_curriculum", "question_assets", "question_pages"):
            if tbl in tables:
                cols = {r[1] for r in db.execute(f"PRAGMA table_info({tbl})").fetchall()}
                if "question_id" in cols:
                    db.execute(f"DELETE FROM {tbl} WHERE question_id IN ({q_ph})", qids)
        db.execute(f"DELETE FROM questions WHERE id IN ({q_ph})", qids)
        # Clear rebuildable cluster/projection tables & invalidate workspace_meta.projection_version
        # so Rust Workspace::open rebuilds V3 projections & equivalence clusters cleanly (no dead holdout medoids).
        for tbl in ("cluster_quotient_edges", "cluster_members", "question_clusters", "projection_state"):
            if tbl in tables:
                db.execute(f"DELETE FROM {tbl}")
        if "workspace_meta" in tables:
            db.execute("DELETE FROM workspace_meta WHERE key = 'projection_version'")
        db.commit()
        db.execute("PRAGMA wal_checkpoint(TRUNCATE)")
        db.execute("PRAGMA journal_mode=DELETE")
        qc = db.execute("PRAGMA quick_check").fetchall()
        fk = db.execute("PRAGMA foreign_key_check").fetchall()
        if qc != [("ok",)] or fk:
            raise UpgradeHalt(f"ws_minus_holdout integrity check failed: quick_check={qc}, fk={len(fk)}", exit_code=1)

    return {
        "ws_minus_holdout": str(dest_ws),
        "holdout_course_id": holdout_course_id,
        "removed_question_count": len(qids),
        "removed_source_keys": sorted(skeys),
        "post_counts": inspect_db_counts(dest_ws / "bank.sqlite3"),
    }


def cmd_stage_c(
    *,
    work_dir: Path,
    holdout_zip: Path,
    holdout_course_id: str = DEFAULT_HOLDOUT_COURSE_ID,
    provider: str = "replay",
    replay_dir: Path | None = None,
    model: str = DEFAULT_MODEL,
    web_scopes: list[str] | None = None,
    workers: int | None = None,
    judged_at: str | None = None,
    tool_caller=None,
    compiler_fn=None,
    gemini_lock_path: Path = GEMINI_LOCK,
    until_stage: str | None = None,
) -> dict[str, Any]:
    """Run held-out incremental course benchmark using upgraded `run_package_v2 --v3-mode` and compare vs baseline."""
    work_dir = Path(work_dir).resolve()
    manifest = read(_manifest_path(work_dir))
    source_snap = manifest["source_snapshot"]
    w = Path(manifest["w"])
    exe = Path(manifest["exe"]["resolved_path"])
    stage_c_dir = work_dir / "stage_c"
    stage_c_dir.mkdir(parents=True, exist_ok=True)

    ws_minus_dir = stage_c_dir / f"ws_minus_{holdout_course_id}"
    bench_batch_dir = stage_c_dir / f"bench_{holdout_course_id}"
    if not ws_minus_dir.exists():
        minus_info = build_ws_minus_course(
            source_ws=w,
            dest_ws=ws_minus_dir,
            holdout_course_id=holdout_course_id,
            originals_source_dir=Path(manifest["base_data_dir"]) / "originals",
        )
        write(stage_c_dir / "ws_minus_info.json", minus_info)
    else:
        minus_info = read(stage_c_dir / "ws_minus_info.json")

    t0 = time.monotonic()
    if not (bench_batch_dir / "manifest.json").is_file():
        rpv.cmd_plan(
            mode="package",
            batch_dir=bench_batch_dir,
            base_data_dir=ws_minus_dir,
            zip_path=holdout_zip,
            exe_path=exe,
            allow_stale_exe=bool(manifest["exe"].get("stale_against_sources", False)),
            top_k=12,
        )

    bench_manifest = rpv.cmd_run(
        batch_dir=bench_batch_dir,
        provider=provider,
        replay_dir=replay_dir,
        model=model,
        web_scopes=web_scopes,
        workers=workers,
        until_stage=until_stage,
        judged_at=judged_at,
        tool_caller=tool_caller,
        compiler_fn=compiler_fn,
        gemini_lock_path=gemini_lock_path,
        v3_mode=True,
    )
    elapsed = round(time.monotonic() - t0, 2)

    # Count actual jobs executed across stages in bench_batch_dir.
    stages = bench_manifest.get("stages") or {}
    solve_jobs = len(read(bench_batch_dir / "batches/manifest.json")) if (bench_batch_dir / "batches/manifest.json").is_file() else 0
    verify_jobs = (
        int(read(bench_batch_dir / "private/verify_jobs/verify_plan.json").get("job_count", 0))
        if (bench_batch_dir / "private/verify_jobs/verify_plan.json").is_file()
        else 0
    )
    cls_jobs = int((stages.get("classify") or {}).get("classify_jobs", 0))
    edge_jobs = int((stages.get("judge_remaining") or {}).get("total_web_edge_jobs", 0))
    total_v3_calls = solve_jobs + verify_jobs + cls_jobs + edge_jobs
    baseline_calls = DEC18_WEEK16_BASELINE["calls_total"]
    reduction_pct = round((1.0 - total_v3_calls / baseline_calls) * 100.0, 2) if baseline_calls else 0.0

    report = {
        "schema_version": UPGRADE_SCHEMA_VERSION,
        "holdout_course_id": holdout_course_id,
        "holdout_zip": str(Path(holdout_zip).resolve()),
        "removed_question_count": minus_info["removed_question_count"],
        "bench_state": bench_manifest.get("state"),
        "wall_seconds": elapsed,
        "v3_calls": {
            "solve": solve_jobs,
            "verify_ref": verify_jobs,
            "classify_audit": cls_jobs,
            "edges_v3": edge_jobs,
            "total": total_v3_calls,
        },
        "baseline_dec18_week16": DEC18_WEEK16_BASELINE,
        "call_reduction_pct": reduction_pct,
        "classify_triage": (stages.get("classify") or {}).get("triage_stats") or {},
        "edge_recall_counts": (stages.get("recall") or {}).get("counts") or {},
        "edge_cluster_expansion": stages.get("mirror") or {},
    }
    write(stage_c_dir / "benchmark_report.json", report)
    manifest["stage_c"] = report
    if bench_manifest.get("state") == "PUBLISHED":
        manifest["state"] = "BENCHMARK_DONE"
    _save_manifest(work_dir, manifest)
    verify_source_unchanged(source_snap)
    return report


def cmd_status(*, work_dir: Path) -> dict[str, Any]:
    m = read(_manifest_path(work_dir))
    return {
        "run_id": m["run_id"],
        "state": m.get("state"),
        "blocked_event": m.get("blocked_event"),
        "stage_a_queues": (m.get("stage_a") or {}).get("queue_counts"),
        "stage_a_est_web_jobs": (m.get("stage_a") or {}).get("estimated_web_jobs"),
        "stage_b_status": (m.get("stage_b") or {}).get("status"),
        "stage_c_state": (m.get("stage_c") or {}).get("bench_state"),
    }


def build_parser() -> argparse.ArgumentParser:
    ap = argparse.ArgumentParser(description=__doc__)
    sub = ap.add_subparsers(dest="command", required=True)

    pa = sub.add_parser("stage-a", help="Clone DB, run deterministic V3 migration & firewalls, emit Stage B surgical queues")
    pa.add_argument("--work-dir", type=Path, required=True)
    pa.add_argument("--base-data-dir", type=Path, default=DEFAULT_BASE_DATA_DIR)
    pa.add_argument("--exe", type=Path)
    pa.add_argument("--allow-stale-exe", action="store_true")
    pa.add_argument("--migration-map", type=Path, default=DEFAULT_MIGRATION_MAP_PATH)
    pa.add_argument("--historical-db", type=Path, default=DEFAULT_HISTORICAL_DB_PATH)
    pa.add_argument("--triage-dir", type=Path)
    pa.add_argument("--priority", choices=("p0", "p0+p1", "all"), default="p0+p1")
    pa.add_argument("--blind-sample-size", type=int, default=60)
    pa.add_argument("--max-boilerplate-fn-suspects", type=int, default=120)
    pa.add_argument("--no-apply-local", action="store_true")

    pb = sub.add_parser("stage-b", help="Run Stage B surgical Gemini web judging & post-upgrade Rust verification")
    pb.add_argument("--work-dir", type=Path, required=True)
    pb.add_argument("--provider", choices=("replay", "web"), default="replay")
    pb.add_argument("--replay-dir", type=Path)
    pb.add_argument("--model", default=DEFAULT_MODEL)
    pb.add_argument("--web-scope", help="Comma-separated outbound authorization scopes (e.g. old,audit)")
    pb.add_argument("--workers", type=int, choices=tuple(range(1, rpv.MAX_WEB_WORKERS + 1)), default=rpv.default_web_workers())
    pb.add_argument("--ack-blocked", help="Acknowledge blocked event_id after restoring access")
    pb.add_argument("--judged-at")
    pb.add_argument("--skip-blind-audit", action="store_true")
    pb.add_argument("--triage-dir", type=Path)

    pc = sub.add_parser("stage-c", help="Run held-out incremental course benchmark vs Dec 18 baseline")
    pc.add_argument("--work-dir", type=Path, required=True)
    pc.add_argument("--holdout-zip", type=Path, default=DEFAULT_HOLDOUT_ZIP_PATH)
    pc.add_argument("--holdout-course-id", default=DEFAULT_HOLDOUT_COURSE_ID)
    pc.add_argument("--provider", choices=("replay", "web"), default="replay")
    pc.add_argument("--replay-dir", type=Path)
    pc.add_argument("--model", default=DEFAULT_MODEL)
    pc.add_argument("--web-scope")
    pc.add_argument("--workers", type=int, choices=tuple(range(1, rpv.MAX_WEB_WORKERS + 1)), default=rpv.default_web_workers())
    pc.add_argument("--judged-at")
    pc.add_argument("--until", dest="until_stage")

    ps = sub.add_parser("status", help="Inspect upgrade_bank_v3 checkpoint status")
    ps.add_argument("--work-dir", type=Path, required=True)
    return ap


def main(argv: list[str] | None = None) -> int:
    ap = build_parser()
    args = ap.parse_args(argv)
    try:
        if args.command == "stage-a":
            res = cmd_stage_a(
                work_dir=args.work_dir,
                base_data_dir=args.base_data_dir,
                exe_path=args.exe,
                allow_stale_exe=args.allow_stale_exe,
                migration_map_path=args.migration_map,
                historical_db_path=args.historical_db,
                triage_dir=args.triage_dir,
                triage_priority=args.priority,
                blind_sample_size=args.blind_sample_size,
                max_boilerplate_fn_suspects=args.max_boilerplate_fn_suspects,
                apply_local_to_w=not args.no_apply_local,
            )
        elif args.command == "stage-b":
            scopes = args.web_scope.split(",") if args.web_scope else None
            res = cmd_stage_b(
                work_dir=args.work_dir,
                provider=args.provider,
                replay_dir=args.replay_dir,
                model=args.model,
                web_scopes=scopes,
                workers=args.workers,
                ack_blocked=args.ack_blocked,
                judged_at=args.judged_at,
                skip_blind_audit=args.skip_blind_audit,
                triage_dir=args.triage_dir,
            )
        elif args.command == "stage-c":
            scopes = args.web_scope.split(",") if args.web_scope else None
            res = cmd_stage_c(
                work_dir=args.work_dir,
                holdout_zip=args.holdout_zip,
                holdout_course_id=args.holdout_course_id,
                provider=args.provider,
                replay_dir=args.replay_dir,
                model=args.model,
                web_scopes=scopes,
                workers=args.workers,
                judged_at=args.judged_at,
                until_stage=args.until_stage,
            )
        elif args.command == "status":
            res = cmd_status(work_dir=args.work_dir)
        else:
            raise UpgradeHalt(f"Unknown command: {args.command}", exit_code=2)
        print(json.dumps(res, ensure_ascii=False, indent=2))
        return 0
    except UpgradeHalt as exc:
        print(
            json.dumps(
                {"ok": False, "exit_code": exc.exit_code, "state": exc.state, "error": str(exc), "details": exc.details},
                ensure_ascii=False,
                indent=2,
            ),
            file=sys.stderr,
        )
        return exc.exit_code
    except StoreError as exc:
        print(
            json.dumps({"ok": False, "exit_code": exc.exit_code, "error": str(exc), "details": exc.details}, ensure_ascii=False, indent=2),
            file=sys.stderr,
        )
        return exc.exit_code
    except Exception as exc:
        print(json.dumps({"ok": False, "exit_code": 1, "error": str(exc)}, ensure_ascii=False, indent=2), file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
