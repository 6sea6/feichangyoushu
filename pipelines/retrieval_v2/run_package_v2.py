"""Unified resumable CLI orchestrator for general course-package Retrieval V2 enrichment
(blind-solve answers, per-figure TikZ visual gate, dynamic V2 classification, and
full-bank-attached bidirectional recommendation edges) plus existing-package `edges-only` repair.

Always operates strictly on isolated clones B0/W under --batch-dir; never mutates --base-data-dir.
"""
from __future__ import annotations

import argparse
from collections import Counter
from collections.abc import Mapping
from contextlib import ExitStack
import hashlib
import importlib
import json
import os
from pathlib import Path
import sys
import time
from typing import Any

from common import (
    BINDINGS,
    GEMINI_LOCK,
    PIPE,
    digest,
    init_runtime,
    lock,
    payload,
    read,
    write,
)
from package_content import (
    RULES_VERSION,
    build_classify_jobs,
    build_manual_compare_template,
    build_solve_jobs,
    build_verify_jobs,
    canonical_json_sha256,
    compare_question_reference,
    freeze_blind_outputs,
    hydrate_and_validate_classification,
    parse_verify_output,
    reduce_question_verdict,
    run_preflight_audit,
    triage_attribution_with_preclassify,
    validate_and_index_manual_compare,
)
from package_edges import (
    DEFAULT_EDGE_INDIVIDUAL_DRIVE_URL_THRESHOLD,
    EDGE_RULES_VERSION,
    apply_mirrors_for_plan_b,
    build_directed_edge_plan,
    build_dual_edge_deliverables,
    build_edge_jobs,
    build_v3_cluster_edge_plan,
    edge_logical_key,
    expand_v3_cluster_decisions,
    hydrate_and_validate_edge_output,
    lint_and_firewall_edges,
    prepare_bidirectional_plan,
)
from package_store import (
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
    inspect_snapshot_chunked,
    probe_exe_capabilities,
    read_all_questions_and_enrichment,
    read_curriculum_nodes_from_ws,
    reconcile_course_import,
    resolve_exe,
    run_audit_graph,
    run_candidates_full,
    run_candidates_v3,
    run_course_import,
    run_course_preview,
    run_preclassify,
    select_existing_keys,
    strict_validate_sidecar,
    verify_source_unchanged,
)
from prepare_package_batch import prepare_batch, validate_ready_batch
from web_runner import (
    CONCURRENT_POLL_SLEEP,
    DEFAULT_MODEL,
    MAX_ATTACHMENTS,
    MAX_DRIVE_URL_ATTACHMENTS,
    ReplayTransport,
    TransportBlockedError,
    TransportJob,
    TransportUnavailableError,
    WebGeminiTransport,
    is_drive_enabled,
    resolve_gemini_mcp_env,
)

MANIFEST_SCHEMA_VERSION = 1
MAX_WEB_WORKERS = 6


def default_web_workers(
    *,
    env: Mapping[str, str] | None = None,
    mcp_config_path: Path | None = None,
) -> int:
    """Default to 3 concurrent workers (proven zero-block pacing; --workers 4 remains opt-in)."""
    _ = resolve_gemini_mcp_env(base_env=env, mcp_config_path=mcp_config_path)
    return 3


def default_edge_individual_drive_urls(
    *,
    env: Mapping[str, str] | None = None,
    mcp_config_path: Path | None = None,
) -> bool:
    """Default edge_individual_drive_urls ON whenever GEMINI_MCP_DRIVE_MODE=always (with Drive remote active)."""
    resolved = resolve_gemini_mcp_env(base_env=env, mcp_config_path=mcp_config_path)
    return is_drive_enabled(resolved) and str(resolved.get("GEMINI_MCP_DRIVE_MODE") or "").strip().lower() == "always"


DEFAULT_WEB_WORKERS = default_web_workers()

_mod02b = importlib.import_module("02b_prepare_tikz_groups")
_mod02c = importlib.import_module("02c_embed_wave_tikz")


class PipelineHalt(RuntimeError):
    """Structured pipeline halt with exact CLI exit code."""

    def __init__(self, message: str, *, exit_code: int, state: str | None = None, details: dict[str, Any] | None = None):
        super().__init__(message)
        self.exit_code = exit_code
        self.state = state
        self.details = details or {}


def _batch_lock_path(batch_dir: Path) -> Path:
    return Path(batch_dir).resolve() / ".package_v2_batch.lock"


def _manifest_path(batch_dir: Path) -> Path:
    return Path(batch_dir).resolve() / "manifest.json"


def _save_manifest(batch_dir: Path, manifest: dict[str, Any]) -> None:
    manifest["updated_at"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    write(_manifest_path(batch_dir), manifest)


def _new_run_id(mode: str) -> str:
    ts = time.strftime("%Y%m%dT%H%M%SZ", time.gmtime())
    entropy = hashlib.sha256(f"{ts}|{os.getpid()}|{time.monotonic_ns()}".encode("utf-8")).hexdigest()[:8]
    return f"{mode}_{ts}_{entropy}"


def _verify_manifest_exe(manifest: dict[str, Any]) -> Path:
    exe_info = manifest["exe"]
    exe_path = Path(exe_info["resolved_path"])
    if not exe_path.is_file():
        raise PipelineHalt(f"Pinned EXE missing: {exe_path}", exit_code=3)
    cur_sha = digest(exe_path)
    if cur_sha != exe_info["sha256"]:
        raise PipelineHalt(
            f"Pinned EXE SHA-256 changed since plan ({cur_sha[:12]} != {exe_info['sha256'][:12]}); "
            f"start a fresh plan instead of resuming",
            exit_code=3,
        )
    return exe_path


class _SharedWebRunner:
    """Hold one WebGeminiTransport and lazily open one persistent MCP session across all stages in a run."""

    def __init__(
        self,
        *,
        lock_path: Path,
        workers: int = DEFAULT_WEB_WORKERS,
        tool_caller=None,
        max_files: int | None = None,
    ) -> None:
        self.workers = max(1, min(MAX_WEB_WORKERS, int(workers)))
        self.transport = WebGeminiTransport(
            lock_path=lock_path,
            workers=self.workers,
            min_pace_seconds=0.0 if tool_caller is not None else None,
            upload_spacing=0.0 if tool_caller is not None else None,
            poll_sleep=0.0 if tool_caller is not None else CONCURRENT_POLL_SLEEP,
            tool_caller=tool_caller,
            max_files=max_files,
        )
        self._stack: ExitStack | None = None

    def __enter__(self) -> "_SharedWebRunner":
        self._stack = ExitStack()
        return self

    def __exit__(self, exc_type, exc, tb) -> None:
        if self._stack is not None:
            stack = self._stack
            self._stack = None
            stack.close()

    def run_jobs(
        self,
        jobs: list[TransportJob],
        *,
        jobs_root: Path,
        allowed_roots: list[Path] | None = None,
        forbidden_substrings: list[str] | None = None,
        validate_parsed=None,
    ) -> dict[str, dict[str, Any]]:
        if not jobs:
            return {}
        cached, pending = self.transport.partition_cached_jobs(
            jobs,
            jobs_root=jobs_root,
            validate_parsed=validate_parsed,
        )
        if not pending:
            return cached
        if self._stack is not None and not self.transport._session_active:
            models = list(dict.fromkeys(j.model for j in pending))
            self._stack.enter_context(self.transport.session(jobs_root=jobs_root, models=models))
        return self.transport.run_jobs(
            jobs,
            jobs_root=jobs_root,
            allowed_roots=allowed_roots,
            forbidden_substrings=forbidden_substrings,
            validate_parsed=validate_parsed,
        )


def _execute_jobs(
    *,
    jobs: list[TransportJob],
    batch_dir: Path,
    provider: str,
    replay_dir: Path | None,
    allowed_roots: list[Path],
    forbidden_substrings: list[str],
    validate_parsed=None,
    tool_caller=None,
    gemini_lock_path: Path = GEMINI_LOCK,
    web_workers: int = DEFAULT_WEB_WORKERS,
    shared_web: _SharedWebRunner | None = None,
) -> dict[str, dict[str, Any]]:
    if not jobs:
        return {}
    jobs_root = batch_dir / "private/jobs"
    jobs_root.mkdir(parents=True, exist_ok=True)
    if provider == "replay":
        if replay_dir is None:
            raise PipelineHalt(
                f"Provider is 'replay' but --replay-dir was not supplied (needed for stage {jobs[0].stage})",
                exit_code=2,
            )
        rt = ReplayTransport(replay_dir)
        out: dict[str, dict[str, Any]] = {}
        for job in jobs:
            jdir = jobs_root / job.stage / job.job_id
            jdir.mkdir(parents=True, exist_ok=True)
            parsed = rt.execute_job(
                job,
                job_dir=jdir,
                allowed_roots=allowed_roots,
                forbidden_substrings=forbidden_substrings,
            )
            if validate_parsed is not None:
                validate_parsed(job, parsed)
            out[job.job_id] = parsed
        return out
    if provider == "web":
        if shared_web is not None:
            return shared_web.run_jobs(
                jobs,
                jobs_root=jobs_root,
                allowed_roots=allowed_roots,
                forbidden_substrings=forbidden_substrings,
                validate_parsed=validate_parsed,
            )
        wt = WebGeminiTransport(
            lock_path=gemini_lock_path,
            workers=max(1, min(MAX_WEB_WORKERS, int(web_workers))),
            min_pace_seconds=0.0 if tool_caller is not None else None,
            upload_spacing=0.0 if tool_caller is not None else None,
            poll_sleep=0.0 if tool_caller is not None else CONCURRENT_POLL_SLEEP,
            tool_caller=tool_caller,
        )
        return wt.run_jobs(
            jobs,
            jobs_root=jobs_root,
            allowed_roots=allowed_roots,
            forbidden_substrings=forbidden_substrings,
            validate_parsed=validate_parsed,
        )
    raise PipelineHalt(
        f"Provider {provider!r} requires manual drop-in outputs; use --provider replay with prepared outputs or --provider web",
        exit_code=20,
    )


def _table_semantic_snapshot(ws: Path) -> dict[str, str]:
    """Hash questions, retrieval_profiles, and solution_drafts semantically (for edges-only non-mutation proof)."""
    state = read_all_questions_and_enrichment(ws)
    return {
        "questions_sha256": canonical_json_sha256(state["questions_by_key"]),
        "profiles_sha256": canonical_json_sha256(state["profiles_by_key"]),
        "drafts_sha256": canonical_json_sha256(state["drafts_by_key"]),
    }


# ---------------------------------------------------------------------------
# Subcommand: plan
# ---------------------------------------------------------------------------

def cmd_plan(
    *,
    mode: str,
    batch_dir: Path,
    base_data_dir: Path = DEFAULT_BASE_DATA_DIR,
    zip_path: Path | None = None,
    course_id: str | None = None,
    existing_source_keys: Path | None = None,
    exe_path: Path | None = None,
    allow_stale_exe: bool = False,
    top_k: int = 12,
    use_incoming: list[str] | None = None,
    allow_overwrite_existing_edges: bool = False,
    require_full_coverage: bool = False,
) -> dict[str, Any]:
    if mode not in ("package", "edges-only"):
        raise PipelineHalt(f"Invalid mode: {mode!r}", exit_code=2)
    if mode == "package":
        if zip_path is None:
            raise PipelineHalt("--mode package requires --zip", exit_code=2)
        if course_id is not None or existing_source_keys is not None:
            raise PipelineHalt("--mode package forbids --course-id / --existing-source-keys", exit_code=2)
    else:
        if zip_path is not None or use_incoming:
            raise PipelineHalt("--mode edges-only forbids --zip and --use-incoming", exit_code=2)
        if bool(course_id) == bool(existing_source_keys):
            raise PipelineHalt("--mode edges-only requires exactly one of --course-id or --existing-source-keys", exit_code=2)

    batch_dir = Path(batch_dir).resolve()
    if _manifest_path(batch_dir).exists():
        raise PipelineHalt(f"Batch directory already initialized: {batch_dir}", exit_code=2)

    tmp_dir = init_runtime(batch_dir / "tmp")
    private_dir = batch_dir / "private"
    public_dir = batch_dir / "public"
    publish_dir = batch_dir / "publish"
    for d in (private_dir, public_dir, publish_dir):
        d.mkdir(parents=True, exist_ok=True)

    run_id = _new_run_id(mode)
    exe_info = resolve_exe(exe_path, allow_stale_exe=allow_stale_exe)
    exe = Path(exe_info["resolved_path"])

    with lock(_batch_lock_path(batch_dir), legacy_init=False, metadata={"run_id": run_id, "cmd": "plan"}):
        clone_info = clone_workspace_to_b0_and_w(
            base_data_dir=base_data_dir,
            batch_dir=batch_dir,
            tmp_dir=tmp_dir,
            run_id=run_id,
            copy_originals=(mode == "package"),
        )
        source_snap = clone_info["source_snapshot"]
        b0 = Path(clone_info["b0"])
        w = Path(clone_info["w"])

        try:
            ensure_clone_projection_current(ws=w, exe=exe, tmp_dir=tmp_dir, expected_run_id=run_id)
            probe_info = probe_exe_capabilities(exe=exe, probe_ws=w, mode=mode, tmp_dir=tmp_dir)
            pre_edges_list, pre_edges_by_k = export_edges_map(
                ws=w,
                dest=private_dir / "baseline_edges_e0.json",
                exe=exe,
                tmp_dir=tmp_dir,
            )

            manifest: dict[str, Any] = {
                "schema_version": MANIFEST_SCHEMA_VERSION,
                "run_id": run_id,
                "mode": mode,
                "rules_version": RULES_VERSION,
                "edge_rules_version": EDGE_RULES_VERSION,
                "created_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
                "batch_dir": str(batch_dir),
                "tmp_dir": str(tmp_dir),
                "base_data_dir": clone_info["base_data_dir"],
                "b0": str(b0),
                "w": str(w),
                "b0_bank_sha256": clone_info["b0_bank_sha256"],
                "baseline_stats": clone_info["b0_stats"],
                "baseline_edge_count": len(pre_edges_list),
                "source_snapshot": source_snap,
                "exe": exe_info,
                "exe_probe": probe_info,
                "top_k": top_k,
                "allow_overwrite_existing_edges": allow_overwrite_existing_edges,
                "require_full_coverage": require_full_coverage,
                "selector": {
                    "zip": str(Path(zip_path).resolve()) if zip_path else None,
                    "zip_sha256": digest(zip_path) if zip_path else None,
                    "course_id": course_id,
                    "existing_source_keys": str(Path(existing_source_keys).resolve()) if existing_source_keys else None,
                },
                "blocked_event": None,
                "stages": {},
            }

            if mode == "package":
                assert zip_path is not None
                preview_rep = run_course_preview(
                    zip_path=zip_path,
                    ws=w,
                    report_path=private_dir / "course_preview.json",
                    exe=exe,
                    expected_run_id=run_id,
                )
                conflicts = [c for c in preview_rep.get("changes") or [] if c.get("kind") == "conflict"]
                unresolved_conflicts = [c["key"] for c in conflicts if c["key"] not in set(use_incoming or [])]
                if unresolved_conflicts:
                    manifest["state"] = "DECISION_REQUIRED"
                    manifest["decision_blockers"] = [
                        {"code": "course_import_conflict", "source_keys": unresolved_conflicts}
                    ]
                    _save_manifest(batch_dir, manifest)
                    raise PipelineHalt(
                        f"Course import preview reported {len(unresolved_conflicts)} conflict(s): {unresolved_conflicts[:10]}",
                        exit_code=21,
                        state="DECISION_REQUIRED",
                        details={"conflicts": unresolved_conflicts},
                    )

                # Capture pre-import native export on W (before course import mutates W) so frozen B0 stays untouched.
                b0_state = read_all_questions_and_enrichment(b0)
                preview_keys = [c["key"] for c in preview_rep.get("changes") or []]
                existing_before_ids = [
                    b0_state["questions_by_key"][k]["id"]
                    for k in preview_keys
                    if k in b0_state["questions_by_key"]
                ]
                before_export_doc = (
                    export_questions_chunked(
                        ws=w,
                        ids=existing_before_ids,
                        dest=private_dir / "before_course_export.json",
                        exe=exe,
                        tmp_dir=tmp_dir,
                    )
                    if existing_before_ids
                    else None
                )

                apply_rep = run_course_import(
                    zip_path=zip_path,
                    ws=w,
                    report_path=private_dir / "course_apply.json",
                    exe=exe,
                    use_incoming=use_incoming,
                    expected_run_id=run_id,
                )
                reconciled = reconcile_course_import(
                    b0=b0,
                    w=w,
                    preview_report=preview_rep,
                    apply_report=apply_rep,
                    exe=exe,
                    tmp_dir=tmp_dir,
                    private_dir=private_dir,
                    before_export_doc=before_export_doc,
                )
                write(private_dir / "course_reconciled.json", reconciled)
                manifest["course_reconciled_counts"] = reconciled["counts"]
                manifest["selected_keys"] = [x["source_key"] for x in reconciled["items"]]
                manifest["enrichment_keys"] = [x["source_key"] for x in reconciled["items"] if x["needs_enrichment"]]
                manifest["changed_evidence_keys"] = [
                    x["source_key"] for x in reconciled["items"] if x["content_changed"] or x["answer_digest_changed"]
                ]
                manifest["existing_changed_evidence_keys"] = [
                    x["source_key"]
                    for x in reconciled["items"]
                    if (not x["is_new"]) and (x["content_changed"] or x["answer_digest_changed"])
                ]
                manifest["target_keys_sha256"] = canonical_json_sha256(manifest["selected_keys"])

                if reconciled["decision_blockers"]:
                    manifest["state"] = "DECISION_REQUIRED"
                    manifest["decision_blockers"] = reconciled["decision_blockers"]
                    _save_manifest(batch_dir, manifest)
                    raise PipelineHalt(
                        f"Protected teacher draft conflict on {len(reconciled['decision_blockers'])} item(s)",
                        exit_code=21,
                        state="DECISION_REQUIRED",
                        details={"blockers": reconciled["decision_blockers"]},
                    )

                curr_info = read_curriculum_nodes_from_ws(w)
                write(private_dir / "curriculum_nodes_dynamic.json", curr_info)
                manifest["curriculum_nodes_sha256"] = curr_info["nodes_sha256"]
                manifest["curriculum_nodes_count"] = curr_info["count"]

                # Prepare blind-solve batches for items needing enrichment.
                if manifest["enrichment_keys"]:
                    meta_by_key = {
                        x["source_key"]: {
                            "question_type": x["question_type"],
                            "chapter": x["chapter"],
                            "lesson": x["lesson"],
                        }
                        for x in reconciled["items"]
                    }
                    prep_summary = prepare_batch(
                        export_json=Path(reconciled["after_export_path"]),
                        work_dir=batch_dir,
                        data_dir=w,
                        source_keys=set(manifest["enrichment_keys"]),
                        metadata_by_key=meta_by_key,
                        binding_mode="content",
                    )
                    manifest["prepare_summary"] = prep_summary
                    exp_doc = read(private_dir / "exported.json")
                    exp_by_id = {int(e["id"]): e for e in exp_doc["entries"]}
                    preflight = run_preflight_audit(
                        [x for x in reconciled["items"] if x["needs_enrichment"]],
                        exp_by_id,
                    )
                    write(private_dir / "preflight_audit.json", preflight)
                    manifest["preflight_counts"] = {
                        "hard": preflight["hard_flag_count"],
                        "soft": preflight["soft_flag_count"],
                    }

                manifest["state"] = "PLANNED"
                _save_manifest(batch_dir, manifest)
                return manifest

            # mode == "edges-only"
            selected_keys = select_existing_keys(
                w,
                course_id=course_id,
                source_keys_file=existing_source_keys,
            )
            ws_state = read_all_questions_and_enrichment(w)
            eligible_check: list[str] = []
            excluded_reasons: list[dict[str, Any]] = []
            for sk in selected_keys:
                prof = ws_state["profiles_by_key"].get(sk)
                draft = ws_state["drafts_by_key"].get(sk)
                if not prof:
                    excluded_reasons.append({"source_key": sk, "reason": "missing_profile"})
                elif prof.get("state") != "usable":
                    excluded_reasons.append({"source_key": sk, "reason": f"profile_state={prof.get('state')}"})
                elif not draft or draft.get("state") not in ("pending", "adopted"):
                    excluded_reasons.append(
                        {"source_key": sk, "reason": f"draft_state={draft.get('state') if draft else 'missing'}"}
                    )
                else:
                    eligible_check.append(sk)

            manifest["selected_keys"] = selected_keys
            manifest["eligible_keys_precheck"] = eligible_check
            manifest["excluded_precheck"] = excluded_reasons
            manifest["target_keys_sha256"] = canonical_json_sha256(selected_keys)
            manifest["changed_evidence_keys"] = []
            manifest["pre_table_hashes"] = _table_semantic_snapshot(w)

            if not eligible_check or (require_full_coverage and excluded_reasons):
                manifest["state"] = "DECISION_REQUIRED"
                manifest["decision_blockers"] = [
                    {
                        "code": "edges_only_ineligible_targets",
                        "eligible_count": len(eligible_check),
                        "excluded": excluded_reasons,
                    }
                ]
                _save_manifest(batch_dir, manifest)
                raise PipelineHalt(
                    f"edges-only target check blocked: eligible={len(eligible_check)}, excluded={len(excluded_reasons)}",
                    exit_code=21,
                    state="DECISION_REQUIRED",
                    details={"excluded": excluded_reasons},
                )

            manifest["state"] = "PLANNED_EDGES"
            _save_manifest(batch_dir, manifest)
            return manifest
        finally:
            verify_source_unchanged(source_snap)


# ---------------------------------------------------------------------------
# Subcommand: run / resume
# ---------------------------------------------------------------------------

def cmd_run(
    *,
    batch_dir: Path,
    provider: str = "replay",
    replay_dir: Path | None = None,
    model: str = DEFAULT_MODEL,
    web_scopes: list[str] | None = None,
    workers: int | None = None,
    local_compare_only: bool = False,
    require_reference_resolution: bool = False,
    until_stage: str | None = None,
    skip_edges: bool = False,
    ack_blocked: str | None = None,
    manual_compare_path: Path | None = None,
    tool_caller=None,
    compiler_fn=None,
    gemini_lock_path: Path = GEMINI_LOCK,
    judged_at: str | None = None,
    edge_individual_drive_urls: bool | None = None,
    edge_individual_drive_url_threshold: int | None = None,
    max_figs_per_img_job: int | None = None,
    bidirectional_edges: bool = True,
    v3_mode: bool = False,
) -> dict[str, Any]:
    batch_dir = Path(batch_dir).resolve()
    manifest = read(_manifest_path(batch_dir))
    tmp_dir = init_runtime(Path(manifest["tmp_dir"]))
    source_snap = manifest["source_snapshot"]
    w = Path(manifest["w"])
    b0 = Path(manifest["b0"])
    private_dir = batch_dir / "private"
    publish_dir = batch_dir / "publish"
    mode = manifest["mode"]
    run_id = manifest["run_id"]
    today_str = judged_at or time.strftime("%Y-%m-%d", time.gmtime())

    # Highest-priority circuit-breaker guard: refuse resume until operator acknowledges exact blocked event_id.
    blocked_ev = manifest.get("blocked_event")
    if blocked_ev is not None:
        if ack_blocked != blocked_ev.get("event_id"):
            raise PipelineHalt(
                f"Batch halted by blocked=true circuit breaker ({blocked_ev.get('event_id')}); "
                f"after restoring access pass --ack-blocked {blocked_ev.get('event_id')}",
                exit_code=10,
                state="BLOCKED",
                details={"blocked_event": blocked_ev},
            )
        manifest["blocked_event"] = None
        manifest.setdefault("blocked_ack_history", []).append(
            {"event_id": ack_blocked, "acked_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())}
        )
        _save_manifest(batch_dir, manifest)

    effective_workers = max(1, min(MAX_WEB_WORKERS, int(default_web_workers() if workers is None else workers)))
    effective_drive_urls = (
        bool(edge_individual_drive_urls)
        if edge_individual_drive_urls is not None
        else (default_edge_individual_drive_urls() if provider == "web" else False)
    )
    effective_drive_url_threshold = (
        max(1, int(edge_individual_drive_url_threshold))
        if edge_individual_drive_url_threshold is not None
        else DEFAULT_EDGE_INDIVIDUAL_DRIVE_URL_THRESHOLD
    )
    needed_max_files = (
        max(MAX_DRIVE_URL_ATTACHMENTS, effective_drive_url_threshold + 2)
        if effective_drive_urls
        else MAX_ATTACHMENTS
    )
    if provider == "web":
        scopes_set = {s.strip() for s in (web_scopes or []) if s.strip()}
        if not scopes_set:
            raise PipelineHalt(
                "--provider web requires explicit --web-scope (e.g. new,old,ref) declaring authorized outbound data",
                exit_code=2,
            )
        manifest["web_authorization"] = {
            "scopes": sorted(scopes_set),
            "model": model,
            "workers": effective_workers,
            "authorized_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        }
        _save_manifest(batch_dir, manifest)

    exe = _verify_manifest_exe(manifest)
    assert_marked_writable_ws(w, expected_run_id=run_id, base_data_dir=Path(manifest["base_data_dir"]))

    # Fast-path idempotent resume: if already PUBLISHED with intact commit & deliverables
    # matching requested skip_edges, return immediately without launching any web session
    # or re-exporting polluted edges from W.
    if manifest.get("state") == "PUBLISHED" and until_stage is None:
        commit_path = publish_dir / "commit.json"
        audit_path = publish_dir / "audit.json"
        if (
            commit_path.is_file()
            and audit_path.is_file()
            and digest(commit_path) == manifest.get("commit_sha256")
            and bool(read(audit_path).get("skip_edges", False)) == bool(skip_edges)
        ):
            commit_doc = read(commit_path)
            deliv = commit_doc.get("deliverables_sha256") or {}
            all_intact = bool(deliv) and all(
                (publish_dir / fn).is_file() and digest(publish_dir / fn) == expected_sha
                for fn, expected_sha in deliv.items()
            )
            if all_intact:
                verify_source_unchanged(source_snap)
                return manifest

    exit_exc: BaseException | None = None
    with lock(_batch_lock_path(batch_dir), legacy_init=False, metadata={"run_id": run_id, "cmd": "run"}):
        try:
            with _SharedWebRunner(
                lock_path=gemini_lock_path,
                workers=effective_workers,
                tool_caller=tool_caller,
                max_files=needed_max_files,
            ) as shared_web:
                if mode == "package":
                    _run_package_content_stages(
                        batch_dir=batch_dir,
                        manifest=manifest,
                        w=w,
                        exe=exe,
                        tmp_dir=tmp_dir,
                        provider=provider,
                        replay_dir=replay_dir,
                        model=model,
                        local_compare_only=local_compare_only,
                        require_reference_resolution=require_reference_resolution,
                        until_stage=until_stage,
                        manual_compare_path=manual_compare_path,
                        tool_caller=tool_caller,
                        compiler_fn=compiler_fn,
                        gemini_lock_path=gemini_lock_path,
                        web_workers=effective_workers,
                        shared_web=shared_web if provider == "web" else None,
                        v3_mode=v3_mode,
                    )
                    if until_stage in ("BLIND", "COMPARE", "FIGURES", "READY", "CLASSIFY", "IMPORT_PROFILES") or skip_edges:
                        if skip_edges:
                            _write_commit_and_audit(batch_dir, manifest, w, skip_edges=True)
                        return manifest

                _run_edge_stages(
                    batch_dir=batch_dir,
                    manifest=manifest,
                    w=w,
                    b0=b0,
                    exe=exe,
                    tmp_dir=tmp_dir,
                    provider=provider,
                    replay_dir=replay_dir,
                    model=model,
                    until_stage=until_stage,
                    tool_caller=tool_caller,
                    gemini_lock_path=gemini_lock_path,
                    judged_at=today_str,
                    web_workers=effective_workers,
                    shared_web=shared_web if provider == "web" else None,
                    edge_individual_drive_urls=effective_drive_urls,
                    edge_individual_drive_url_threshold=effective_drive_url_threshold,
                    max_figs_per_img_job=max_figs_per_img_job,
                    bidirectional_edges=bidirectional_edges,
                    v3_mode=v3_mode,
                )
                if until_stage not in ("RECALL", "JUDGE_NEW", "MIRROR", "JUDGE_REMAINING", "VERIFY_EDGES"):
                    _write_commit_and_audit(batch_dir, manifest, w, skip_edges=False)
                return manifest
        except TransportBlockedError as exc:
            exit_exc = exc
            manifest["state"] = "BLOCKED"
            manifest["blocked_event"] = exc.event
            _save_manifest(batch_dir, manifest)
            raise PipelineHalt(str(exc), exit_code=10, state="BLOCKED", details={"blocked_event": exc.event}) from exc
        except TransportUnavailableError as exc:
            exit_exc = exc
            raise PipelineHalt(str(exc), exit_code=3) from exc
        except StoreError as exc:
            exit_exc = exc
            raise PipelineHalt(str(exc), exit_code=exc.exit_code, details=exc.details) from exc
        finally:
            try:
                verify_source_unchanged(source_snap)
            except Exception:
                # Never let a secondary logging/check error swallow a blocked=true exit 10.
                if not isinstance(exit_exc, TransportBlockedError):
                    raise


def _run_package_content_stages(
    *,
    batch_dir: Path,
    manifest: dict[str, Any],
    w: Path,
    exe: Path,
    tmp_dir: Path,
    provider: str,
    replay_dir: Path | None,
    model: str,
    local_compare_only: bool,
    require_reference_resolution: bool,
    until_stage: str | None,
    manual_compare_path: Path | None,
    tool_caller,
    compiler_fn,
    gemini_lock_path: Path,
    web_workers: int = DEFAULT_WEB_WORKERS,
    shared_web: _SharedWebRunner | None = None,
    v3_mode: bool = False,
) -> None:
    private_dir = batch_dir / "private"
    public_dir = batch_dir / "public"
    publish_dir = batch_dir / "publish"
    run_id = manifest["run_id"]
    enrichment_keys = list(manifest.get("enrichment_keys") or [])

    if not enrichment_keys:
        manifest["stages"]["content"] = {"status": "skipped_no_enrichment_needed"}
        manifest["state"] = "IMPORT_PROFILES_DONE"
        _save_manifest(batch_dir, manifest)
        return

    exp_doc = read(private_dir / "exported.json")
    exp_by_id = {int(e["id"]): e for e in exp_doc["entries"]}
    exp_by_key = {e["source_key"]: e for e in exp_doc["entries"]}
    sealed_refs = read(private_dir / "reference_answers_sealed.json")
    batch_manifest = read(batch_dir / "batches/manifest.json")
    batch_by_id = {b["batch_id"]: b for b in batch_manifest}

    # --- BLIND SOLVE & FREEZE ---
    blind_lock_path = private_dir / "blind.lock.json"
    if not blind_lock_path.is_file():
        curr_info_for_solve = (
            read(private_dir / "curriculum_nodes_dynamic.json")
            if (v3_mode and (private_dir / "curriculum_nodes_dynamic.json").is_file())
            else None
        )
        solve_jobs = build_solve_jobs(
            work_dir=batch_dir,
            model=model,
            curriculum_info=curr_info_for_solve,
            include_draft_attribution=bool(v3_mode and curr_info_for_solve is not None),
        )
        from answers import strict_entries_for

        def _val_solve(job: TransportJob, parsed: dict[str, Any]) -> None:
            strict_entries_for(batch_by_id[job.job_id], parsed)

        solve_outputs = _execute_jobs(
            jobs=solve_jobs,
            batch_dir=batch_dir,
            provider=provider,
            replay_dir=replay_dir,
            allowed_roots=[public_dir, w / "assets"],
            forbidden_substrings=["private", "reference_answers_sealed", "course_preview"],
            validate_parsed=_val_solve,
            tool_caller=tool_caller,
            gemini_lock_path=gemini_lock_path,
            web_workers=web_workers,
            shared_web=shared_web,
        )
        blind_lock = freeze_blind_outputs(work_dir=batch_dir, batch_outputs=solve_outputs)
        manifest["stages"]["blind_solve"] = {
            "status": "done",
            "question_count": blind_lock["question_count"],
            "figure_count": blind_lock["figure_count"],
            "soft_warning_count": blind_lock.get("soft_warning_count", 0),
            "soft_warning_items": blind_lock.get("soft_warning_items", []),
            "blind_lock_sha256": digest(blind_lock_path),
        }
        manifest["state"] = "SEALED"
        _save_manifest(batch_dir, manifest)
    else:
        blind_lock = read(blind_lock_path)

    if until_stage == "BLIND":
        return

    # --- COMPARE REFERENCES (strictly AFTER blind.lock.json is frozen) ---
    local_cmp: dict[str, dict[str, Any]] = {}
    for sk, b_item in blind_lock["items"].items():
        ref_rec = sealed_refs.get(sk)
        e = exp_by_key[sk]
        stem_txt = "\n".join(p.get("html") or "" for p in e.get("pages") or [])
        local_cmp[sk] = compare_question_reference(
            question_type=b_item.get("question_type") or "",
            stem_text=stem_txt,
            scopes=b_item.get("scopes_hint") or ["整题"],
            blind_answer_html=b_item["answer_html"],
            reference_answer_html=ref_rec["reference_answer_html"] if ref_rec else "",
        )

    verify_jobs, verify_plan = build_verify_jobs(
        work_dir=batch_dir,
        blind_lock=blind_lock,
        sealed_refs=sealed_refs,
        local_compare=local_cmp,
        exp_by_key=exp_by_key,
        model=model,
        data_dir=w,
    )
    secondary_verdicts: dict[tuple[str, str], dict[str, Any]] = {}
    if verify_jobs and not local_compare_only:
        tok_map = verify_plan["token_to_source_key"]

        def _val_verify(job: TransportJob, parsed: dict[str, Any]) -> None:
            parse_verify_output(job=job, parsed=parsed, token_to_source_key=tok_map)

        verify_outputs = _execute_jobs(
            jobs=verify_jobs,
            batch_dir=batch_dir,
            provider=provider,
            replay_dir=replay_dir,
            allowed_roots=[private_dir / "verify_jobs", w / "assets"],
            forbidden_substrings=["course_preview", "bank.sqlite3"],
            validate_parsed=_val_verify,
            tool_caller=tool_caller,
            gemini_lock_path=gemini_lock_path,
            web_workers=web_workers,
            shared_web=shared_web,
        )
        for job in verify_jobs:
            for rec in parse_verify_output(job=job, parsed=verify_outputs[job.job_id], token_to_source_key=tok_map):
                secondary_verdicts[(rec["source_key"], rec["scope"])] = rec
        # Anti-tamper check: frozen blind HTML must remain byte-for-byte identical.
        if digest(blind_lock_path) != manifest["stages"]["blind_solve"]["blind_lock_sha256"]:
            raise PipelineHalt("blind.lock.json mutated during secondary verification", exit_code=1)
    elif verify_plan["tasks"] and local_compare_only:
        build_manual_compare_template(
            run_id=run_id,
            tasks=verify_plan["tasks"],
            dest=batch_dir / "manual_compare.template.json",
        )

    manual_verdicts: dict[tuple[str, str], dict[str, Any]] = {}
    if manual_compare_path is not None:
        expected_ck = {(t["source_key"], t["scope"]): t["compare_key"] for t in verify_plan["tasks"]}
        manual_verdicts = validate_and_index_manual_compare(
            manual_doc=read(manual_compare_path),
            expected_run_id=run_id,
            expected_compare_keys=expected_ck,
        )
        write(private_dir / "manual_compare_applied.json", read(manual_compare_path))
    elif (private_dir / "manual_compare_applied.json").is_file():
        expected_ck = {(t["source_key"], t["scope"]): t["compare_key"] for t in verify_plan["tasks"]}
        manual_verdicts = validate_and_index_manual_compare(
            manual_doc=read(private_dir / "manual_compare_applied.json"),
            expected_run_id=run_id,
            expected_compare_keys=expected_ck,
        )

    # Merge verdicts & compute authoritative local origin/verification/max_status.
    verdicts_by_key: dict[str, dict[str, Any]] = {}
    unresolved_refs: list[dict[str, Any]] = []
    for sk, b_item in blind_lock["items"].items():
        cmp_rec = local_cmp[sk]
        merged_scopes: dict[str, dict[str, Any]] = {}
        for sc, v in (cmp_rec.get("scope_verdicts") or {}).items():
            chosen = manual_verdicts.get((sk, sc)) or secondary_verdicts.get((sk, sc)) or v
            merged_scopes[sc] = chosen
            if chosen.get("verdict") == "uncertain":
                unresolved_refs.append({"source_key": sk, "scope": sc, "basis": chosen.get("basis", "")})
        sc_obj = b_item.get("self_check") or {}
        self_ok = bool(sc_obj.get("verified", True)) if isinstance(sc_obj, dict) else bool(sc_obj)
        insuff = sc_obj.get("insufficient_condition") if isinstance(sc_obj, dict) else None
        verdicts_by_key[sk] = reduce_question_verdict(
            scopes=b_item.get("scopes_hint") or ["整题"],
            has_reference=bool(cmp_rec.get("has_reference")),
            covered_verdicts=merged_scopes,
            self_check_ok=self_ok,
            insufficient_condition_reason=insuff,
        )

    write(private_dir / "compare_verdicts.json", verdicts_by_key)
    manifest["stages"]["compare"] = {
        "status": "done",
        "local_compare_only": local_compare_only,
        "unresolved_reference_count": len(unresolved_refs),
        "verdict_counts": dict(Counter(v["verification"] for v in verdicts_by_key.values())),
    }
    _save_manifest(batch_dir, manifest)

    if require_reference_resolution and unresolved_refs:
        manifest["state"] = "DECISION_REQUIRED"
        _save_manifest(batch_dir, manifest)
        raise PipelineHalt(
            f"{len(unresolved_refs)} reference comparison(s) still uncertain under --require-reference-resolution",
            exit_code=21,
            state="DECISION_REQUIRED",
            details={"unresolved": unresolved_refs},
        )
    if until_stage == "COMPARE":
        return

    # --- FIGURES -> WAIT_TEX / WAIT_VISUAL -> READY ---
    needed_figs = read(batch_dir / "tikz/needed_figures.json")
    answers_list = [
        {
            **b_item,
            "approved_images": [str(w / "assets" / Path(k).name) for k in exp_by_id[int(b_item["qid"])]["asset_hashes"]],
            "chapter": exp_by_id[int(b_item["qid"])].get("chapter", ""),
            "lesson": exp_by_id[int(b_item["qid"])].get("lesson", ""),
            "origin": verdicts_by_key[sk]["origin"],
            "verification": verdicts_by_key[sk]["verification"],
            "status": verdicts_by_key[sk]["max_status"],
            "reasons": verdicts_by_key[sk]["reasons"],
            "provenance": verdicts_by_key[sk]["provenance_summary"],
        }
        for sk, b_item in blind_lock["items"].items()
    ]
    answers_by_id = {int(a["qid"]): a for a in answers_list}

    if needed_figs:
        fig_tasks = _mod02b.prepare_groups(
            batch_dir,
            needed_figs,
            answers_by_id,
            exp_by_id,
            w,
            strict_package=True,
        )
        comp_res = _mod02c.compile_package_figures(
            work_dir=batch_dir,
            figure_manifest=fig_tasks,
            tmp_dir=tmp_dir,
            compiler_fn=compiler_fn,
        )
        if comp_res["status"] == "wait_tex":
            manifest["state"] = "WAIT_TEX"
            manifest["stages"]["figures"] = {"status": "wait_tex", "missing_tex": comp_res["missing_tex"]}
            _save_manifest(batch_dir, manifest)
            raise PipelineHalt(
                f"Waiting for {len(comp_res['missing_tex'])} TikZ .tex source file(s) under {batch_dir / 'tikz/src'}",
                exit_code=20,
                state="WAIT_TEX",
                details={"missing_tex": comp_res["missing_tex"]},
            )
        fig_records = comp_res["records"]
        write(batch_dir / "tikz/compiled_records.json", fig_records)
        app_status = _mod02c.check_figure_approvals(work_dir=batch_dir, figure_records=fig_records)
        if not app_status["all_approved"]:
            manifest["state"] = "WAIT_VISUAL"
            manifest["stages"]["figures"] = {"status": "wait_visual", **app_status}
            _save_manifest(batch_dir, manifest)
            raise PipelineHalt(
                f"Waiting for visual approval of figures: approved={app_status['approved_count']}/{app_status['total_count']}, "
                f"pending={len(app_status['pending'])}, redraw={len(app_status['redraw'])}",
                exit_code=20,
                state="WAIT_VISUAL",
                details=app_status,
            )
        ready_answers, tikz_pngs_by_key = _mod02c.embed_approved_package_figures(
            work_dir=batch_dir,
            answers=answers_list,
            figure_records=fig_records,
            batch_outputs=blind_lock["batch_outputs"],
        )
        manifest["stages"]["figures"] = {"status": "approved_and_embedded", "count": len(fig_records)}
    else:
        _mod02b.prepare_groups(batch_dir, [], answers_by_id, exp_by_id, w, strict_package=True)
        ready_answers = answers_list
        tikz_pngs_by_key = {}
        write(
            batch_dir / "answers_ready.json",
            {
                "schema_version": 2,
                "answers": ready_answers,
                "batch_outputs": blind_lock["batch_outputs"],
                "approved_figures": {},
                "tikz_pngs_by_key": {},
            },
        )
        manifest["stages"]["figures"] = {"status": "skipped_no_figures", "count": 0}

    if until_stage == "FIGURES":
        _save_manifest(batch_dir, manifest)
        return

    # Strict post-embed native validation (0 style_warnings required; pre_classify uses status='needs_review' until Stage 3).
    val_ready_rep = validate_ready_batch(
        work_dir=batch_dir,
        data_dir=w,
        allow_style_warnings=False,
        exe=exe,
        tmp_dir=tmp_dir,
        strict=True,
        pre_classify=True,
    )
    manifest["stages"]["ready"] = {
        "status": "done",
        "entries": val_ready_rep["entries"],
        "style_warning_counts": val_ready_rep.get("style_warning_counts", {}),
    }
    manifest["state"] = "READY"
    _save_manifest(batch_dir, manifest)

    if until_stage == "READY":
        return

    # If manual_compare was newly supplied on resume, force re-hydration & re-import of profiles.
    if manual_compare_path is not None:
        manifest.get("stages", {}).pop("import_profiles", None)

    # --- CLASSIFY / V3 PRECLASSIFY-GATED CLASSIFY_AUDIT & STRICT VALIDATE + DOUBLE IDEMPOTENT IMPORT ---
    sidecar_out = publish_dir / "package_retrieval_v2.json"
    if not sidecar_out.is_file() or manifest.get("stages", {}).get("import_profiles", {}).get("status") != "done":
        curr_info = read(private_dir / "curriculum_nodes_dynamic.json")
        ready_by_key = {a["source_key"]: a for a in ready_answers}
        valid_nodes = set(curr_info.get("teachable_ids") or curr_info["valid_ids"])
        kind_by_id = curr_info.get("kind_by_id") or {}

        preflight_by_key: dict[str, dict[str, Any]] = {}
        pf_path = private_dir / "preflight_audit.json"
        if pf_path.is_file():
            pf_doc = read(pf_path)
            preflight_by_key = {x["source_key"]: x for x in (pf_doc.get("items") or [])}

        preclassify_by_key: dict[str, dict[str, Any]] = {}
        auto_accepted_raw: list[dict[str, Any]] = []
        audit_reasons_by_key: dict[str, list[str]] = {}
        answers_for_llm = list(ready_answers)
        triage_stats: dict[str, Any] = {}
        use_v3_sidecar = False

        if v3_mode:
            v3_caps = detect_v3_cli_capabilities(exe)
            if v3_caps.get("preclassify"):
                pc_doc = run_preclassify(
                    ws=w,
                    dest=private_dir / "preclassify_results.json",
                    exe=exe,
                    tmp_dir=tmp_dir,
                    ids=[int(a["qid"]) for a in ready_answers],
                )
                preclassify_by_key = {x["source_key"]: x for x in (pc_doc.get("items") or []) if x.get("source_key")}
                use_v3_sidecar = True
            triage = triage_attribution_with_preclassify(
                ready_answers=ready_answers,
                exp_by_id=exp_by_id,
                verdicts_by_key=verdicts_by_key,
                valid_curriculum_ids=valid_nodes,
                preclassify_by_key=preclassify_by_key,
                preflight_by_key=preflight_by_key,
                tikz_pngs_by_key=tikz_pngs_by_key,
                semantic_version=(3 if use_v3_sidecar else 2),
                curriculum_kind_by_id=kind_by_id,
            )
            write(private_dir / "classify_triage.json", triage)
            auto_accepted_raw = list(triage["auto_accepted_entries"])
            answers_for_llm = list(triage["needs_audit_answers"])
            audit_reasons_by_key = dict(triage["audit_reasons_by_key"])
            triage_stats = dict(triage["stats"])

        cls_jobs = build_classify_jobs(
            work_dir=batch_dir,
            ready_answers=answers_for_llm,
            exp_by_id=exp_by_id,
            curriculum_info=curr_info,
            tikz_pngs_by_key=tikz_pngs_by_key,
            model=model,
            preflight_by_key=preflight_by_key,
            scoped_catalog=bool(v3_mode),
            audit_mode=bool(v3_mode),
            preclassify_by_key=preclassify_by_key if v3_mode else None,
            audit_reasons_by_key=audit_reasons_by_key if v3_mode else None,
        )
        sem_ver = 3 if use_v3_sidecar else 2

        def _val_cls(job: TransportJob, parsed: dict[str, Any]) -> None:
            entries = parsed.get("entries")
            if not isinstance(entries, list):
                raise ValueError(f"Classification batch {job.job_id} missing entries")
            sub_keys = {exp_by_id[q]["source_key"] for q in job.metadata["qids"]}
            hydrate_and_validate_classification(
                raw_entries=entries,
                ready_by_key={k: ready_by_key[k] for k in sub_keys},
                exp_by_id=exp_by_id,
                verdicts_by_key=verdicts_by_key,
                valid_curriculum_ids=valid_nodes,
                model_name=model,
                semantic_version=sem_ver,
                curriculum_kind_by_id=kind_by_id,
            )

        cls_outputs = _execute_jobs(
            jobs=cls_jobs,
            batch_dir=batch_dir,
            provider=provider,
            replay_dir=replay_dir,
            allowed_roots=[batch_dir / "public", w / "assets", batch_dir / "tikz/proof"],
            forbidden_substrings=["private", "reference_answers_sealed"],
            validate_parsed=_val_cls,
            tool_caller=tool_caller,
            gemini_lock_path=gemini_lock_path,
            web_workers=web_workers,
            shared_web=shared_web,
        )
        llm_raw_cls = [
            ({**ent, "attribution_source": "llm_audit"} if (v3_mode and "attribution_source" not in ent) else ent)
            for job in cls_jobs
            for ent in cls_outputs[job.job_id]["entries"]
        ]
        all_raw_cls = [*auto_accepted_raw, *llm_raw_cls]
        final_sidecar = hydrate_and_validate_classification(
            raw_entries=all_raw_cls,
            ready_by_key=ready_by_key,
            exp_by_id=exp_by_id,
            verdicts_by_key=verdicts_by_key,
            valid_curriculum_ids=valid_nodes,
            binding_mode="content",
            model_name=model,
            semantic_version=sem_ver,
            curriculum_kind_by_id=kind_by_id,
        )
        write(sidecar_out, final_sidecar)

        val_final = strict_validate_sidecar(
            ws=w,
            sidecar_path=sidecar_out,
            exe=exe,
            tmp_dir=tmp_dir,
            expected_count=len(final_sidecar["entries"]),
            allow_style_warnings=False,
        )
        manifest["stages"]["classify"] = {
            "status": "done",
            "entries": len(final_sidecar["entries"]),
            "semantic_version": sem_ver,
            "classify_jobs": len(cls_jobs),
            "triage_stats": triage_stats,
            "status_counts": dict(Counter(e["status"] for e in final_sidecar["entries"])),
            "sidecar_sha256": digest(sidecar_out),
            "validate": val_final,
        }
        if until_stage == "CLASSIFY":
            manifest["state"] = "CLASSIFIED"
            _save_manifest(batch_dir, manifest)
            return

        imp_res = import_profiles_twice(
            ws=w,
            sidecar_path=sidecar_out,
            exe=exe,
            tmp_dir=tmp_dir,
            expected_run_id=run_id,
        )
        inspect_snapshot_chunked(
            ws=w,
            ids=[int(a["qid"]) for a in ready_answers],
            dest=private_dir / "post_import_inspect_snapshot.json",
            exe=exe,
            tmp_dir=tmp_dir,
        )
        manifest["stages"]["import_profiles"] = {
            "status": "done",
            "imports": imp_res,
        }
        manifest["state"] = "IMPORT_PROFILES_DONE"
        _save_manifest(batch_dir, manifest)


def _needs_baseline_candidates(manifest: dict[str, Any], private_dir: Path) -> bool:
    """Only compute B0 T0 candidates when at least one EXISTING (non-new) question changed evidence."""
    if manifest.get("mode") != "package":
        return False
    if not manifest.get("changed_evidence_keys"):
        return False
    if "existing_changed_evidence_keys" in manifest:
        return bool(manifest["existing_changed_evidence_keys"])
    reconciled_path = private_dir / "course_reconciled.json"
    if reconciled_path.is_file():
        reconciled = read(reconciled_path)
        items = reconciled.get("items") or []
        return any(
            (not item.get("is_new")) and (item.get("content_changed") or item.get("answer_digest_changed"))
            for item in items
        )
    counts = manifest.get("course_reconciled_counts") or {}
    if "content_changed" in counts or "answer_only_refresh" in counts:
        return bool(counts.get("content_changed") or counts.get("answer_only_refresh"))
    return True


def _run_edge_stages(
    *,
    batch_dir: Path,
    manifest: dict[str, Any],
    w: Path,
    b0: Path,
    exe: Path,
    tmp_dir: Path,
    provider: str,
    replay_dir: Path | None,
    model: str,
    until_stage: str | None,
    tool_caller,
    gemini_lock_path: Path,
    judged_at: str,
    web_workers: int = DEFAULT_WEB_WORKERS,
    shared_web: _SharedWebRunner | None = None,
    edge_individual_drive_urls: bool = False,
    edge_individual_drive_url_threshold: int = DEFAULT_EDGE_INDIVIDUAL_DRIVE_URL_THRESHOLD,
    max_figs_per_img_job: int | None = None,
    bidirectional_edges: bool = True,
    v3_mode: bool = False,
) -> None:
    private_dir = batch_dir / "private"
    publish_dir = batch_dir / "publish"
    run_id = manifest["run_id"]
    selected_keys = list(manifest["selected_keys"])
    changed_keys = set(manifest.get("changed_evidence_keys") or [])
    v3_caps = detect_v3_cli_capabilities(exe) if v3_mode else {}
    use_v3_edges = bool(v3_mode)

    # --- RECALL (single full-bank candidates --top-k K, cached cleanly across resume) ---
    cand_path = private_dir / ("candidates_v3.json" if use_v3_edges else "candidates_full.json")
    if cand_path.is_file() and manifest.get("stages", {}).get("recall", {}).get("status") == "done":
        candidates_doc = read(cand_path)
    elif use_v3_edges and v3_caps.get("cluster_aware_candidates"):
        candidates_doc = run_candidates_v3(
            ws=w,
            dest=cand_path,
            exe=exe,
            tmp_dir=tmp_dir,
            top_k=int(manifest.get("top_k", 12)),
            cluster_aware=True,
            exclude_judged=True,
            per_part=True,
        )
    else:
        candidates_doc = run_candidates_full(
            ws=w,
            dest=cand_path,
            exe=exe,
            tmp_dir=tmp_dir,
            top_k=int(manifest.get("top_k", 12)),
        )
    ws_state = read_all_questions_and_enrichment(w)
    live_profiles = {
        sk: {**rec["profile"], "status": rec["state"]}
        for sk, rec in ws_state["profiles_by_key"].items()
    }
    # Reuse the immutable pre-edge-import snapshot (from B0 baseline_edges_e0.json) so resuming
    # never treats newly imported edges in W as pre-existing baseline edges.
    pre_edge_path = private_dir / "pre_edge_import_e0.json"
    baseline_edge_path = private_dir / "baseline_edges_e0.json"
    if baseline_edge_path.is_file():
        pre_doc = read(baseline_edge_path)
        pre_edges_list = list(pre_doc.get("entries") or [])
        pre_edges_by_k = {
            (e["source_key"], e["source_scope"], e["target_key"], e["target_scope"]): e
            for e in pre_edges_list
        }
        if not pre_edge_path.is_file():
            write(pre_edge_path, pre_doc)
    elif pre_edge_path.is_file():
        pre_doc = read(pre_edge_path)
        pre_edges_list = list(pre_doc.get("entries") or [])
        pre_edges_by_k = {
            (e["source_key"], e["source_scope"], e["target_key"], e["target_scope"]): e
            for e in pre_edges_list
        }
    else:
        pre_edges_list, pre_edges_by_k = export_edges_map(
            ws=w,
            dest=pre_edge_path,
            exe=exe,
            tmp_dir=tmp_dir,
        )

    baseline_cand_doc = None
    baseline_cand_path = private_dir / "candidates_baseline_t0.json"
    if _needs_baseline_candidates(manifest, private_dir):
        if baseline_cand_path.is_file():
            baseline_cand_doc = read(baseline_cand_path)
        else:
            try:
                baseline_cand_doc = run_candidates_full(
                    ws=b0,
                    dest=baseline_cand_path,
                    exe=exe,
                    tmp_dir=tmp_dir,
                    top_k=int(manifest.get("top_k", 12)),
                )
            except ValueError as exc:
                if "投影版本" not in str(exc):
                    raise
                # Upgrade a throwaway copy of B0 inside tmp_dir so immutable B0 stays byte-identical.
                import shutil as _shutil
                import tempfile as _tempfile
                from package_store import CLONE_MARKER_NAME as _MARKER_NAME

                with _tempfile.TemporaryDirectory(dir=tmp_dir) as _b0_stage:
                    _b0_copy = Path(_b0_stage) / "b0_upgraded"
                    _b0_copy.mkdir(parents=True, exist_ok=True)
                    _shutil.copy2(b0 / "bank.sqlite3", _b0_copy / "bank.sqlite3")
                    write(
                        _b0_copy / _MARKER_NAME,
                        {
                            "schema_version": 1,
                            "run_id": run_id,
                            "base_data_dir": manifest["base_data_dir"],
                        },
                    )
                    ensure_clone_projection_current(ws=_b0_copy, exe=exe, tmp_dir=tmp_dir, expected_run_id=run_id)
                    baseline_cand_doc = run_candidates_full(
                        ws=_b0_copy,
                        dest=baseline_cand_path,
                        exe=exe,
                        tmp_dir=tmp_dir,
                        top_k=int(manifest.get("top_k", 12)),
                    )

    if use_v3_edges:
        v3_plan = build_v3_cluster_edge_plan(
            candidates_doc=candidates_doc,
            selected_keys=selected_keys,
            profiles_by_key=live_profiles,
            existing_edges=pre_edges_list,
            changed_evidence_keys=changed_keys,
        )
        write(private_dir / "edge_plan_v3.json", v3_plan)
        manifest["stages"]["recall"] = {"status": "done", "v3_mode": True, "counts": v3_plan["counts"]}
        manifest["state"] = "RECALLED"
        _save_manifest(batch_dir, manifest)
        if until_stage == "RECALL":
            return

        docs_by_key = {d["source_key"]: d for d in candidates_doc["documents"]}
        provenance_str = f"package_v3:{model}:{EDGE_RULES_VERSION}"

        def _val_v3_edge(job: TransportJob, parsed: dict[str, Any]) -> None:
            entries = hydrate_and_validate_edge_output(
                job=job,
                parsed=parsed,
                docs_by_key=docs_by_key,
                profiles_by_key=live_profiles,
                judged_at=judged_at,
                provenance=provenance_str,
                strict_v3=True,
            )
            lrep = lint_and_firewall_edges(
                entries=entries,
                docs_by_key=docs_by_key,
                profiles_by_key=live_profiles,
                prior_edges=pre_edges_list,
                strict_v3=True,
            )
            if not lrep["passed"]:
                raise ValueError(
                    f"V3 edge firewall/lint violations in {job.job_id}: "
                    f"errors={lrep['all_errors'][:20]} blocking_warnings={lrep['blocking_warnings'][:20]}"
                )

        # Stage 1 (V3): Judge ONLY cluster prototypes & unclustered singletons symmetrically (1 call/cluster).
        proto_jobs = build_edge_jobs(
            work_dir=batch_dir,
            stage_name="edges_v3_proto",
            planned_items=v3_plan["needs_llm_judge"],
            docs_by_key=docs_by_key,
            questions_by_key=ws_state["questions_by_key"],
            drafts_by_key=ws_state["drafts_by_key"],
            profiles_by_key=live_profiles,
            model=model,
            tmp_dir=tmp_dir,
            edge_individual_drive_urls=edge_individual_drive_urls,
            individual_drive_url_threshold=edge_individual_drive_url_threshold,
            max_figs_per_img_job=max_figs_per_img_job,
            symmetric_v3=True,
        )
        proto_outputs = _execute_jobs(
            jobs=proto_jobs,
            batch_dir=batch_dir,
            provider=provider,
            replay_dir=replay_dir,
            allowed_roots=[batch_dir / "public", w / "assets"],
            forbidden_substrings=["private", "reference_answers_sealed", "course_preview"],
            validate_parsed=_val_v3_edge,
            tool_caller=tool_caller,
            gemini_lock_path=gemini_lock_path,
            web_workers=web_workers,
            shared_web=shared_web,
        )
        proto_edges: list[dict[str, Any]] = []
        for job in proto_jobs:
            proto_edges.extend(
                hydrate_and_validate_edge_output(
                    job=job,
                    parsed=proto_outputs[job.job_id],
                    docs_by_key=docs_by_key,
                    profiles_by_key=live_profiles,
                    judged_at=judged_at,
                    provenance=provenance_str,
                    strict_v3=True,
                )
            )
        write(private_dir / "edges_v3_proto_finalized.json", payload(proto_edges, edges=True, version=2))
        manifest["stages"]["judge_new"] = {
            "status": "done",
            "v3_mode": True,
            "proto_jobs": len(proto_jobs),
            "count": len(proto_edges),
        }
        _save_manifest(batch_dir, manifest)
        if until_stage == "JUDGE_NEW":
            return

        # Stage 2 (V3): Guarded cluster expansion (equiv join + reject prune w/ high-score rescue + variant spot-check).
        exp_res = expand_v3_cluster_decisions(
            v3_plan=v3_plan,
            judged_prototype_edges=proto_edges,
            docs_by_key=docs_by_key,
            profiles_by_key=live_profiles,
            existing_edges=pre_edges_list,
            judged_at=judged_at,
            provenance=provenance_str,
        )
        write(private_dir / "edges_v3_cluster_expansion.json", exp_res)
        manifest["stages"]["mirror"] = {"status": "done", "v3_mode": True, **exp_res["counts"]}
        _save_manifest(batch_dir, manifest)
        if until_stage == "MIRROR":
            return

        # Stage 3 (V3): Rescue + divergent variant spot-check (compact single wave).
        followup_items = [*exp_res["rescue_judge_items"], *exp_res["spot_check_items"]]
        followup_jobs = build_edge_jobs(
            work_dir=batch_dir,
            stage_name="edges_v3_followup",
            planned_items=followup_items,
            docs_by_key=docs_by_key,
            questions_by_key=ws_state["questions_by_key"],
            drafts_by_key=ws_state["drafts_by_key"],
            profiles_by_key=live_profiles,
            model=model,
            tmp_dir=tmp_dir,
            edge_individual_drive_urls=edge_individual_drive_urls,
            individual_drive_url_threshold=edge_individual_drive_url_threshold,
            max_figs_per_img_job=max_figs_per_img_job,
            symmetric_v3=True,
        )
        followup_outputs = _execute_jobs(
            jobs=followup_jobs,
            batch_dir=batch_dir,
            provider=provider,
            replay_dir=replay_dir,
            allowed_roots=[batch_dir / "public", w / "assets"],
            forbidden_substrings=["private", "reference_answers_sealed", "course_preview"],
            validate_parsed=_val_v3_edge,
            tool_caller=tool_caller,
            gemini_lock_path=gemini_lock_path,
            web_workers=web_workers,
            shared_web=shared_web,
        )
        followup_edges: list[dict[str, Any]] = []
        for job in followup_jobs:
            followup_edges.extend(
                hydrate_and_validate_edge_output(
                    job=job,
                    parsed=followup_outputs[job.job_id],
                    docs_by_key=docs_by_key,
                    profiles_by_key=live_profiles,
                    judged_at=judged_at,
                    provenance=provenance_str,
                    strict_v3=True,
                )
            )
        # Deduplicate by logical key while preserving prototype > followup > inherited precedence.
        dedup_map: dict[tuple[str, str, str, str], dict[str, Any]] = {}
        for e in [*exp_res["inherited_edges"], *followup_edges, *proto_edges]:
            # Strip V2-only fields cleanly if EXE does not yet support V2 edge schema.
            if not v3_caps.get("cluster_aware_candidates"):
                e = {k: v for k, v in e.items() if k not in ("directed", "origin", "inferred_from")}
            dedup_map[edge_logical_key(e)] = e
        all_delta_edges = list(dedup_map.values())
        manifest["stages"]["judge_remaining"] = {
            "status": "done",
            "v3_mode": True,
            "followup_jobs": len(followup_jobs),
            "count": len(followup_edges),
            "inherited_count": len(exp_res["inherited_edges"]),
            "total_web_edge_jobs": len(proto_jobs) + len(followup_jobs),
        }
        if until_stage == "JUDGE_REMAINING":
            _save_manifest(batch_dir, manifest)
            return
    else:
        edge_plan = build_directed_edge_plan(
            candidates_doc=candidates_doc,
            selected_keys=selected_keys,
            profiles_by_key=live_profiles,
            existing_edges=pre_edges_list,
            changed_evidence_keys=changed_keys,
            baseline_candidates_doc=baseline_cand_doc,
        )
        write(private_dir / "edge_plan.json", edge_plan)
        manifest["stages"]["recall"] = {"status": "done", "counts": edge_plan["counts"]}
        manifest["state"] = "RECALLED"
        _save_manifest(batch_dir, manifest)

        if until_stage == "RECALL":
            return

        docs_by_key = {d["source_key"]: d for d in candidates_doc["documents"]}
        provenance_str = f"package_v2:{model}:{EDGE_RULES_VERSION}"

        def _val_edge_factory():
            def _val(job: TransportJob, parsed: dict[str, Any]) -> None:
                entries = hydrate_and_validate_edge_output(
                    job=job,
                    parsed=parsed,
                    docs_by_key=docs_by_key,
                    profiles_by_key=live_profiles,
                    judged_at=judged_at,
                    provenance=provenance_str,
                )
                lrep = lint_and_firewall_edges(
                    entries=entries,
                    docs_by_key=docs_by_key,
                    profiles_by_key=live_profiles,
                    prior_edges=pre_edges_list,
                )
                if not lrep["passed"]:
                    raise ValueError(
                        f"Edge firewall/lint violations in {job.job_id}: "
                        f"errors={lrep['all_errors'][:5]} blocking_warnings={lrep['blocking_warnings'][:5]}"
                    )
            return _val

        # --- JUDGE_NEW (Plan A: N -> All, with single-pass bidirectional mutual pairs) ---
        # Plus eager pipelining of non-mutual Plan B jobs in the same worker pool (removes drain bubble!).
        bidir_plan = prepare_bidirectional_plan(edge_plan) if bidirectional_edges else None
        plan_a_for_jobs = bidir_plan["plan_a_items"] if bidir_plan is not None else edge_plan["plan_A"]

        jobs_a = build_edge_jobs(
            work_dir=batch_dir,
            stage_name="edges_a",
            planned_items=plan_a_for_jobs,
            docs_by_key=docs_by_key,
            questions_by_key=ws_state["questions_by_key"],
            drafts_by_key=ws_state["drafts_by_key"],
            profiles_by_key=live_profiles,
            model=model,
            tmp_dir=tmp_dir,
            edge_individual_drive_urls=edge_individual_drive_urls,
            individual_drive_url_threshold=edge_individual_drive_url_threshold,
            max_figs_per_img_job=max_figs_per_img_job,
        )

        eager_b_jobs: list[TransportJob] = []
        eager_b_pair_set: set[tuple[str, str]] = set()
        if bidir_plan is not None and until_stage not in ("JUDGE_NEW", "MIRROR"):
            pre_non_mutual_mirror = apply_mirrors_for_plan_b(
                plan_b=bidir_plan["plan_b_non_mutual"],
                finalized_a_edges=[],
                existing_edges=pre_edges_list,
                docs_by_key=docs_by_key,
                profiles_by_key=live_profiles,
            )
            eager_b_items = pre_non_mutual_mirror["remaining_plan_b"]
            if eager_b_items:
                eager_b_jobs = build_edge_jobs(
                    work_dir=batch_dir,
                    stage_name="edges_b",
                    planned_items=eager_b_items,
                    docs_by_key=docs_by_key,
                    questions_by_key=ws_state["questions_by_key"],
                    drafts_by_key=ws_state["drafts_by_key"],
                    profiles_by_key=live_profiles,
                    model=model,
                    tmp_dir=tmp_dir,
                    edge_individual_drive_urls=edge_individual_drive_urls,
                    individual_drive_url_threshold=edge_individual_drive_url_threshold,
                    max_figs_per_img_job=max_figs_per_img_job,
                )
                eager_b_pair_set = {(x["source_key"], x["target_key"]) for x in eager_b_items}

        combined_jobs = [*jobs_a, *eager_b_jobs]
        combined_outputs = _execute_jobs(
            jobs=combined_jobs,
            batch_dir=batch_dir,
            provider=provider,
            replay_dir=replay_dir,
            allowed_roots=[batch_dir / "public", w / "assets"],
            forbidden_substrings=["private", "reference_answers_sealed", "course_preview"],
            validate_parsed=_val_edge_factory(),
            tool_caller=tool_caller,
            gemini_lock_path=gemini_lock_path,
            web_workers=web_workers,
            shared_web=shared_web,
        )

        edges_a: list[dict[str, Any]] = []
        for job in jobs_a:
            edges_a.extend(
                hydrate_and_validate_edge_output(
                    job=job,
                    parsed=combined_outputs[job.job_id],
                    docs_by_key=docs_by_key,
                    profiles_by_key=live_profiles,
                    judged_at=judged_at,
                    provenance=provenance_str,
                )
            )
        write(private_dir / "edges_a_finalized.json", payload(edges_a, edges=True))
        manifest["stages"]["judge_new"] = {
            "status": "done",
            "count": len(edges_a),
            "bidirectional": bool(bidirectional_edges),
            "pipelined_b_jobs": len(eager_b_jobs),
        }
        _save_manifest(batch_dir, manifest)

        if until_stage == "JUDGE_NEW":
            return

        # --- MIRROR (Conservative reuse + bidirectional recognition for Plan B: O -> N) ---
        mirror_res = apply_mirrors_for_plan_b(
            plan_b=edge_plan["plan_B"],
            finalized_a_edges=edges_a,
            existing_edges=pre_edges_list,
            docs_by_key=docs_by_key,
            profiles_by_key=live_profiles,
        )
        write(private_dir / "mirror_audit.json", mirror_res)
        manifest["stages"]["mirror"] = {
            "status": "done",
            "bidirectional_covered_count": mirror_res.get("bidirectional_covered_count", 0),
            "mirrored_count": mirror_res["mirrored_count"],
            "remaining_b_count": mirror_res["remaining_count"],
        }
        _save_manifest(batch_dir, manifest)

        if until_stage == "MIRROR":
            return

        # --- JUDGE_REMAINING (Unmirrored Plan B: O -> N; reuses pipelined outputs when already judged) ---
        remaining_b_items = mirror_res["remaining_plan_b"]
        remaining_b_pair_set = {(x["source_key"], x["target_key"]) for x in remaining_b_items}
        edges_b_judged: list[dict[str, Any]] = []
        if eager_b_jobs and remaining_b_pair_set == eager_b_pair_set:
            for job in eager_b_jobs:
                edges_b_judged.extend(
                    hydrate_and_validate_edge_output(
                        job=job,
                        parsed=combined_outputs[job.job_id],
                        docs_by_key=docs_by_key,
                        profiles_by_key=live_profiles,
                        judged_at=judged_at,
                        provenance=provenance_str,
                    )
                )
        else:
            jobs_b = build_edge_jobs(
                work_dir=batch_dir,
                stage_name="edges_b",
                planned_items=remaining_b_items,
                docs_by_key=docs_by_key,
                questions_by_key=ws_state["questions_by_key"],
                drafts_by_key=ws_state["drafts_by_key"],
                profiles_by_key=live_profiles,
                model=model,
                tmp_dir=tmp_dir,
                edge_individual_drive_urls=edge_individual_drive_urls,
                individual_drive_url_threshold=edge_individual_drive_url_threshold,
                max_figs_per_img_job=max_figs_per_img_job,
            )
            outputs_b = _execute_jobs(
                jobs=jobs_b,
                batch_dir=batch_dir,
                provider=provider,
                replay_dir=replay_dir,
                allowed_roots=[batch_dir / "public", w / "assets"],
                forbidden_substrings=["private", "reference_answers_sealed", "course_preview"],
                validate_parsed=_val_edge_factory(),
                tool_caller=tool_caller,
                gemini_lock_path=gemini_lock_path,
                web_workers=web_workers,
                shared_web=shared_web,
            )
            for job in jobs_b:
                edges_b_judged.extend(
                    hydrate_and_validate_edge_output(
                        job=job,
                        parsed=outputs_b[job.job_id],
                        docs_by_key=docs_by_key,
                        profiles_by_key=live_profiles,
                        judged_at=judged_at,
                        provenance=provenance_str,
                    )
                )
        all_delta_edges = [*edges_a, *mirror_res["mirrored_edges"], *edges_b_judged]
        manifest["stages"]["judge_remaining"] = {"status": "done", "count": len(edges_b_judged)}

        if until_stage == "JUDGE_REMAINING":
            _save_manifest(batch_dir, manifest)
            return

    # --- VERIFY_EDGES (Unified firewall + lint + dual deliverables + double idempotent import + round-trip) ---
    lint_rep = lint_and_firewall_edges(
        entries=all_delta_edges,
        docs_by_key=docs_by_key,
        profiles_by_key=live_profiles,
        prior_edges=pre_edges_list,
        strict_v3=use_v3_edges,
    )
    write(private_dir / "edges_lint_report.json", lint_rep)
    if not lint_rep["passed"]:
        manifest["state"] = "EDGE_VALIDATION_FAILED"
        _save_manifest(batch_dir, manifest)
        raise PipelineHalt(
            f"Edge firewall/lint failed: errors={len(lint_rep['all_errors'])}, "
            f"blocking_warnings={lint_rep['blocking_warning_count']}",
            exit_code=2,
            state="EDGE_VALIDATION_FAILED",
            details={"errors": lint_rep["all_errors"][:20], "blocking_warnings": lint_rep["blocking_warnings"][:20]},
        )

    # Stage deliverables in tmp_dir before validating & importing so a failed overwrite guard
    # never corrupts previously published files under publish/.
    staged_publish_dir = tmp_dir / "staged_publish"
    staged_publish_dir.mkdir(parents=True, exist_ok=True)
    staged_deliver = build_dual_edge_deliverables(
        entries=all_delta_edges,
        selected_keys=selected_keys,
        docs_by_key=docs_by_key,
        questions_by_key=ws_state["questions_by_key"],
        baseline_fingerprint={
            "b0_bank_sha256": manifest["b0_bank_sha256"],
            "baseline_edge_count": manifest["baseline_edge_count"],
        },
        pre_edges_by_k=pre_edges_by_k,
        publish_dir=staged_publish_dir,
    )

    # Validate internal subset format & bindings too.
    internal_val = native_validate_edges_file(
        ws=w,
        sidecar_path=Path(staged_deliver["internal_path"]),
        exe=exe,
        tmp_dir=tmp_dir,
    )
    # Double idempotent import & exact semantic round-trip E1 == E2 == E0 (+) delta.
    imp_edge_rep = import_edges_twice_and_verify(
        ws=w,
        sidecar_path=Path(staged_deliver["full_path"]),
        exe=exe,
        tmp_dir=tmp_dir,
        pre_edges_by_k=pre_edges_by_k,
        allow_overwrite_existing=bool(manifest.get("allow_overwrite_existing_edges", False)),
        expected_run_id=run_id,
    )

    # Only write final publish deliverables once validation & double-import succeed.
    deliver = build_dual_edge_deliverables(
        entries=all_delta_edges,
        selected_keys=selected_keys,
        docs_by_key=docs_by_key,
        questions_by_key=ws_state["questions_by_key"],
        baseline_fingerprint={
            "b0_bank_sha256": manifest["b0_bank_sha256"],
            "baseline_edge_count": manifest["baseline_edge_count"],
        },
        pre_edges_by_k=pre_edges_by_k,
        publish_dir=publish_dir,
    )

    # In edges-only mode, prove questions / retrieval_profiles / solution_drafts tables were NOT mutated.
    if manifest["mode"] == "edges-only":
        post_hashes = _table_semantic_snapshot(w)
        if post_hashes != manifest["pre_table_hashes"]:
            raise PipelineHalt(
                "edges-only mode unexpectedly modified questions/retrieval_profiles/solution_drafts tables",
                exit_code=1,
            )

    manifest["stages"]["verify_edges"] = {
        "status": "done",
        "lint_summary": {
            "entries": lint_rep["entries"],
            "tiers": lint_rep["tiers"],
            "error_count": lint_rep["error_count"],
            "warning_count": lint_rep["warning_count"],
        },
        "deliverables": deliver,
        "internal_validate": internal_val,
        "import_roundtrip": imp_edge_rep,
    }
    manifest["state"] = "EDGES_VERIFIED"
    _save_manifest(batch_dir, manifest)


def native_validate_edges_file(*, ws: Path, sidecar_path: Path, exe: Path, tmp_dir: Path) -> dict[str, Any]:
    from common import native

    rep = native("edges-validate", ws, "--sidecar", sidecar_path, exe=exe, tmp_dir=tmp_dir)
    if rep.get("valid") is not True or rep.get("source_checked") is not True:
        raise PipelineHalt(f"edges-validate failed for {sidecar_path}: {rep}", exit_code=2)
    return rep


def _write_commit_and_audit(batch_dir: Path, manifest: dict[str, Any], w: Path, *, skip_edges: bool) -> None:
    publish_dir = batch_dir / "publish"
    publish_dir.mkdir(parents=True, exist_ok=True)
    # Desensitized public audit report (zero sealed references, zero cookies/URLs, zero unrelated old question texts).
    audit_doc = {
        "schema_version": 1,
        "run_id": manifest["run_id"],
        "mode": manifest["mode"],
        "rules_version": manifest["rules_version"],
        "edge_rules_version": manifest["edge_rules_version"],
        "exe_sha256": manifest["exe"]["sha256"],
        "b0_bank_sha256": manifest["b0_bank_sha256"],
        "baseline_stats": manifest["baseline_stats"],
        "selected_target_count": len(manifest["selected_keys"]),
        "skip_edges": skip_edges,
        "stages": manifest["stages"],
        "published_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
    }
    audit_path = publish_dir / "audit.json"
    write(audit_path, audit_doc)

    deliverables: dict[str, str] = {"audit.json": digest(audit_path)}
    for name in (
        "package_retrieval_v2.json",
        "package_edges_v1.json",
        "package_edges_internal_v1.json",
        "package_edges_dependencies.json",
    ):
        p = publish_dir / name
        if p.is_file():
            deliverables[name] = digest(p)

    commit_doc = {
        "schema_version": 1,
        "run_id": manifest["run_id"],
        "mode": manifest["mode"],
        "committed_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "deliverables_sha256": deliverables,
        "source_base_sha256": manifest["source_snapshot"]["bank"]["sha256"],
        "post_workspace_stats": inspect_db_counts(w / "bank.sqlite3"),
    }
    write(publish_dir / "commit.json", commit_doc)
    manifest["state"] = "PUBLISHED"
    manifest["commit_sha256"] = digest(publish_dir / "commit.json")
    _save_manifest(batch_dir, manifest)


# ---------------------------------------------------------------------------
# Subcommands: approve-figures, status, verify
# ---------------------------------------------------------------------------

def cmd_approve_figures(*, batch_dir: Path, review_path: Path) -> dict[str, Any]:
    batch_dir = Path(batch_dir).resolve()
    manifest = read(_manifest_path(batch_dir))
    run_id = manifest["run_id"]
    with lock(_batch_lock_path(batch_dir), legacy_init=False, metadata={"run_id": run_id, "cmd": "approve-figures"}):
        fig_records = read(batch_dir / "tikz/compiled_records.json")
        patch = read(review_path)
        _mod02c.apply_figure_approvals(
            work_dir=batch_dir,
            run_id=run_id,
            review_patch=patch,
            figure_records=fig_records,
        )
        status = _mod02c.check_figure_approvals(work_dir=batch_dir, figure_records=fig_records)
        manifest["stages"]["figures"] = {
            "status": "approved_ready_to_embed" if status["all_approved"] else "wait_visual",
            **status,
        }
        _save_manifest(batch_dir, manifest)
        verify_source_unchanged(manifest["source_snapshot"])
        return status


def cmd_status(*, batch_dir: Path) -> dict[str, Any]:
    batch_dir = Path(batch_dir).resolve()
    manifest = read(_manifest_path(batch_dir))
    return {
        "run_id": manifest["run_id"],
        "mode": manifest["mode"],
        "state": manifest.get("state"),
        "selected_count": len(manifest.get("selected_keys") or []),
        "blocked_event": manifest.get("blocked_event"),
        "stages": {k: v.get("status") if isinstance(v, dict) else v for k, v in (manifest.get("stages") or {}).items()},
        "published": (batch_dir / "publish/commit.json").is_file(),
    }


def cmd_verify(*, batch_dir: Path) -> dict[str, Any]:
    batch_dir = Path(batch_dir).resolve()
    manifest = read(_manifest_path(batch_dir))
    tmp_dir = init_runtime(Path(manifest["tmp_dir"]))
    exe = _verify_manifest_exe(manifest)
    w = Path(manifest["w"])
    publish_dir = batch_dir / "publish"

    verify_source_unchanged(manifest["source_snapshot"])
    commit_path = publish_dir / "commit.json"
    if not commit_path.is_file():
        raise PipelineHalt("Batch has not been published yet (missing publish/commit.json)", exit_code=2)
    commit = read(commit_path)

    for fname, expected_sha in (commit.get("deliverables_sha256") or {}).items():
        fp = publish_dir / fname
        if not fp.is_file() or digest(fp) != expected_sha:
            raise PipelineHalt(f"Deliverable checksum mismatch or missing: {fname}", exit_code=1)

    checks: dict[str, Any] = {"source_unchanged": True, "deliverable_hashes_ok": True}
    prof_path = publish_dir / "package_retrieval_v2.json"
    if prof_path.is_file():
        entries = read(prof_path)["entries"]
        checks["profiles_validate"] = strict_validate_sidecar(
            ws=w,
            sidecar_path=prof_path,
            exe=exe,
            tmp_dir=tmp_dir,
            expected_count=len(entries),
            allow_style_warnings=False,
        )
    for ename in ("package_edges_v1.json", "package_edges_internal_v1.json"):
        ep = publish_dir / ename
        if ep.is_file():
            checks[f"validate_{ename}"] = native_validate_edges_file(ws=w, sidecar_path=ep, exe=exe, tmp_dir=tmp_dir)
    return {"ok": True, "run_id": manifest["run_id"], "mode": manifest["mode"], "checks": checks}


# ---------------------------------------------------------------------------
# CLI Entrypoint
# ---------------------------------------------------------------------------

def build_parser() -> argparse.ArgumentParser:
    ap = argparse.ArgumentParser(description=__doc__)
    sub = ap.add_subparsers(dest="command", required=True)

    p_plan = sub.add_parser("plan", help="Clone baseline DB into B0/W, import ZIP or select existing targets, freeze plan")
    p_plan.add_argument("--mode", choices=("package", "edges-only"), required=True)
    p_plan.add_argument("--batch-dir", type=Path, required=True)
    p_plan.add_argument("--base-data-dir", type=Path, default=DEFAULT_BASE_DATA_DIR)
    p_plan.add_argument("--zip", dest="zip_path", type=Path)
    p_plan.add_argument("--course-id", type=str)
    p_plan.add_argument("--existing-source-keys", type=Path)
    p_plan.add_argument("--exe", type=Path)
    p_plan.add_argument("--allow-stale-exe", action="store_true")
    p_plan.add_argument("--top-k", type=int, default=12)
    p_plan.add_argument("--use-incoming", nargs="+")
    p_plan.add_argument("--allow-overwrite-existing-edges", action="store_true")
    p_plan.add_argument("--require-full-coverage", action="store_true")

    def _add_run_args(p: argparse.ArgumentParser) -> None:
        p.add_argument("--batch-dir", type=Path, required=True)
        p.add_argument("--provider", choices=("replay", "web", "manual"), default="replay")
        p.add_argument("--replay-dir", type=Path)
        p.add_argument("--model", default=DEFAULT_MODEL)
        p.add_argument(
            "--workers",
            type=int,
            choices=tuple(range(1, MAX_WEB_WORKERS + 1)),
            default=default_web_workers(),
            help="Concurrent Gemini Web worker slots inside one persistent MCP session (default 3; 4 opt-in)",
        )
        p.add_argument("--web-scope", help="Comma-separated outbound authorization scopes (e.g. new,old,ref)")
        p.add_argument("--local-compare-only", action="store_true")
        p.add_argument("--require-reference-resolution", action="store_true")
        p.add_argument("--until", dest="until_stage")
        p.add_argument("--skip-edges", action="store_true")
        p.add_argument("--judged-at")
        p.add_argument(
            "--edge-individual-drive-urls",
            dest="edge_individual_drive_urls",
            action="store_true",
            default=None,
            help="Send individual canonical <asset_sha256>.png Drive URLs per edge job up to threshold (default ON when GEMINI_MCP_DRIVE_MODE=always)",
        )
        p.add_argument(
            "--no-edge-individual-drive-urls",
            dest="edge_individual_drive_urls",
            action="store_false",
            help="Disable individual Drive URLs and fall back to 2x2 SHEET collages",
        )
        p.add_argument(
            "--edge-individual-drive-url-threshold",
            type=int,
            default=None,
            help="Max unique figures per edge job to send as individual Drive URLs before falling back to 2x2 SHEET collages (default 18)",
        )
        p.add_argument(
            "--max-figs-per-img-job",
            type=int,
            default=None,
            help="Max unique figures packed into one image edge judging job (defaults to 32; set <= threshold to avoid SHEET collages)",
        )
        p.add_argument(
            "--v3-mode",
            action="store_true",
            default=False,
            help="Enable Retrieval V3 mode (inline draft_attribution + Rust preclassify gating + prototype-first symmetric cluster edges)",
        )
        p.add_argument(
            "--no-bidirectional-edges",
            action="store_true",
            default=False,
            help="Disable single-pass bidirectional judging of mutual edge pairs (legacy unidirectional edges_a/edges_b mode)",
        )

    p_run = sub.add_parser("run", help="Execute planned stages until completion or gate pause")
    _add_run_args(p_run)

    p_res = sub.add_parser("resume", help="Resume a paused or blocked batch")
    _add_run_args(p_res)
    p_res.add_argument("--ack-blocked", help="Acknowledge blocked event_id after access restoration")
    p_res.add_argument("--manual-compare", type=Path, help="Apply human manual_compare.json")

    p_app = sub.add_parser("approve-figures", help="Apply partial or full per-figure visual review patch")
    p_app.add_argument("--batch-dir", type=Path, required=True)
    p_app.add_argument("--review", type=Path, required=True)

    p_st = sub.add_parser("status", help="Inspect current batch status")
    p_st.add_argument("--batch-dir", type=Path, required=True)

    p_ver = sub.add_parser("verify", help="Verify published deliverables and source DB immutability")
    p_ver.add_argument("--batch-dir", type=Path, required=True)
    return ap


def main(argv: list[str] | None = None) -> int:
    ap = build_parser()
    args = ap.parse_args(argv)
    try:
        if args.command == "plan":
            res = cmd_plan(
                mode=args.mode,
                batch_dir=args.batch_dir,
                base_data_dir=args.base_data_dir,
                zip_path=args.zip_path,
                course_id=args.course_id,
                existing_source_keys=args.existing_source_keys,
                exe_path=args.exe,
                allow_stale_exe=args.allow_stale_exe,
                top_k=args.top_k,
                use_incoming=args.use_incoming,
                allow_overwrite_existing_edges=args.allow_overwrite_existing_edges,
                require_full_coverage=args.require_full_coverage,
            )
        elif args.command in ("run", "resume"):
            web_scopes = args.web_scope.split(",") if args.web_scope else None
            res = cmd_run(
                batch_dir=args.batch_dir,
                provider=args.provider,
                replay_dir=args.replay_dir,
                model=args.model,
                web_scopes=web_scopes,
                workers=args.workers,
                local_compare_only=args.local_compare_only,
                require_reference_resolution=args.require_reference_resolution,
                until_stage=args.until_stage,
                skip_edges=args.skip_edges,
                ack_blocked=getattr(args, "ack_blocked", None),
                manual_compare_path=getattr(args, "manual_compare", None),
                judged_at=args.judged_at,
                edge_individual_drive_urls=getattr(args, "edge_individual_drive_urls", None),
                edge_individual_drive_url_threshold=getattr(args, "edge_individual_drive_url_threshold", None),
                max_figs_per_img_job=getattr(args, "max_figs_per_img_job", None),
                bidirectional_edges=not bool(getattr(args, "no_bidirectional_edges", False)),
                v3_mode=bool(getattr(args, "v3_mode", False)),
            )
        elif args.command == "approve-figures":
            res = cmd_approve_figures(batch_dir=args.batch_dir, review_path=args.review)
        elif args.command == "status":
            res = cmd_status(batch_dir=args.batch_dir)
        elif args.command == "verify":
            res = cmd_verify(batch_dir=args.batch_dir)
        else:
            raise PipelineHalt(f"Unknown command: {args.command}", exit_code=2)
        print(json.dumps(res, ensure_ascii=False, indent=2))
        return 0
    except PipelineHalt as exc:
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
    except ValueError as exc:
        print(json.dumps({"ok": False, "exit_code": 2, "error": str(exc)}, ensure_ascii=False, indent=2), file=sys.stderr)
        return 2
    except Exception as exc:
        print(json.dumps({"ok": False, "exit_code": 1, "error": str(exc)}, ensure_ascii=False, indent=2), file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
