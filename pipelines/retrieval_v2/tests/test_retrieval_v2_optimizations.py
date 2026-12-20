"""Offline unit tests for Retrieval V2 P0/P1/P2 speed, caching, bidirectional edge, and TikZ optimizations.

Strictly offline (zero live Gemini calls), zero prod DB mutations, zero writes to C: drive.
"""
from __future__ import annotations

from concurrent.futures import ThreadPoolExecutor
import hashlib
import importlib
import json
import os
from pathlib import Path
import shutil
import sqlite3
import sys
import threading
import time
import unittest
from unittest.mock import patch

from PIL import Image

PIPE_DIR = Path(__file__).resolve().parents[1]
if str(PIPE_DIR) not in sys.path:
    sys.path.insert(0, str(PIPE_DIR))

SCRATCH_ROOT = PIPE_DIR.parents[1] / ".build/pkg_v2_opt_unit_tests"


def tearDownModule() -> None:
    if SCRATCH_ROOT.exists():
        shutil.rmtree(SCRATCH_ROOT, ignore_errors=True)


def _fresh_dir(name: str) -> Path:
    d = SCRATCH_ROOT / name
    if d.exists():
        shutil.rmtree(d)
    d.mkdir(parents=True, exist_ok=True)
    return d


class TestWebRunnerDriveEnvStaggerAndTreeFallback(unittest.TestCase):
    def test_drive_env_fallback_no_clobber_and_default_min_interval(self) -> None:
        import web_runner as wr

        self.assertEqual(wr.CONCURRENT_POLL_SLEEP, 1.0)
        d = _fresh_dir("web_env_cfg")
        cfg = d / "mcp_config.json"
        cfg.write_text(
            json.dumps(
                {
                    "mcpServers": {
                        "gemini-web": {
                            "env": {
                                "GEMINI_MCP_DRIVE_REMOTE": "gdrive:gemini_mcp_cache",
                                "GEMINI_MCP_DRIVE_MODE": "always",
                                "GEMINI_MCP_DRIVE_PUBLIC_LINKS": "true",
                                "GEMINI_MCP_PROXY": "http://127.0.0.1:10809",
                            }
                        }
                    }
                }
            ),
            encoding="utf-8",
        )

        # 1. Inherits Drive vars & proxy from mcp_config.json when unset, defaults MIN_INTERVAL to 7.0!
        env1 = wr.build_mcp_server_env(workers=4, base_env={}, mcp_config_path=cfg)
        self.assertEqual(env1["GEMINI_MCP_DRIVE_REMOTE"], "gdrive:gemini_mcp_cache")
        self.assertEqual(env1["GEMINI_MCP_DRIVE_MODE"], "always")
        self.assertEqual(env1["GEMINI_MCP_DRIVE_PUBLIC_LINKS"], "true")
        self.assertEqual(env1["GEMINI_MCP_PROXY"], "http://127.0.0.1:10809")
        self.assertEqual(env1["GEMINI_MCP_MIN_INTERVAL"], "7.0")
        self.assertTrue(wr.is_drive_enabled(env1))

        # 2. Never clobbers explicit caller os.environ GEMINI_MCP_PROXY or GEMINI_MCP_MIN_INTERVAL!
        env2 = wr.build_mcp_server_env(
            workers=4,
            base_env={
                "GEMINI_MCP_PROXY": "http://127.0.0.1:9999",
                "GEMINI_MCP_MIN_INTERVAL": "4.5",
            },
            mcp_config_path=cfg,
            max_files=14,
        )
        self.assertEqual(env2["GEMINI_MCP_PROXY"], "http://127.0.0.1:9999")
        self.assertEqual(env2["GEMINI_MCP_MIN_INTERVAL"], "4.5")
        self.assertEqual(env2["GEMINI_MCP_MAX_FILES"], "14")

        # 3. Missing config file fails safely -> Drive disabled -> local multi-worker MIN_INTERVAL 20.0
        env3 = wr.build_mcp_server_env(workers=3, base_env={}, mcp_config_path=d / "missing.json")
        self.assertFalse(wr.is_drive_enabled(env3))
        self.assertEqual(env3["GEMINI_MCP_MIN_INTERVAL"], "20.0")

    def test_wire_only_upload_mode_stagger_bypass_and_drive_logging(self) -> None:
        from common import digest
        import web_runner as wr

        d = _fresh_dir("web_stagger_bypass")
        pub = d / "public"
        pub.mkdir(parents=True, exist_ok=True)
        f1 = pub / "pkt1.md"
        f2 = pub / "pkt2.md"
        f1.write_text("# p1", encoding="utf-8")
        f2.write_text("# p2", encoding="utf-8")

        seen_args: list[dict] = []

        def fake_tool(name: str, args: dict) -> dict:
            if name == "gemini_list_task_models":
                return {"usable": True, "models": [{"name": "gemini-neon-task", "available": True}]}
            if name == "gemini_run_task":
                seen_args.append(dict(args))
                return {
                    "status": "succeeded",
                    "task_id": f"t_{len(seen_args)}",
                    "model": args["model"],
                    "linked_drive_files": [{"name": "pkt.md", "cache_hit": True}],
                    "upload_routing": "drive_link",
                    "text": '{"ok": true}',
                }
            raise AssertionError(f"Unexpected tool {name}")

        jobs = [
            wr.TransportJob(
                job_id="j_file_1",
                stage="edges_a",
                input_sha256="1" * 64,
                model="gemini-neon-task",
                prompt="p1",
                files=[{"path": str(f1.resolve()), "sha256": digest(f1)}],
            ),
            wr.TransportJob(
                job_id="j_file_2",
                stage="edges_a",
                input_sha256="2" * 64,
                model="gemini-neon-task",
                prompt="p2",
                files=[{"path": str(f2.resolve()), "sha256": digest(f2)}],
            ),
            wr.TransportJob(
                job_id="j_nofile",
                stage="edges_a",
                input_sha256="3" * 64,
                model="gemini-neon-task",
                prompt="p3",
                files=[],
            ),
        ]

        # Even with huge upload_spacing=20.0, Drive-linked & 0-file jobs MUST bypass the 20s stagger!
        wt = wr.WebGeminiTransport(
            lock_path=d / "g.lock",
            workers=3,
            min_pace_seconds=0.0,
            upload_spacing=20.0,
            poll_sleep=0.01,
            tool_caller=fake_tool,
            drive_enabled=True,
        )
        t0 = time.monotonic()
        res = wt.run_jobs(jobs, jobs_root=d / "jobs", allowed_roots=[pub])
        elapsed = time.monotonic() - t0
        self.assertEqual(len(res), 3)
        self.assertLess(elapsed, 5.0, f"Drive-linked & 0-file jobs must bypass 20s stagger (took {elapsed:.2f}s)")

        # Wire-only upload_mode="drive" passed for file jobs, omitted for 0-file job.
        file_calls = [a for a in seen_args if a.get("files")]
        nofile_calls = [a for a in seen_args if not a.get("files")]
        self.assertEqual(len(file_calls), 2)
        self.assertTrue(all(a.get("upload_mode") == "drive" for a in file_calls))
        self.assertEqual(len(nofile_calls), 1)
        self.assertNotIn("upload_mode", nofile_calls[0])

        # Raw log records linked_drive_files & upload_routing.
        raw1 = json.loads((d / "jobs/edges_a/j_file_1/raw_attempt_1.json").read_text(encoding="utf-8"))
        self.assertEqual(raw1["upload_routing"], "drive_link")
        self.assertEqual(len(raw1["linked_drive_files"]), 1)

        # Checkpoint compatibility: switching upload_mode="local" still hits completed.json because upload_mode is wire-only!
        seen_args.clear()
        wt_local = wr.WebGeminiTransport(
            lock_path=d / "g.lock",
            workers=3,
            min_pace_seconds=0.0,
            upload_spacing=0.0,
            poll_sleep=0.01,
            tool_caller=fake_tool,
            drive_enabled=False,
            upload_mode="local",
        )
        res_cached = wt_local.run_jobs(jobs, jobs_root=d / "jobs", allowed_roots=[pub])
        self.assertEqual(res_cached, res)
        self.assertEqual(seen_args, [], "upload_mode must be wire-only and never bust completed.json checkpoints")

    def test_extract_json_payload_strict_tree_view_fallback(self) -> None:
        from web_runner import extract_json_payload

        # Real Gemini English/Chinese Tree-view dump format (omitting closing braces/brackets).
        tree_text = "\n".join(
            [
                "JSON",
                "Tree",
                "代码",
                "{",
                "Copy path",
                "batch_id",
                ":",
                '"edges_b_007_text"',
                "Copy path",
                "entries",
                ":",
                "[",
                "Copy path",
                "0",
                ":",
                "{",
                "Copy path",
                "source_key",
                ":",
                '"k1"',
                "Copy path",
                "tier",
                ":",
                '"variant"',
                "Copy path",
                "tags",
                ":",
                "[",
                "Copy path",
                "0",
                ":",
                '"a"',
                "Copy path",
                "1",
                ":",
                '"b"',
                "Copy path",
                "empty_list",
                ":",
                "[]",
                "Copy path",
                "1",
                ":",
                "{",
                "Copy path",
                "source_key",
                ":",
                '"k2"',
                "Copy path",
                "tier",
                ":",
                '"related"',
                "Copy path",
            ]
        )
        parsed = extract_json_payload(tree_text)
        self.assertEqual(parsed["batch_id"], "edges_b_007_text")
        self.assertEqual(len(parsed["entries"]), 2)
        self.assertEqual(parsed["entries"][0]["source_key"], "k1")
        self.assertEqual(parsed["entries"][0]["tags"], ["a", "b"])
        self.assertEqual(parsed["entries"][0]["empty_list"], [])
        self.assertEqual(parsed["entries"][1]["tier"], "related")

        # zh-CN header variant (树视图 + Code + 复制路径)
        zh_tree = "\n".join(
            [
                "JSON",
                "树视图",
                "Code",
                "{",
                "复制路径",
                "ok",
                ":",
                "true",
                "复制路径",
                "score",
                ":",
                "95",
            ]
        )
        self.assertEqual(extract_json_payload(zh_tree), {"ok": True, "score": 95})

        # Bare "JSON" / header-only / corrupt tree MUST raise ValueError!
        for bad in ("", "JSON", "JSON\nTree\n代码", "JSON\nTree\n代码\n{\nCopy path\n0\n:\n1"):
            with self.assertRaises(ValueError, msg=f"Should reject {bad!r}"):
                extract_json_payload(bad)

        # Transient MCP errors from gemini-web-mcp P0 fixes are recognized cleanly.
        from web_runner import _is_transient_transport_error

        self.assertTrue(_is_transient_transport_error({"status": "failed", "error": {"message": "MODEL_PICKER_UNAVAILABLE: timeout"}}))
        self.assertTrue(_is_transient_transport_error({"status": "failed", "error": {"message": "INCOMPLETE_JSON_RESPONSE: stuck"}}))


class TestPackageEdgesMirrorDedupBidirectionalAndPacking(unittest.TestCase):
    def _fixture(self):
        profiles = {
            "n1": {
                "source_key": "n1",
                "status": "usable",
                "domain": "geometry",
                "curriculum_nodes": ["pep:8a:14.2"],
                "parts": [{"scope": "整题", "goal": "prove", "model_id": "congruence_direct", "secondary_models": []}],
            },
            "n2": {
                "source_key": "n2",
                "status": "usable",
                "domain": "geometry",
                "curriculum_nodes": ["pep:8a:14.2"],
                "parts": [
                    {"scope": "第（1）问", "goal": "prove", "model_id": "congruence_direct", "secondary_models": []},
                    {"scope": "第（2）问", "goal": "find_length", "model_id": "congruence_direct", "secondary_models": []},
                ],
            },
            "o1": {
                "source_key": "o1",
                "status": "usable",
                "domain": "geometry",
                "curriculum_nodes": ["pep:8a:14.2"],
                "parts": [{"scope": "整题", "goal": "prove", "model_id": "congruence_direct", "secondary_models": []}],
            },
            "o_8b": {
                "source_key": "o_8b",
                "status": "usable",
                "domain": "geometry",
                "curriculum_nodes": ["pep:8b:19.1"],
                "parts": [{"scope": "整题", "goal": "prove", "model_id": "congruence_direct", "secondary_models": []}],
            },
            "o_concept": {
                "source_key": "o_concept",
                "status": "usable",
                "domain": "geometry",
                "curriculum_nodes": ["pep:8a:14.2"],
                "parts": [{"scope": "整题", "goal": "definition", "model_id": "congruence_direct", "secondary_models": []}],
            },
        }
        docs = {
            k: {
                "id": idx,
                "source_key": k,
                "domain": "geometry",
                "curriculum_nodes": profiles[k]["curriculum_nodes"],
                "content_digest": f"{idx:064x}",
                "asset_hashes": {},
                "approved_images": [],
            }
            for idx, k in enumerate(profiles, 1)
        }
        qs = {k: {"id": docs[k]["id"], "question_type": "解答题", "pages": [{"html": f"<p>{k}</p>"}]} for k in profiles}
        drafts = {k: {"draft": {"html": "<p>解：略.</p>"}} for k in profiles}
        return profiles, docs, qs, drafts

    def test_apply_mirrors_rerun_dedup_and_scope_supersede(self) -> None:
        from package_edges import apply_mirrors_for_plan_b

        profiles, docs, _, _ = self._fixture()
        stale_existing = [
            {
                "source_key": "n1",
                "source_scope": "整题",
                "target_key": "o1",
                "target_scope": "整题",
                "tier": "variant",
                "reason_zh": "旧版理由：两题均通过公共边与夹角条件运用SAS判定三角形全等并证对应边相等。",
                "diff_zh": "本题：旧条件；候选题：旧条件。",
                "source_digest": "f" * 64,  # stale digest!
                "source_asset_hashes": {},
                "target_digest": docs["o1"]["content_digest"],
                "target_asset_hashes": {},
                "judged_at": "2026-12-01",
                "provenance": "old",
            },
            # Also test stale old scope on n2 -> o1 superseded by fresh scope 第（1）问.
            {
                "source_key": "n2",
                "source_scope": "整题",
                "target_key": "o1",
                "target_scope": "整题",
                "tier": "related",
                "reason_zh": "旧版理由：两题均涉及三角形全等判定与线段转化思路。",
                "diff_zh": "本题：旧多问整题；候选题：单问。",
                "source_digest": "e" * 64,
                "source_asset_hashes": {},
                "target_digest": docs["o1"]["content_digest"],
                "target_asset_hashes": {},
                "judged_at": "2026-12-01",
                "provenance": "old",
            },
        ]
        fresh_a = [
            {
                "source_key": "n1",
                "source_scope": "整题",
                "target_key": "o1",
                "target_scope": "整题",
                "tier": "variant",
                "reason_zh": "两题均通过公共边与夹角条件运用SAS判定三角形全等并求证对应边相等。",
                "diff_zh": "本题：已知中点与等腰条件；候选题：已知角平分线与垂直条件。",
                "source_digest": docs["n1"]["content_digest"],
                "source_asset_hashes": {},
                "target_digest": docs["o1"]["content_digest"],
                "target_asset_hashes": {},
                "judged_at": "2026-12-20",
                "provenance": "fresh",
            },
            {
                "source_key": "n2",
                "source_scope": "第（1）问",
                "target_key": "o1",
                "target_scope": "整题",
                "tier": "variant",
                "reason_zh": "两题均利用角平分线与公共边构造SAS三角形全等求证对应线段相等。",
                "diff_zh": "本题：第（1）问先证全等；候选题：单问直接证明对应边相等。",
                "source_digest": docs["n2"]["content_digest"],
                "source_asset_hashes": {},
                "target_digest": docs["o1"]["content_digest"],
                "target_asset_hashes": {},
                "judged_at": "2026-12-20",
                "provenance": "fresh",
            },
        ]

        res = apply_mirrors_for_plan_b(
            plan_b=[
                {"source_key": "o1", "target_key": "n1"},
                {"source_key": "o1", "target_key": "n2"},
            ],
            finalized_a_edges=fresh_a,
            existing_edges=stale_existing,
            docs_by_key=docs,
            profiles_by_key=profiles,
        )
        # Previously BOTH failed with multi_scope_reverse(2); now BOTH mirror cleanly!
        self.assertEqual(res["mirrored_count"], 2)
        self.assertEqual(res["remaining_count"], 0)
        self.assertEqual(res["mirrored_edges"][1]["target_scope"], "第（1）问")

        # True multi-scope in fresh finalized_a_edges still stays conservative -> judge independently.
        multi_a = [
            *fresh_a,
            {
                **fresh_a[1],
                "source_scope": "第（2）问",
            },
        ]
        res_multi = apply_mirrors_for_plan_b(
            plan_b=[{"source_key": "o1", "target_key": "n2"}],
            finalized_a_edges=multi_a,
            existing_edges=[],
            docs_by_key=docs,
            profiles_by_key=profiles,
        )
        self.assertEqual(res_multi["mirrored_count"], 0)
        self.assertEqual(res_multi["remaining_count"], 1)
        self.assertEqual(res_multi["audit_log"][0]["reason"], "multi_scope_reverse(2)")

        # Bidirectional-covered pair already present in finalized_a_edges is recognized & not duplicated.
        bidir_a = [
            *fresh_a,
            {
                **fresh_a[0],
                "source_key": "o1",
                "target_key": "n1",
                "source_digest": docs["o1"]["content_digest"],
                "target_digest": docs["n1"]["content_digest"],
            },
        ]
        res_bidir = apply_mirrors_for_plan_b(
            plan_b=[{"source_key": "o1", "target_key": "n1"}],
            finalized_a_edges=bidir_a,
            existing_edges=[],
            docs_by_key=docs,
            profiles_by_key=profiles,
        )
        self.assertEqual(res_bidir["bidirectional_covered_count"], 1)
        self.assertEqual(res_bidir["mirrored_count"], 0)
        self.assertEqual(res_bidir["remaining_count"], 0)

    def test_bidirectional_plan_parsing_asymmetric_direction_and_firewall(self) -> None:
        from package_edges import (
            build_edge_jobs,
            hydrate_and_validate_edge_output,
            lint_and_firewall_edges,
            prepare_bidirectional_plan,
        )

        d = _fresh_dir("bidir_edges")
        profiles, docs, qs, drafts = self._fixture()
        edge_plan = {
            "plan_A": [
                {"source_key": "n1", "target_key": "n2"},
                {"source_key": "n2", "target_key": "n1"},  # mutual NN -> collapsed to 1 bidirectional!
                {"source_key": "n1", "target_key": "o_8b"},  # mutual NO <-> ON!
                {"source_key": "n1", "target_key": "o_concept"},  # unidirectional NO!
            ],
            "plan_B": [
                {"source_key": "o_8b", "target_key": "n1"},  # mutual ON -> covered by edges_a!
                {"source_key": "o1", "target_key": "n1"},  # non-mutual ON -> pipelined!
            ],
        }
        bp = prepare_bidirectional_plan(edge_plan)
        self.assertEqual(bp["mutual_nn_count"], 1)
        self.assertEqual(bp["mutual_cross_count"], 1)
        self.assertEqual(bp["skipped_nn_reverses"], 1)
        self.assertEqual(len(bp["plan_a_items"]), 3)
        self.assertEqual([(x["source_key"], x["target_key"]) for x in bp["plan_b_non_mutual"]], [("o1", "n1")])

        jobs = build_edge_jobs(
            work_dir=d,
            stage_name="edges_a",
            planned_items=bp["plan_a_items"],
            docs_by_key=docs,
            questions_by_key=qs,
            drafts_by_key=drafts,
            profiles_by_key=profiles,
        )
        self.assertEqual(len(jobs), 1)
        job = jobs[0]
        # 2 bidirectional pairs (4 dirs) + 1 unidirectional pair (1 dir) = 5 expected directed pairs!
        self.assertEqual(len(job.metadata["expected_pairs"]), 5)
        self.assertEqual(len(job.metadata["bidirectional_pairs"]), 2)

        # Valid asymmetric bidirectional output: n1(8a)->o_8b(8b) = related, o_8b(8b)->n1(8a) = variant!
        parsed_ok = {
            "batch_id": job.job_id,
            "entries": [
                {
                    "source_key": "n1",
                    "source_scope": "整题",
                    "target_key": "n2",
                    "target_scope": "第（1）问",
                    "bidirectional": True,
                    "tier": "variant",
                    "reason_zh": "两题均通过公共边与夹角条件运用SAS判定三角形全等并求证对应边相等。",
                    "diff_zh": "本题：单问直接证全等；候选题：第（1）问先证全等为后续铺垫。",
                    "reverse_tier": "variant",
                },
                {
                    "source_key": "n1",
                    "source_scope": "整题",
                    "target_key": "o_8b",
                    "target_scope": "整题",
                    "bidirectional": True,
                    "tier": "related",
                    "reason_zh": "八上全等推导可为八下几何定理证明提供前置铺垫，存在跨学段跨度。",
                    "diff_zh": "本题：八上直接用全等判定求证；候选题：八下需叠加新学定理综合推导。",
                    "reverse_tier": "variant",
                    "reverse_reason_zh": "八下全等证明题可回溯巩固八上核心SAS全等判定方法，核心构造同型。",
                    "reverse_diff_zh": "本题：八下定理背景下的全等推导；候选题：八上基础全等判定证明。",
                },
                {
                    "source_key": "n1",
                    "source_scope": "整题",
                    "target_key": "o_concept",
                    "target_scope": "整题",
                    "tier": "related",
                    "reason_zh": "两题共享全等三角形判定知识点，一方为证明实作、一方为概念识记。",
                    "diff_zh": "本题：证明三角形全等；候选题：默写全等三角形判定定义概念。",
                },
            ],
        }
        entries = hydrate_and_validate_edge_output(
            job=job,
            parsed=parsed_ok,
            docs_by_key=docs,
            profiles_by_key=profiles,
            judged_at="2026-12-20",
            provenance="test",
        )
        self.assertEqual(len(entries), 5)
        lrep = lint_and_firewall_edges(entries=entries, docs_by_key=docs, profiles_by_key=profiles)
        self.assertTrue(lrep["passed"], f"Expected clean lint: {lrep}")

        # Violating 8a->8b direction rule on forward side MUST fail lint_and_firewall_edges!
        bad_8a_8b = json.loads(json.dumps(parsed_ok))
        bad_8a_8b["entries"][1]["tier"] = "variant"
        entries_bad_dir = hydrate_and_validate_edge_output(
            job=job, parsed=bad_8a_8b, docs_by_key=docs, profiles_by_key=profiles, judged_at="2026-12-20", provenance="test"
        )
        lrep_bad = lint_and_firewall_edges(entries=entries_bad_dir, docs_by_key=docs, profiles_by_key=profiles)
        self.assertFalse(lrep_bad["passed"])

        # Violating concept firewall MUST fail lint_and_firewall_edges!
        bad_concept = json.loads(json.dumps(parsed_ok))
        bad_concept["entries"][2]["tier"] = "variant"
        entries_bad_c = hydrate_and_validate_edge_output(
            job=job, parsed=bad_concept, docs_by_key=docs, profiles_by_key=profiles, judged_at="2026-12-20", provenance="test"
        )
        lrep_bad_c = lint_and_firewall_edges(entries=entries_bad_c, docs_by_key=docs, profiles_by_key=profiles)
        self.assertFalse(lrep_bad_c["passed"])

        # Missing explicit reverse_tier on bidirectional row MUST raise ValueError!
        bad_missing_rev = json.loads(json.dumps(parsed_ok))
        del bad_missing_rev["entries"][0]["reverse_tier"]
        with self.assertRaises(ValueError):
            hydrate_and_validate_edge_output(
                job=job, parsed=bad_missing_rev, docs_by_key=docs, profiles_by_key=profiles, judged_at="2026-12-20", provenance="test"
            )

    def test_balanced_packing_jaccard_hub_clustering_verify_batch_16_and_individual_drive_urls(self) -> None:
        from common import digest
        from package_content import build_verify_jobs
        from package_edges import (
            DEFAULT_EDGE_IMG_PAIRS_PER_JOB,
            DEFAULT_EDGE_TEXT_PAIRS_PER_JOB,
            _cluster_pairs_by_jaccard_hub,
            build_edge_jobs,
        )
        from prepare_package_batch import balanced_chunks
        from web_runner import validate_job_attachments

        self.assertEqual(DEFAULT_EDGE_TEXT_PAIRS_PER_JOB, 42)
        self.assertEqual(DEFAULT_EDGE_IMG_PAIRS_PER_JOB, 24)
        self.assertEqual(sorted(len(c) for c in balanced_chunks(list(range(45)), 42)), [22, 23])

        # Jaccard hub clustering puts h1 & h9 adjacent because both share o1..o5, ahead of disjoint h2!
        items = (
            [{"source_key": "h1", "target_key": f"o{i}"} for i in range(1, 6)]
            + [{"source_key": "h2", "target_key": f"o{i}"} for i in range(6, 11)]
            + [{"source_key": "h9", "target_key": f"o{i}"} for i in range(1, 6)]
        )
        clustered = _cluster_pairs_by_jaccard_hub(items)
        hub_order = list(dict.fromkeys(x["source_key"] for x in clustered))
        self.assertEqual(hub_order, ["h1", "h9", "h2"])

        # verify_ref default batch_size=16 with balanced chunks (18 -> 9 + 9 instead of 16 + 2)
        d = _fresh_dir("verify_16_and_drive_urls")
        blind_items = {}
        sealed_refs = {}
        local_cmp = {}
        exp_by_key = {}
        for i in range(1, 19):
            sk = f"k{i:02d}"
            blind_items[sk] = {"answer_html": f"<p>{i}</p>", "answer_html_sha256": f"{i:064x}"}
            sealed_refs[sk] = {"reference_answer_html": f"<p>{i}</p>"}
            local_cmp[sk] = {"has_reference": True, "scope_verdicts": {"整题": {"verdict": "uncertain"}}}
            exp_by_key[sk] = {"content_digest": f"{i:064x}", "pages": [{"html": f"<p>Q{i}</p>"}]}
        v_jobs, _ = build_verify_jobs(
            work_dir=d / "vwork",
            blind_lock={"items": blind_items},
            sealed_refs=sealed_refs,
            local_compare=local_cmp,
            exp_by_key=exp_by_key,
        )
        self.assertEqual(len(v_jobs), 2)
        self.assertEqual([len(j.metadata["expected_pairs"]) for j in v_jobs], [9, 9])

        # Opt-in --edge-individual-drive-urls (<=12 figs => individual canonical PNGs, 0 SHEETs, <=14 attachments!)
        assets_dir = d / "assets"
        assets_dir.mkdir(parents=True, exist_ok=True)
        cache_dir = d / "global_png_cache"
        docs = {}
        qs = {}
        drafts = {}
        profs = {}
        for i in range(1, 11):
            sk = f"course:t:q{i}"
            p = assets_dir / f"a{i}.png"
            Image.new("RGB", (100, 80), (i * 20, 100, 150)).save(p, "PNG")
            sha = digest(p)
            docs[sk] = {
                "id": i,
                "source_key": sk,
                "domain": "geometry",
                "curriculum_nodes": ["pep:8a:14.2"],
                "content_digest": f"{i:064x}",
                "asset_hashes": {f"assets/a{i}.png": sha},
                "approved_images": [str(p.resolve())],
            }
            qs[sk] = {"id": i, "question_type": "解答题", "pages": [{"html": f'<img src="assets/a{i}.png"/>'}]}
            drafts[sk] = {"draft": {"html": "<p>解：略.</p>"}}
            profs[sk] = {"parts": [{"scope": "整题", "goal": "prove", "model_id": "congruence_direct"}]}
        pairs_10 = [{"source_key": "course:t:q1", "target_key": f"course:t:q{i}"} for i in range(2, 11)]

        with patch.dict(os.environ, {"RETRIEVAL_V2_PNG_CACHE_DIR": str(cache_dir)}):
            # Default False -> 10 figs > 8 slots => SHEET_*.png
            jobs_default = build_edge_jobs(
                work_dir=d / "edge_default",
                stage_name="edges_a",
                planned_items=pairs_10,
                docs_by_key=docs,
                questions_by_key=qs,
                drafts_by_key=drafts,
                profiles_by_key=profs,
            )
            self.assertTrue(any(Path(f["path"]).name.startswith("SHEET_") for f in jobs_default[0].files))
            self.assertFalse(jobs_default[0].metadata.get("individual_drive_urls"))

            # Opt-in True (10 figs <= 12 threshold) => individual IMG_*.png, 0 SHEETs, 12 total files passes validation!
            jobs_drive = build_edge_jobs(
                work_dir=d / "edge_drive",
                stage_name="edges_a",
                planned_items=pairs_10,
                docs_by_key=docs,
                questions_by_key=qs,
                drafts_by_key=drafts,
                profiles_by_key=profs,
                edge_individual_drive_urls=True,
            )
            self.assertEqual(len(jobs_drive), 1)
            self.assertTrue(jobs_drive[0].metadata.get("individual_drive_urls"))
            self.assertEqual(jobs_drive[0].metadata.get("upload_mode"), "drive")
            self.assertEqual(len(jobs_drive[0].files), 12)  # 2 md + 10 individual PNGs
            self.assertFalse(any(Path(f["path"]).name.startswith("SHEET_") for f in jobs_drive[0].files))
            validated = validate_job_attachments(jobs_drive[0], allowed_roots=[d / "edge_drive/public"])
            self.assertEqual(len(validated), 12)


class TestGlobalPngCacheClassifyPreservationAndB0Skip(unittest.TestCase):
    def test_global_png_cache_reuses_by_sha256_and_rejects_c_drive(self) -> None:
        from common import digest
        from prepare_package_batch import render_approved_assets_to_png, resolve_global_png_cache_dir

        d = _fresh_dir("global_png_cache_test")
        with patch.dict(os.environ, {"RETRIEVAL_V2_PNG_CACHE_DIR": "C:\\temp\\bad_cache"}):
            with self.assertRaises(ValueError):
                resolve_global_png_cache_dir(d / "fallback")

        gcache = d / "shared_cache"
        p1 = d / "pkg1/fig_a.png"
        p2 = d / "pkg2/fig_renamed.png"
        p1.parent.mkdir(parents=True)
        p2.parent.mkdir(parents=True)
        img = Image.new("RGBA", (80, 60), (10, 20, 30, 128))
        img.save(p1, "PNG")
        shutil.copyfile(p1, p2)
        sha = digest(p1)

        with patch.dict(os.environ, {"RETRIEVAL_V2_PNG_CACHE_DIR": str(gcache)}):
            m1 = render_approved_assets_to_png([p1], d / "pkg1/local_cache", tmp_dir=d / "tmp")
            cached_png = m1[str(p1.resolve())]
            self.assertEqual(cached_png.parent, gcache.resolve())
            self.assertEqual(cached_png.name, f"{sha}.png")
            mtime_first = cached_png.stat().st_mtime_ns

            # Second package with renamed identical file hits the SAME <sha256>.png without rewriting!
            m2 = render_approved_assets_to_png([p2], d / "pkg2/local_cache", tmp_dir=d / "tmp")
            self.assertEqual(m2[str(p2.resolve())], cached_png)
            self.assertEqual(cached_png.stat().st_mtime_ns, mtime_first)

    def test_classify_keeps_tikz_proofs_in_separate_slots_preserving_solve_sheet_sha(self) -> None:
        from common import digest
        from package_content import build_classify_jobs

        d = _fresh_dir("classify_sheet_preserve")
        gcache = d / "gcache"
        assets_dir = d / "assets"
        proofs_dir = d / "proofs"
        assets_dir.mkdir(parents=True)
        proofs_dir.mkdir(parents=True)

        # 5 questions with 2 original figs each (10 orig figs > 8 slots => 3 SHEET_*.png files)
        ready_answers = []
        exp_by_id = {}
        for idx in range(1, 6):
            imgs = []
            ah = {}
            html_parts = []
            for sub in range(2):
                p = assets_dir / f"q{idx}_f{sub}.png"
                Image.new("RGB", (120, 90), (idx * 40, sub * 100, 180)).save(p, "PNG")
                ah[f"assets/{p.name}"] = digest(p)
                imgs.append(str(p.resolve()))
                html_parts.append(f'<img src="assets/{p.name}" alt="图{sub + 1}"/>')
            sk = f"course:c:q{idx}"
            exp_by_id[idx] = {
                "id": idx,
                "source_key": sk,
                "asset_hashes": ah,
                "pages": [{"html": f"<p>Q{idx}</p>" + "".join(html_parts)}],
            }
            ready_answers.append(
                {
                    "qid": idx,
                    "source_key": sk,
                    "question_type": "解答题",
                    "chapter": "八上",
                    "lesson": "1",
                    "answer_html": "<p>解：略.</p>",
                    "approved_images": imgs,
                }
            )

        proof_p = proofs_dir / "q2_aux.png"
        Image.new("RGB", (140, 100), (220, 220, 220)).save(proof_p, "PNG")
        curr = {"nodes_sha256": "0" * 64, "count": 1, "valid_ids": ["pep:8a:14.2"], "hierarchy": [{"id": "pep:8a:14.2", "volume": "8a", "kind": "sec", "path_zh": "全等"}]}

        with patch.dict(os.environ, {"RETRIEVAL_V2_PNG_CACHE_DIR": str(gcache)}):
            jobs_no_tikz = build_classify_jobs(
                work_dir=d / "run_no_tikz",
                ready_answers=ready_answers,
                exp_by_id=exp_by_id,
                curriculum_info=curr,
                tikz_pngs_by_key={},
            )
            jobs_with_tikz = build_classify_jobs(
                work_dir=d / "run_with_tikz",
                ready_answers=ready_answers,
                exp_by_id=exp_by_id,
                curriculum_info=curr,
                tikz_pngs_by_key={"course:c:q2": [{"stem": "q2_aux", "path": str(proof_p.resolve())}]},
            )
        sheets_no = {Path(f["path"]).name: f["sha256"] for f in jobs_no_tikz[0].files if Path(f["path"]).name.startswith("SHEET_")}
        sheets_with = {Path(f["path"]).name: f["sha256"] for f in jobs_with_tikz[0].files if Path(f["path"]).name.startswith("SHEET_")}
        ans_imgs = [Path(f["path"]).name for f in jobs_with_tikz[0].files if Path(f["path"]).name.startswith("ANS_")]
        self.assertEqual(sheets_with, sheets_no, "Adding TikZ proof PNGs must NOT shift or alter original SHEET_*.png hashes!")
        self.assertEqual(len(ans_imgs), 1)
        self.assertLessEqual(len(jobs_with_tikz[0].files), 10)

    def test_b0_baseline_candidates_skipped_on_all_new_and_enabled_on_existing_change(self) -> None:
        from run_package_v2 import _needs_baseline_candidates

        d = _fresh_dir("b0_skip_check")
        priv = d / "private"
        priv.mkdir()

        # 1. All-new package (changed_evidence_keys non-empty, existing_changed_evidence_keys empty) -> False!
        m_new = {
            "mode": "package",
            "changed_evidence_keys": ["k1", "k2"],
            "existing_changed_evidence_keys": [],
        }
        self.assertFalse(_needs_baseline_candidates(m_new, priv))

        # 2. Revised package with existing changed item -> True!
        m_rev = {
            "mode": "package",
            "changed_evidence_keys": ["k1", "k2"],
            "existing_changed_evidence_keys": ["k2"],
        }
        self.assertTrue(_needs_baseline_candidates(m_rev, priv))

        # 3. Legacy manifest without existing_changed_evidence_keys falls back to course_reconciled.json!
        (priv / "course_reconciled.json").write_text(
            json.dumps({"items": [{"source_key": "k1", "is_new": True, "content_changed": True, "answer_digest_changed": False}]}),
            encoding="utf-8",
        )
        self.assertFalse(_needs_baseline_candidates({"mode": "package", "changed_evidence_keys": ["k1"]}, priv))

    def test_edge_pipelining_executes_edges_a_and_non_mutual_edges_b_in_single_pool_and_reuses_b0_cache(self) -> None:
        import run_package_v2 as rpv

        d = _fresh_dir("edge_pipeline_and_b0_cache")
        priv = d / "private"
        priv.mkdir(parents=True)
        w = d / "W"
        b0 = d / "B0"
        w.mkdir()
        b0.mkdir()

        # Pre-populate candidates_full.json + candidates_baseline_t0.json + baseline_edges_e0.json.
        docs = [
            {"id": 1, "source_key": "n1", "domain": "geometry", "curriculum_nodes": ["pep:8a:14.2"], "content_digest": "1" * 64, "asset_hashes": {}, "approved_images": []},
            {"id": 2, "source_key": "o1", "domain": "geometry", "curriculum_nodes": ["pep:8a:14.2"], "content_digest": "2" * 64, "asset_hashes": {}, "approved_images": []},
            {"id": 3, "source_key": "o2", "domain": "geometry", "curriculum_nodes": ["pep:8a:14.2"], "content_digest": "3" * 64, "asset_hashes": {}, "approved_images": []},
        ]
        # n1 <-> o1 is mutual (NO + ON); o2 -> n1 is non-mutual ON (must pipeline with edges_a!).
        cand_doc = {
            "documents": docs,
            "sources": [
                {"id": 1, "candidates": [{"id": 2, "score": 0.9, "signals": []}]},
                {"id": 2, "candidates": [{"id": 1, "score": 0.9, "signals": []}]},
                {"id": 3, "candidates": [{"id": 1, "score": 0.8, "signals": []}]},
            ],
        }
        (priv / "candidates_full.json").write_text(json.dumps(cand_doc), encoding="utf-8")
        (priv / "candidates_baseline_t0.json").write_text(json.dumps(cand_doc), encoding="utf-8")
        (priv / "baseline_edges_e0.json").write_text(json.dumps({"entries": []}), encoding="utf-8")

        ws_state = {
            "questions_by_key": {x["source_key"]: {"id": x["id"], "question_type": "解答题", "pages": [{"html": f"<p>{x['source_key']}</p>"}]} for x in docs},
            "drafts_by_key": {x["source_key"]: {"draft": {"html": "<p>解：略.</p>"}} for x in docs},
            "profiles_by_key": {
                x["source_key"]: {
                    "state": "usable",
                    "profile": {
                        "source_key": x["source_key"],
                        "domain": "geometry",
                        "curriculum_nodes": ["pep:8a:14.2"],
                        "parts": [{"scope": "整题", "goal": "prove", "model_id": "congruence_direct", "secondary_models": []}],
                    },
                }
                for x in docs
            },
        }
        manifest = {
            "run_id": "run_pipe_1",
            "mode": "package",
            "top_k": 12,
            "selected_keys": ["n1"],
            "changed_evidence_keys": ["n1"],
            "existing_changed_evidence_keys": ["n1"],
            "b0_bank_sha256": "0" * 64,
            "baseline_edge_count": 0,
            "stages": {"recall": {"status": "done"}},
        }

        execute_batches: list[list[tuple[str, str]]] = []

        def fake_execute_jobs(*, jobs, validate_parsed=None, **kwargs):
            execute_batches.append([(j.stage, j.job_id) for j in jobs])
            out = {}
            for job in jobs:
                entries = []
                for sk, tk in job.metadata["expected_pairs"]:
                    entries.append(
                        {
                            "source_key": sk,
                            "source_scope": "整题",
                            "target_key": tk,
                            "target_scope": "整题",
                            "tier": "variant",
                            "reason_zh": "两题均采用SAS判定三角形全等并求证对应线段相等，核心构造完全一致。",
                            "diff_zh": f"本题：{sk}给中点；候选题：{tk}给角平分线。",
                        }
                    )
                parsed = {"batch_id": job.job_id, "entries": entries}
                if validate_parsed is not None:
                    validate_parsed(job, parsed)
                out[job.job_id] = parsed
            return out

        def forbid_candidates(*args, **kwargs):
            raise AssertionError("Should reuse cached candidates_full.json and candidates_baseline_t0.json!")

        with patch.object(rpv, "read_all_questions_and_enrichment", return_value=ws_state), \
             patch.object(rpv, "run_candidates_full", side_effect=forbid_candidates), \
             patch.object(rpv, "_execute_jobs", side_effect=fake_execute_jobs):
            rpv._run_edge_stages(
                batch_dir=d,
                manifest=manifest,
                w=w,
                b0=b0,
                exe=d / "fake.exe",
                tmp_dir=d / "tmp",
                provider="web",
                replay_dir=None,
                model="gemini-neon-task",
                until_stage="JUDGE_REMAINING",
                tool_caller=None,
                gemini_lock_path=d / "g.lock",
                judged_at="2026-12-20",
                web_workers=4,
            )

        # Single _execute_jobs call received BOTH edges_a AND non-mutual edges_b together (zero drain bubble!).
        self.assertEqual(len(execute_batches), 1)
        stages_in_single_wave = {st for st, _ in execute_batches[0]}
        self.assertEqual(stages_in_single_wave, {"edges_a", "edges_b"})
        self.assertEqual(manifest["stages"]["mirror"]["bidirectional_covered_count"], 1)
        self.assertEqual(manifest["stages"]["judge_remaining"]["count"], 1)


class TestTikz02bBaseTexAnd02cParallelGlyphParity(unittest.TestCase):
    def test_02b_resolves_base_tex_from_assets_json_and_catalog_sqlite(self) -> None:
        m02b = importlib.import_module("02b_prepare_tikz_groups")

        d = _fresh_dir("02b_base_tex")
        ws = d / "ws"
        (ws / "assets").mkdir(parents=True)

        tex1 = d / "stage3/final/q1_fig.tex"
        tex2 = d / "stage3/catalog/q2_fig.tex"
        tex1.parent.mkdir(parents=True)
        tex2.parent.mkdir(parents=True)
        tex1.write_text("% stage3 q1 tex\n", encoding="utf-8")
        tex2.write_text("% catalog q2 tex\n", encoding="utf-8")

        sha1 = "1" * 64
        sha2 = "2" * 64
        assets_json = d / "assets.json"
        assets_json.write_text(
            json.dumps([{"id": "q1_fig", "candidateSha256": sha1, "texSource": str(tex1.resolve()), "sourceSha256": "a" * 64}]),
            encoding="utf-8",
        )

        # Build SQLite catalog in a directory containing a space matching pinned DDL from swarm #16.
        cat_db = d / "asset catalog" / "catalog.sqlite"
        cat_db.parent.mkdir(parents=True, exist_ok=True)
        with sqlite3.connect(cat_db) as db:
            db.execute(
                """CREATE TABLE assets (
                    source_sha256 TEXT NOT NULL,
                    mode TEXT NOT NULL,
                    dhash64 TEXT,
                    aspect_ratio REAL,
                    approved_asset_sha256 TEXT NOT NULL,
                    candidate_path TEXT NOT NULL,
                    tex_source_path TEXT,
                    processing_receipt_path TEXT,
                    redraw_method TEXT,
                    self_check_notes TEXT,
                    approval_source TEXT,
                    updated_at TEXT NOT NULL,
                    PRIMARY KEY (source_sha256, mode)
                )"""
            )
            db.execute("CREATE INDEX idx_assets_approved_sha256 ON assets(approved_asset_sha256)")
            db.execute(
                "INSERT INTO assets VALUES (?, 'svg', NULL, 1.0, ?, ?, ?, NULL, 'latex', 'ok', 'auto', '2026-12-20T00:00:00Z')",
                ("b" * 64, sha2, str(d / "q2.svg"), str(tex2.resolve())),
            )
            db.commit()

        needed = [
            {"qid": 1, "stem": "q1", "figure_specs": [{"stem": "q1", "scope": "整题"}]},
            {"qid": 2, "stem": "q2", "figure_specs": [{"stem": "q2", "scope": "整题"}]},
            {"qid": 3, "stem": "q3", "figure_specs": [{"stem": "q3", "scope": "整题"}]},
        ]
        answers_by_id = {
            1: {"qid": 1, "source_key": "k1", "answer_html": "<!--TIKZ:q1-->"},
            2: {"qid": 2, "source_key": "k2", "answer_html": "<!--TIKZ:q2-->"},
            3: {"qid": 3, "source_key": "k3", "answer_html": "<!--TIKZ:q3-->"},
        }
        exp = {
            1: {"id": 1, "content_digest": "c1", "asset_hashes": {"assets/q1.svg": sha1}, "pages": []},
            2: {"id": 2, "content_digest": "c2", "asset_hashes": {"assets/q2.svg": sha2}, "pages": []},
            3: {"id": 3, "content_digest": "c3", "asset_hashes": {"assets/q3.svg": "9" * 64}, "pages": []},
        }
        tasks = m02b.prepare_groups(
            d / "batch",
            needed,
            answers_by_id,
            exp,
            ws,
            strict_package=True,
            assets_json=assets_json,
            asset_catalog=cat_db,
        )
        by_stem = {t["stem"]: t for t in tasks}
        self.assertEqual(by_stem["q1"]["base_tex_path"], str(tex1.resolve()))
        self.assertEqual(by_stem["q2"]["base_tex_path"], str(tex2.resolve()))
        self.assertIsNone(by_stem["q3"]["base_tex_path"])

    def test_02c_parallel_compile_no_environ_mutation_fitz_trim_and_glyph_leak_parity(self) -> None:
        m02c = importlib.import_module("02c_embed_wave_tikz")
        from common import digest

        d = _fresh_dir("02c_parallel_and_parity")
        tc = m02c._load_tikz_compiler_module()

        # 1. _build_tikz_subprocess_env must NOT mutate global os.environ!
        before_env = dict(os.environ)
        sub_env = m02c._build_tikz_subprocess_env(tc, d / "rt_iso")
        self.assertEqual(dict(os.environ), before_env)
        self.assertEqual(sub_env["TEMP"], str((d / "rt_iso/temp")))

        # 2. _trim_svg_1px_fitz trims excessive whitespace without calling Edge!
        raw_svg = (
            b'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200" width="200pt" height="200pt">'
            b'<path d="M80 80 L120 80 L120 120 L80 120 Z" stroke="#000000" stroke-width="2" fill="none"/>'
            b"</svg>"
        )
        trimmed_svg, trimmed_flag, fitz_used = m02c._trim_svg_1px_fitz(tc, raw_svg)
        if fitz_used:
            self.assertTrue(trimmed_flag)
            box = tc.validate_svg(trimmed_svg)
            self.assertLess(float(box[2]), 100.0)
            self.assertLess(float(box[3]), 100.0)

        # 3. _detect_math_font_glyph_leaks delegates cleanly to tikz_compiler.detect_math_font_glyph_leaks!
        fake_tc = type("FakeTC", (), {"detect_math_font_glyph_leaks": staticmethod(lambda _p: {"LatinModernMath-Regular": ["0", "+"]})})()
        leaks = m02c._detect_math_font_glyph_leaks(fake_tc, d / "dummy.pdf")
        self.assertEqual(leaks, {"LatinModernMath-Regular": ["0", "+"]})

        # 4. compile_package_figures runs figures truly in parallel via ThreadPoolExecutor!
        manifest = []
        src_dir = d / "work/tikz/src"
        src_dir.mkdir(parents=True)
        for i in range(1, 5):
            stem = f"q{i}"
            tp = src_dir / f"{stem}.tex"
            tp.write_text(f"% {stem}\n", encoding="utf-8")
            manifest.append(
                {
                    "stem": stem,
                    "qid": i,
                    "source_key": f"k{i}",
                    "scope": "整题",
                    "content_digest": f"{i:064x}",
                    "answer_html": f"<!--TIKZ:{stem}-->",
                    "tex_source_path": str(tp.resolve()),
                    "figure_specs": [{"stem": stem, "slot": stem, "scope": "整题", "role": "diagram", "complexity": "simple"}],
                }
            )

        active = 0
        max_active = 0
        active_lock = threading.Lock()
        barrier = threading.Barrier(2, timeout=5.0)

        def parallel_mock_compiler(*, tex_path, stem, figure_spec, tikz_root, tmp_dir, renderer=None):
            nonlocal active, max_active
            with active_lock:
                active += 1
                max_active = max(max_active, active)
            try:
                try:
                    barrier.wait()
                except threading.BrokenBarrierError:
                    pass
                p_svg = tikz_root / "rendered" / f"{stem}.svg"
                p_flat = tikz_root / "flat" / f"{stem}.svg"
                p_png = tikz_root / "proof" / f"{stem}.png"
                for p in (p_svg, p_flat, p_png):
                    p.parent.mkdir(parents=True, exist_ok=True)
                p_svg.write_text('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"/>', encoding="utf-8")
                p_flat.write_text('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"/>', encoding="utf-8")
                Image.new("RGB", (20, 20), "white").save(p_png, "PNG")
                return {
                    "stem": stem,
                    "figure_id": stem,
                    "compile_key": f"ck_{stem}",
                    "svg_sha256": digest(p_svg),
                    "flat_sha256": digest(p_flat),
                    "png_sha256": digest(p_png),
                    "preview_png_sha256": "",
                    "rendered_svg": str(p_svg),
                    "flat_svg": str(p_flat),
                    "proof_png": str(p_png),
                }
            finally:
                with active_lock:
                    active -= 1

        res = m02c.compile_package_figures(
            work_dir=d / "work",
            figure_manifest=manifest,
            tmp_dir=d / "tmp",
            compiler_fn=parallel_mock_compiler,
            max_workers=4,
        )
        self.assertEqual(res["status"], "pass")
        self.assertGreaterEqual(max_active, 2, "compile_package_figures must compile in parallel via ThreadPoolExecutor")
        report = json.loads((d / "work/tikz/rendered/compile-report.json").read_text(encoding="utf-8"))
        self.assertEqual([f["stem"] for f in report["figures"]], ["q1", "q2", "q3", "q4"])

        # 5. Batched svg_previews.exe: compile_package_figures calls render() ONCE for all 4 figures!
        d_batch = _fresh_dir("02c_batched_preview")
        b_manifest = []
        b_src = d_batch / "work/tikz/src"
        b_src.mkdir(parents=True)
        for i in range(1, 4):
            stem = f"b{i}"
            tp = b_src / f"{stem}.tex"
            tp.write_text(f"% {stem}\n", encoding="utf-8")
            b_manifest.append(
                {
                    "stem": stem,
                    "qid": i,
                    "source_key": f"kb{i}",
                    "scope": "整题",
                    "content_digest": f"{i:064x}",
                    "answer_html": f"<!--TIKZ:{stem}-->",
                    "tex_source_path": str(tp.resolve()),
                    "figure_specs": [{"stem": stem, "slot": stem, "scope": "整题", "role": "diagram", "complexity": "simple"}],
                }
            )
        fake_svg_bin = d_batch / "fake_svg_previews.exe"
        fake_svg_bin.write_bytes(b"exe")
        render_calls: list[list[str]] = []

        def fake_compile_single(*, tex_path, stem, figure_spec, tikz_root, tmp_dir, renderer=None, render_preview=True):
            self.assertFalse(render_preview, "compile_package_figures must defer preview rendering for batching")
            p_svg = tikz_root / "rendered" / f"{stem}.svg"
            p_flat = tikz_root / "flat" / f"{stem}.svg"
            p_png = tikz_root / "proof" / f"{stem}.png"
            p_cache = tikz_root / "cache" / f"{stem}.json"
            for p in (p_svg, p_flat, p_png, p_cache):
                p.parent.mkdir(parents=True, exist_ok=True)
            p_svg.write_text('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"/>', encoding="utf-8")
            p_flat.write_text('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"/>', encoding="utf-8")
            Image.new("RGB", (20, 20), "white").save(p_png, "PNG")
            rec = {
                "stem": stem,
                "figure_id": stem,
                "compile_key": f"ck_{stem}",
                "svg_sha256": digest(p_svg),
                "flat_sha256": digest(p_flat),
                "png_sha256": digest(p_png),
                "preview_png_sha256": "",
                "rendered_svg": str(p_svg),
                "flat_svg": str(p_flat),
                "proof_png": str(p_png),
                "preview_png": "",
            }
            p_cache.write_text(json.dumps(rec), encoding="utf-8")
            return rec

        def fake_render(paths, folder, *, renderer=None, tmp_dir=None):
            render_calls.append([Path(p).stem for p in paths])
            Path(folder).mkdir(parents=True, exist_ok=True)
            for p in paths:
                Image.new("RGB", (16, 16), "white").save(Path(folder) / f"{Path(p).stem}.png", "PNG")

        with patch.object(m02c, "compile_single_tikz_figure", side_effect=fake_compile_single), \
             patch.object(m02c, "render", side_effect=fake_render):
            res_b = m02c.compile_package_figures(
                work_dir=d_batch / "work",
                figure_manifest=b_manifest,
                tmp_dir=d_batch / "tmp",
                renderer=fake_svg_bin,
                max_workers=3,
            )
        self.assertEqual(res_b["status"], "pass")
        self.assertEqual(len(render_calls), 1, f"Expected 1 batched svg_previews call, got {render_calls}")
        self.assertEqual(sorted(render_calls[0]), ["b1", "b2", "b3"])
        self.assertTrue(all(res_b["records"][s]["preview_png_sha256"] for s in ("b1", "b2", "b3")))

        # 6. answer_audit_rewrite.py no longer uses global compile_lock around compile_single_tikz_figure!
        aar_src = (PIPE_DIR / "answer_audit_rewrite.py").read_text(encoding="utf-8")
        self.assertNotIn("compile_lock", aar_src)


if __name__ == "__main__":
    unittest.main(verbosity=2)
